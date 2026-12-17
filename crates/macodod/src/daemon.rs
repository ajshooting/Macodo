//! 常駐ループ。
//!
//! ```text
//! tick（数秒ごと）  … 状態・瞬間値を dt_awake で積算（メモリのみ）
//! 分の境界         … 累積カウンタを読んで差分化 → 1 分バケットを確定
//! flush_every 分ごと … 1 トランザクションで DB へ（差分とベースラインを同時に）
//! 時の境界         … ロールアップ、1 日 1 回 保持期間の削除
//! ```
//!
//! 待機は `recv_timeout`（シグナル用チャネル）なので、SIGTERM で即座に最終書き込みして終わる。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use macodo_core::config::Config;
use macodo_core::counter::CounterTracker;
use macodo_core::paths::Paths;
use macodo_core::record::{Backfill, DimBucket, Event, MinuteBucket, Recorder, SensorAgg};
use macodo_core::store::{BootInfo, CollectorStatus, FlushBatch, Store};
use macodo_core::timeutil::{hour_floor, local_day_start, minute_floor, now_f64};

use crate::collectors::{self, CollectError, Collector, MinuteCtx, SleepSpan, TickCtx};
use crate::sys::{self, clock::Clock, lock, signals::Signal, sysctl};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 開始に失敗した（無い・壊れている）コレクターを再試行する間隔。
const RETRY_START_SECS: f64 = 600.0;
/// 権限が無いコレクターの再試行間隔（許可されたらすぐ記録を始めたいので短め）。
const RETRY_PERMISSION_SECS: f64 = 60.0;

fn retry_after(e: &CollectError) -> f64 {
    match e {
        CollectError::Permission(_) => RETRY_PERMISSION_SECS,
        _ => RETRY_START_SECS,
    }
}
/// DB に書けない状態が続いたときにメモリに溜めておく上限（分）。
const MAX_PENDING_MINUTES: usize = 24 * 60;

pub struct Options {
    pub paths: Paths,
    /// テスト用: 指定秒数で正常終了する
    pub exit_after: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
enum SlotState {
    Ok,
    Disabled,
    Waiting(CollectError),
    Error(String),
    Crashed(String),
}

struct Slot {
    c: Box<dyn Collector>,
    enabled: bool,
    state: SlotState,
    error_count: i64,
    last_error: Option<(i64, String)>,
    failed_this_minute: bool,
    covered_last_minute: bool,
    retry_at: f64,
    written: Option<CollectorStatus>,
}

impl Slot {
    fn new(c: Box<dyn Collector>) -> Slot {
        Slot {
            c,
            enabled: false,
            state: SlotState::Disabled,
            error_count: 0,
            last_error: None,
            failed_this_minute: false,
            covered_last_minute: false,
            retry_at: 0.0,
            written: None,
        }
    }

    fn id(&self) -> &'static str {
        self.c.id()
    }

    fn active(&self) -> bool {
        self.enabled && matches!(self.state, SlotState::Ok | SlotState::Error(_))
    }

    fn status(&self) -> CollectorStatus {
        let (state, detail) = match &self.state {
            SlotState::Ok => ("ok", None),
            SlotState::Disabled => ("disabled", None),
            SlotState::Waiting(e) => (e.state(), Some(e.message().to_string())),
            SlotState::Error(m) => ("error", Some(m.clone())),
            SlotState::Crashed(m) => ("crashed", Some(m.clone())),
        };
        CollectorStatus {
            collector: self.id().to_string(),
            enabled: self.enabled,
            state: state.to_string(),
            detail,
            last_error_ts: self.last_error.as_ref().map(|e| e.0),
            last_error: self.last_error.as_ref().map(|e| e.1.clone()),
            error_count: self.error_count,
        }
    }

    fn record_error(&mut self, now: f64, e: &CollectError) {
        let msg = e.message().to_string();
        if self.last_error.as_ref().map(|x| &x.1) != Some(&msg) {
            log::warn!("{}: {}", self.id(), msg);
        }
        self.error_count += 1;
        self.last_error = Some((now as i64, msg.clone()));
        self.failed_this_minute = true;
        if e.is_persistent() {
            self.c.stop();
            self.state = SlotState::Waiting(e.clone());
            self.retry_at = now + retry_after(e);
        } else {
            self.state = SlotState::Error(msg);
        }
    }

