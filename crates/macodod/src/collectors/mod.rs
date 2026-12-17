//! コレクター。1 つの「機能」= 1 つのコレクター = 設定の 1 トグル。
//!
//! 追加の手順は `AGENTS.md` の「コレクターを追加する」を参照。要点:
//! - `registry.rs` に CollectorDef と MetricDef を足す
//! - ここで `Collector` を実装し `all()` に足す
//! - 取得できないときは `Err` を返す（0 を記録しない）。デーモンはそのコレクターだけ止めて他は続ける
//! - 区間の量は `tick` の `dt_awake`（起きていた秒数）で積算する。スリープ中の時間を混ぜない
//! - 累積カウンタは `minute` で読み、`ctx.counters.delta()` で差分にする（キーは "{id}:..."）

use macodo_core::counter::CounterTracker;
use macodo_core::paths::Paths;
use macodo_core::record::Recorder;

pub mod apps;
pub mod battery;
pub mod clipboard;
pub mod disk;
pub mod displays;
pub mod fans;
pub mod input;
pub mod lid;
pub mod lid_angle;
pub mod media;
pub mod memory;
pub mod network;
pub mod power;
pub mod selfstats;
pub mod soc_energy;
pub mod spaces;
pub mod ssd_health;
pub mod storage;
pub mod system;
pub mod temps;
pub mod thermal;
pub mod usb;
pub mod wifi;

#[derive(Debug, Clone, PartialEq)]
pub enum CollectError {
    /// このマシンには無い（バッテリー無しのデスクトップ等）。定期的に start を再試行する。
    Unavailable(String),
    /// 権限が無い（入力監視など）。定期的に start を再試行する。
    Permission(String),
    /// 一時的な失敗。次の周期で再度呼ぶ。
    Failed(String),
}

impl CollectError {
    pub fn state(&self) -> &'static str {
        match self {
            CollectError::Unavailable(_) => "unavailable",
            CollectError::Permission(_) => "permission",
            CollectError::Failed(_) => "error",
        }
    }

    pub fn message(&self) -> &str {
        match self {
            CollectError::Unavailable(s) | CollectError::Permission(s) | CollectError::Failed(s) => s,
        }
    }

    /// 呼び続けずに start の再試行まで待つべきか。
    pub fn is_persistent(&self) -> bool {
        !matches!(self, CollectError::Failed(_))
    }
}

pub type CResult = Result<(), CollectError>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SleepSpan {
    pub start: f64,
    pub end: f64,
    /// 実際に眠っていた秒数（mach_continuous_time - mach_absolute_time の増分）
    pub secs: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct TickCtx {
    /// 壁時計（UNIX 秒）
    pub now: f64,
    /// 前回の tick から起きていた秒数（スリープ分は含まない）
    pub dt_awake: f64,
    /// 前回の tick との間にスリープがあれば、その区間
    pub sleep: Option<SleepSpan>,
}

pub struct MinuteCtx<'a> {
    pub now: f64,
    pub counters: &'a mut CounterTracker,
}

impl MinuteCtx<'_> {
    pub fn now_i64(&self) -> i64 {
        self.now as i64
    }
}

pub trait Collector {
    fn id(&self) -> &'static str;

    /// 有効化時（起動時・設定でオンにしたとき・再試行時）に呼ばれる。
    fn start(&mut self) -> CResult {
        Ok(())
    }

    /// 数秒ごと（`sample_interval_secs`）。瞬間値・状態の積算用。
    fn tick(&mut self, _ctx: &TickCtx, _rec: &mut Recorder) -> CResult {
        Ok(())
    }

    /// 1 分ごと（分の境界）。累積カウンタ・低頻度のゲージ用。
    fn minute(&mut self, _ctx: &mut MinuteCtx, _rec: &mut Recorder) -> CResult {
        Ok(())
    }

    /// 無効化時。前回値などの内部状態を捨てること（再開時に空白期間を積算しないため）。
    fn stop(&mut self) {}
}

/// 全コレクター（registry::COLLECTORS と同じ順）。
pub fn all(paths: &Paths) -> Vec<Box<dyn Collector>> {
    let hub = input::InputHub::new();
    vec![
        Box::new(system::System::default()),
        Box::new(thermal::Thermal::default()),
        Box::new(temps::Temps::default()),
        Box::new(power::Power::default()),
        Box::new(soc_energy::SocEnergy::default()),
        Box::new(fans::Fans::default()),
        Box::new(battery::Battery::default()),
        Box::new(lid::Lid::default()),
        Box::new(lid_angle::LidAngle::default()),
        Box::new(network::Network),
        Box::new(wifi::Wifi::default()),
        Box::new(memory::Memory),
        Box::new(disk::Disk),
        Box::new(ssd_health::SsdHealth::default()),
        Box::new(storage::Storage),
        Box::new(input::Keyboard::new(hub.clone())),
        Box::new(input::Shortcuts::new(hub.clone())),
        Box::new(input::Mouse::new(hub.clone())),
        Box::new(clipboard::Clipboard),
        Box::new(apps::Apps::new(hub)),
        Box::new(spaces::Spaces),
        Box::new(displays::Displays::default()),
        Box::new(usb::Usb::default()),
        Box::new(media::Audio::default()),
        Box::new(media::Mic::default()),
        Box::new(media::Camera::default()),
        Box::new(selfstats::SelfStats::new(paths.clone())),
    ]
}

/// 状態の滞在秒数を積算する小道具（前回の状態に区間を割り当てる）。
#[derive(Debug, Default)]
pub struct StateTimer<T: Copy + PartialEq> {
    prev: Option<T>,
}

impl<T: Copy + PartialEq> StateTimer<T> {
    /// 新しい観測値を入れ、(前回の状態, 変化したか) を返す。初回は (None, false)。
    pub fn observe(&mut self, now: T) -> (Option<T>, bool) {
        let prev = self.prev.replace(now);
        (prev, prev.is_some_and(|p| p != now))
    }

    pub fn current(&self) -> Option<T> {
        self.prev
    }

    pub fn reset(&mut self) {
        self.prev = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collectors_match_registry() {
        let paths = Paths::new(Some(std::env::temp_dir()));
        let ids: Vec<&str> = all(&paths).iter().map(|c| c.id()).collect();
        let reg: Vec<&str> = macodo_core::registry::COLLECTORS.iter().map(|c| c.id).collect();
        assert_eq!(ids, reg);
    }

    #[test]
    fn state_timer() {
        let mut t = StateTimer::default();
        assert_eq!(t.observe(1), (None, false));
        assert_eq!(t.observe(1), (Some(1), false));
        assert_eq!(t.observe(2), (Some(1), true));
    }
}