    fn start(&mut self, now: f64) {
        match catch_unwind(AssertUnwindSafe(|| self.c.start())) {
            Ok(Ok(())) => {
                self.state = SlotState::Ok;
                log::info!("{}: started", self.id());
            }
            Ok(Err(e)) => {
                if e.is_persistent() {
                    log::info!("{}: {}（{} 秒後に再試行）", self.id(), e.message(), retry_after(&e));
                    self.retry_at = now + retry_after(&e);
                    self.state = SlotState::Waiting(e);
                } else {
                    self.record_error(now, &e);
                    self.retry_at = now + retry_after(&e);
                    self.state = SlotState::Waiting(e);
                }
            }
            Err(_) => self.crash("panic in start"),
        }
    }

    fn crash(&mut self, what: &str) {
        log::error!("{}: {} — このプロセスでは以後このコレクターを止めます", self.id(), what);
        self.state = SlotState::Crashed(what.to_string());
        self.failed_this_minute = true;
    }

    fn handle(&mut self, now: f64, r: std::thread::Result<collectors::CResult>, phase: &str) {
        match r {
            Ok(Ok(())) => {
                if matches!(self.state, SlotState::Error(_)) {
                    log::info!("{}: recovered", self.id());
                    self.state = SlotState::Ok;
                }
            }
            Ok(Err(e)) => self.record_error(now, &e),
            Err(_) => self.crash(&format!("panic in {phase}")),
        }
    }
}

struct Daemon {
    paths: Paths,
    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    store: Store,
    tracker: CounterTracker,
    boot: BootInfo,
    rec: Recorder,
    slots: Vec<Slot>,
    pending: Vec<MinuteBucket>,
    pending_dims: Vec<DimBucket>,
    pending_backfill: Vec<Backfill>,
    pending_events: Vec<Event>,
    pending_sensors: Vec<((&'static str, String), SensorAgg)>,
    minutes_closed: u64,
    last_rollup_hour: i64,
    last_retention_day: i64,
}

/// 二重起動防止のロックを取る。他の macodod が動いていれば、終わるまで 5 秒おきに確かめながら待つ。
/// 待っている間に終了の指示が来たら None。
fn acquire_lock(paths: &Paths, signals: &Receiver<Signal>) -> Result<Option<lock::InstanceLock>, String> {
    let mut state = lock::try_lock(&paths.lock()).map_err(|e| format!("lock: {e}"))?;
    let mut logged = false;
    loop {
        match state {
            lock::TryLock::Acquired(l) => {
                if logged {
                    log::info!("先に動いていた macodod が終わったので、記録を引き継ぎます");
                }
                return Ok(Some(l));
            }
            lock::TryLock::Busy(file) => {
                if !logged {
                    log::info!("別の macodod が記録中です。終わるまで待ちます（二重に数えないため）");
                    logged = true;
                }
                match signals.recv_timeout(Duration::from_secs(5)) {
                    Ok(Signal::Terminate) | Err(RecvTimeoutError::Disconnected) => return Ok(None),
                    _ => {}
                }
                state = lock::retry(file).map_err(|e| format!("lock: {e}"))?;
            }
        }
    }
}

pub fn run(opts: Options, signals: Receiver<Signal>) -> Result<(), String> {
    let Some(_instance_lock) = acquire_lock(&opts.paths, &signals)? else {
        return Ok(());
    };
    let clock = Clock::new();
    let started = Instant::now();
    let now = now_f64();
    let device = sys::device_info();
    let boot = sys::boot_info();
    let store = Store::open(&opts.paths.db(), &device, now as i64).map_err(|e| e.to_string())?;
    let mut tracker = CounterTracker::new(boot.uuid.clone());
    tracker.load(store.load_baselines().map_err(|e| e.to_string())?);
    let new_boot = !store.boot_known(&boot.uuid).map_err(|e| e.to_string())?;

    let mut d = Daemon {
        cfg: Config::default(),
        cfg_mtime: None,
        store,
        tracker,
        rec: Recorder::new(now as i64),
        slots: collectors::all(&opts.paths).into_iter().map(Slot::new).collect(),
        boot,
        paths: opts.paths,
        pending: Vec::new(),
        pending_dims: Vec::new(),
        pending_backfill: Vec::new(),
        pending_events: Vec::new(),
        pending_sensors: Vec::new(),
        minutes_closed: 0,
        last_rollup_hour: 0,
        last_retention_day: 0,
    };

    log::info!(
        "macodod v{VERSION} starting (pid {}): db={} device={} boot={}",
        std::process::id(),
        d.paths.db().display(),
        device.model,
        d.boot.uuid
    );
    if new_boot && d.boot.boot_ts > 0 {
        d.rec.event(d.boot.boot_ts as f64, "boot", None);
    }
    d.rec.event(now, "daemon_start", Some(format!("v{VERSION} pid {}", std::process::id())));
    d.reload_config(now, true);
    // 起動したことと各機能の状態をすぐ書く（最初の分の区切りまで「停止中」に見えないように。
    // アプリは config.json に書かれていない機能の既定のオン/オフを collector_status.enabled から知る）
    let started_kv = [
        ("daemon.pid", std::process::id().to_string()),
        ("daemon.version", VERSION.to_string()),
        ("daemon.started", (now as i64).to_string()),
    ];
    let statuses: Vec<CollectorStatus> = d.slots.iter().map(|s| s.status()).collect();
    match d.store.flush(&FlushBatch { now: now as i64, kv: &started_kv, statuses: &statuses, ..Default::default() }) {
        Ok(()) => {
            for (s, st) in d.slots.iter_mut().zip(statuses) {
                s.written = Some(st);
            }
        }
        Err(e) => log::warn!("起動時の書き込みに失敗: {e}"),
    }

    let mut last_awake = clock.awake();
    let mut last_total = clock.total();
    let mut last_wall = now;

    loop {
        let now = now_f64();
        let to_boundary = 60.0 - now.rem_euclid(60.0) + 0.05;
        let mut wait = (d.cfg.sample_interval_secs as f64).min(to_boundary).max(0.05);
        if let Some(limit) = opts.exit_after {
            let left = limit - started.elapsed().as_secs_f64();
            if left <= 0.0 {
                break;
            }
            wait = wait.min(left);
        }
        match signals.recv_timeout(Duration::from_secs_f64(wait)) {
            Ok(Signal::Terminate) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Signal::Reload) => d.reload_config(now_f64(), true),
            Err(RecvTimeoutError::Timeout) => {}
        }

        let now = now_f64();
        let awake = clock.awake();
        let total = clock.total();
        let dt_awake = (awake - last_awake).max(0.0);
        let slept = ((total - last_total) - dt_awake).max(0.0);
        let sleep = if slept > 1.0 { Some(sleep_span(last_wall, now, slept)) } else { None };
        if let Some(s) = &sleep {
            log::info!("slept {:.0}s", s.secs);
        }
        last_awake = awake;
        last_total = total;
        last_wall = now;

        d.reload_config(now, false);
        d.retry_waiting(now);

        let m = minute_floor(now as i64);
        if m != d.rec.minute.ts {
            d.close_minute(now, m);
            if d.pending.len() >= d.cfg.flush_every_minutes as usize || !d.pending_dims.is_empty() {
                d.flush(now);
            }
        }
        d.tick(&TickCtx { now, dt_awake, sleep });
    }

    // ---- 終了: 途中の分・時間も書いてから終わる
    let now = now_f64();
    log::info!("macodod stopping");
    d.rec.event(now, "daemon_stop", None);
    let cur = d.rec.minute.ts;
    d.close_minute(now, cur);
    let hour = d.rec.dims.hour_ts;
    let dims = d.rec.take_dims(hour);
    if !dims.is_empty() || !dims.labels.is_empty() {
        d.pending_dims.push(dims);
    }
    d.flush(now);
    for s in &mut d.slots {
        s.c.stop();
    }
    Ok(())
}

/// スリープ区間を決める。復帰時刻は kern.waketime が妥当ならそれを使う。
fn sleep_span(prev_wall: f64, now: f64, slept: f64) -> SleepSpan {
    let end = sysctl::timeval("kern.waketime").filter(|w| *w > prev_wall && *w <= now + 1.0).unwrap_or(now);
    let start = (end - slept).max(prev_wall);
    SleepSpan { start, end, secs: slept }
}

impl Daemon {
    fn reload_config(&mut self, now: f64, force: bool) {
        let path = self.paths.config();
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if !force && mtime == self.cfg_mtime {
            return;
        }
        self.cfg_mtime = mtime;
        let cfg = match Config::load(&path) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("config {} を読めません（直前の設定を使い続けます）: {e}", path.display());
                return;
            }
        };
        for i in 0..self.slots.len() {
            let id = self.slots[i].id();
            let want = cfg.is_enabled(id);
            let slot = &mut self.slots[i];
            if want && !slot.enabled {
                slot.enabled = true;
                slot.start(now);
                if !force {
                    self.rec.event(now, "collector_on", Some(id.to_string()));
                }
            } else if !want && slot.enabled {
                slot.c.stop();
                slot.enabled = false;
                slot.state = SlotState::Disabled;
                slot.covered_last_minute = false;
                self.tracker.forget_prefix(&format!("{id}:"));
                self.rec.event(now, "collector_off", Some(id.to_string()));
                log::info!("{id}: disabled by config");
            }
        }
        if force || cfg != self.cfg {
            log::info!(
                "config loaded: sample={}s flush_every={}min retention={}d/{}d",
                cfg.sample_interval_secs,
                cfg.flush_every_minutes,
                cfg.retention.minute_days,
                cfg.retention.hour_days
            );
        }
        self.cfg = cfg;
    }

    fn retry_waiting(&mut self, now: f64) {
        for s in &mut self.slots {
            if s.enabled && matches!(s.state, SlotState::Waiting(_)) && now >= s.retry_at {
                s.start(now);
            }
        }
    }

    fn tick(&mut self, ctx: &TickCtx) {
        for s in &mut self.slots {
            if !s.active() {
                continue;
            }
            let rec = &mut self.rec;
            let r = catch_unwind(AssertUnwindSafe(|| s.c.tick(ctx, rec)));
            s.handle(ctx.now, r, "tick");
        }
    }

    /// 現在の 1 分バケットを確定して pending に移す。`next_ts` は次のバケットの ts。
    fn close_minute(&mut self, now: f64, next_ts: i64) {
        {
            let mut ctx = MinuteCtx { now, counters: &mut self.tracker };
            for s in &mut self.slots {
                if !s.active() {
                    continue;
                }
                let rec = &mut self.rec;
                let r = catch_unwind(AssertUnwindSafe(|| s.c.minute(&mut ctx, rec)));
                s.handle(now, r, "minute");
            }
        }
        for s in &mut self.slots {
            if s.active() && !s.failed_this_minute {
                self.rec.minute.covered.insert(s.id(), s.covered_last_minute);
                s.covered_last_minute = true;
            } else {
                s.covered_last_minute = false;
            }
            s.failed_this_minute = false;
        }
        let bucket = self.rec.take_minute(next_ts);
        if !bucket.is_empty() {
            self.pending.push(bucket);
        }
        let next_hour = hour_floor(next_ts);
        if next_hour != self.rec.dims.hour_ts {
            let dims = self.rec.take_dims(next_hour);
            if !dims.is_empty() || !dims.labels.is_empty() {
                self.pending_dims.push(dims);
            }
        }
        self.pending_backfill.append(&mut self.rec.backfill);
        self.pending_events.append(&mut self.rec.events);
        // センサーは最新値だけでよいので、同じキーは後のもので上書きされる（書き込み側で最高・最低をまとめる）
        self.pending_sensors.extend(std::mem::take(&mut self.rec.sensors));
        if !self.rec.rejected.is_empty() {
            log::error!("未登録のメトリクスを捨てました: {:?}", self.rec.rejected);
            self.rec.rejected.clear();
        }
        self.minutes_closed += 1;
        if self.minutes_closed == 1 {
            // 新しい起動の最初の 1 周が終わったので、前の起動のベースラインを掃除
            self.tracker.prune_other_boots();
        }
    }

    fn flush(&mut self, now: f64) {
        let (baselines, removed) = self.tracker.pending();
        let statuses: Vec<CollectorStatus> = self
            .slots
            .iter()
            .map(|s| s.status())
            .zip(self.slots.iter())
            .filter(|(st, s)| s.written.as_ref() != Some(st))
            .map(|(st, _)| st)
            .collect();
        let kv = [
            ("daemon.last_flush", (now as i64).to_string()),
            ("daemon.version", VERSION.to_string()),
            ("daemon.pid", std::process::id().to_string()),
        ];
        let batch = FlushBatch {
            now: now as i64,
            minutes: &self.pending,
            backfill: &self.pending_backfill,
            dims: &self.pending_dims,
            events: &self.pending_events,
            sensors: &self.pending_sensors,
            baselines: &baselines,
            baselines_removed: &removed,
            statuses: &statuses,
            boot: Some(&self.boot),
            kv: &kv,
        };
        let earliest = batch.earliest_ts();
        match self.store.flush(&batch) {
            Ok(()) => {
                self.tracker.commit();
                for st in statuses {
                    if let Some(s) = self.slots.iter_mut().find(|s| s.id() == st.collector) {
                        s.written = Some(st);
                    }
                }
                self.pending.clear();
                self.pending_dims.clear();
                self.pending_backfill.clear();
                self.pending_events.clear();
                self.pending_sensors.clear();
            }
            Err(e) => {
                log::error!("DB への書き込みに失敗（次回再試行）: {e}");
                if self.pending.len() > MAX_PENDING_MINUTES {
                    let drop = self.pending.len() - MAX_PENDING_MINUTES;
                    self.pending.drain(..drop);
                    log::error!("{drop} 分ぶんの古いデータを捨てました");
                }
                return;
            }
        }

        let complete_before = self.rec.minute.ts;
        let hour = hour_floor(complete_before);
        if hour > self.last_rollup_hour || earliest.is_some_and(|e| e < self.last_rollup_hour) {
            match self.store.rollup(complete_before, earliest) {
                Ok(r) => {
                    log::debug!("rollup: {r:?}");
                    self.last_rollup_hour = hour;
                }
                Err(e) => log::error!("rollup failed: {e}"),
            }
        }
        let day = local_day_start(now as i64);
        if day != self.last_retention_day {
            match self.store.retain(now as i64, &self.cfg.retention) {
                Ok(n) => {
                    if n > 0 {
                        log::info!("retention: {n} 行を削除");
                    }
                    self.last_retention_day = day;
                }
                Err(e) => log::error!("retention failed: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macodo_core::record::Recorder;
    use macodo_core::store::DeviceInfo;

    /// 振る舞いを指定できる偽のコレクター（テスト専用）。
    enum Behavior {
        Good,
        FailStart(CollectError),
        FailTick,
        PanicTick,
        PanicMinute,
    }

    struct Fake {
        id: &'static str,
        b: Behavior,
    }

    impl Collector for Fake {
        fn id(&self) -> &'static str {
            self.id
        }
        fn start(&mut self) -> collectors::CResult {
            match &self.b {
                Behavior::FailStart(e) => Err(e.clone()),
                _ => Ok(()),
            }
        }
        fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> collectors::CResult {
            match self.b {
                Behavior::FailTick => Err(CollectError::Failed("boom".into())),
                Behavior::PanicTick => panic!("panic in tick (expected in test)"),
                _ => {
                    rec.add("system.awake_s", ctx.dt_awake);
                    Ok(())
                }
            }
        }
        fn minute(&mut self, _ctx: &mut MinuteCtx, rec: &mut Recorder) -> collectors::CResult {
            if let Behavior::PanicMinute = self.b {
                panic!("panic in minute (expected in test)");
            }
            rec.add("net.rx_bytes", 1.0);
            Ok(())
        }
    }

    fn daemon(fakes: Vec<Fake>) -> Daemon {
        let store = Store::with_connection(
            macodo_core::db::open_memory().unwrap(),
            &DeviceInfo { hw_uuid: "T".into(), model: "M".into() },
            0,
        )
        .unwrap();
        let mut d = Daemon {
            paths: Paths::new(Some(std::env::temp_dir().join("macodo-daemon-test-unused"))),
            cfg: Config::default(),
            cfg_mtime: None,
            store,
            tracker: CounterTracker::new("B"),
            boot: BootInfo { uuid: "B".into(), boot_ts: 0 },
            rec: Recorder::new(1_800_000_000),
            slots: fakes.into_iter().map(|f| Slot::new(Box::new(f) as Box<dyn Collector>)).collect(),
            pending: Vec::new(),
            pending_dims: Vec::new(),
            pending_backfill: Vec::new(),
            pending_events: Vec::new(),
            pending_sensors: Vec::new(),
            minutes_closed: 0,
            last_rollup_hour: 0,
            last_retention_day: 0,
        };
        for s in &mut d.slots {
            s.enabled = true;
            s.start(1_800_000_000.0);
        }
        d
    }

    fn state(d: &Daemon, id: &str) -> String {
        d.slots.iter().find(|s| s.id() == id).unwrap().status().state
    }

    #[test]
    fn one_failing_collector_does_not_stop_others() {
        // panic の既定の出力はテストのノイズになるので抑える
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let mut d = daemon(vec![
            Fake { id: "good", b: Behavior::Good },
            Fake { id: "flaky", b: Behavior::FailTick },
            Fake { id: "panics", b: Behavior::PanicTick },
            Fake { id: "panics_minute", b: Behavior::PanicMinute },
            Fake { id: "noperm", b: Behavior::FailStart(CollectError::Permission("no".into())) },
            Fake { id: "absent", b: Behavior::FailStart(CollectError::Unavailable("no".into())) },
        ]);
        let ctx = TickCtx { now: 1_800_000_010.0, dt_awake: 5.0, sleep: None };
        d.tick(&ctx);
        d.tick(&ctx);
        d.close_minute(1_800_000_060.0, 1_800_000_060);
        std::panic::set_hook(hook);

        assert_eq!(state(&d, "good"), "ok");
        // tick は失敗したが minute は成功したので ok に戻る。エラー回数は残り、この分は観測区間に入らない
        assert_eq!(state(&d, "flaky"), "ok");
        assert_eq!(d.slots.iter().find(|s| s.id() == "flaky").unwrap().error_count, 2);
        assert_eq!(state(&d, "panics"), "crashed");
        assert_eq!(state(&d, "panics_minute"), "crashed");
        assert_eq!(state(&d, "noperm"), "permission");
        assert_eq!(state(&d, "absent"), "unavailable");

        // 権限待ちは 60 秒、非対応は 600 秒で再試行
        let retry = |id: &str| d.slots.iter().find(|s| s.id() == id).unwrap().retry_at - 1_800_000_000.0;
        assert_eq!(retry("noperm"), RETRY_PERMISSION_SECS);
        assert_eq!(retry("absent"), RETRY_START_SECS);

        // 正常なものだけが観測区間に入り、値も記録されている
        let m = &d.pending[0];
        let covered: Vec<&str> = m.covered.keys().copied().collect();
        assert_eq!(covered, vec!["good"]);
        assert_eq!(m.counters["net.rx_bytes"], 2.0); // good と flaky（minute は成功）
        assert_eq!(m.counters["system.awake_s"], 20.0); // good と panics_minute が 5 秒 × 2 回ずつ

        // 書き込みも通る
        d.flush(1_800_000_061.0);
        assert!(d.pending.is_empty());
    }

    #[test]
    fn recovers_after_transient_error() {
        let mut s = Slot::new(Box::new(Fake { id: "x", b: Behavior::Good }));
        s.enabled = true;
        s.start(0.0);
        s.handle(1.0, Ok(Err(CollectError::Failed("once".into()))), "tick");
        assert_eq!(s.status().state, "error");
        assert!(s.active());
        s.handle(2.0, Ok(Ok(())), "tick");
        assert_eq!(s.status().state, "ok");
        assert_eq!(s.status().error_count, 1);
    }

    #[test]
    fn sleep_span_prefers_waketime_but_stays_in_range() {
        let s = sleep_span(100.0, 1000.0, 600.0);
        assert!(s.start >= 100.0 && s.end <= 1001.0);
        assert!((s.end - s.start) <= 600.0 + 1e-9);
        assert_eq!(s.secs, 600.0);
    }
}
