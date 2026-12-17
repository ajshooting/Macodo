//! 参照系の CLI（status / stats / config / export / probe）。
//! DB は読み取り専用で開く（書き手はデーモンだけ）。

use std::io::{BufWriter, Write};
use std::time::Duration;

use macodo_core::config::Config;
use macodo_core::counter::CounterTracker;
use macodo_core::export::{self, Format, Table};
use macodo_core::paths::Paths;
use macodo_core::record::Recorder;
use macodo_core::registry;
use macodo_core::timeutil::{format_local, local_day_start, next_local_day_start, now_f64, parse_local_date};
use macodo_core::{db, query};

use crate::collectors::{self, MinuteCtx, TickCtx};
use crate::daemon::VERSION;
use crate::sys::{self, clock::Clock};

type R = Result<(), String>;

fn e<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

// ---------------------------------------------------------------- 表示用の整形

pub fn fmt_bytes(v: f64) -> String {
    const U: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut x = v;
    let mut i = 0;
    while x.abs() >= 1000.0 && i < U.len() - 1 {
        x /= 1000.0;
        i += 1;
    }
    if i == 0 { format!("{x:.0} B") } else { format!("{x:.2} {}", U[i]) }
}

pub fn fmt_secs(v: f64) -> String {
    if v < 60.0 {
        format!("{v:.0} 秒")
    } else if v < 3600.0 {
        format!("{:.1} 分", v / 60.0)
    } else if v < 172_800.0 {
        format!("{:.2} 時間", v / 3600.0)
    } else {
        format!("{:.2} 日", v / 86_400.0)
    }
}

pub fn fmt_count(v: f64) -> String {
    let n = v.round() as i64;
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// J を読みやすい単位に（Wh / kWh も併記）。
pub fn fmt_energy(j: f64) -> String {
    if j >= 3.6e6 {
        format!("{:.3} kWh", j / 3.6e6)
    } else if j >= 3600.0 {
        format!("{:.2} Wh ({} J)", j / 3600.0, fmt_count(j))
    } else {
        format!("{j:.1} J")
    }
}

pub fn fmt_distance(m: f64) -> String {
    if m >= 1000.0 { format!("{:.3} km", m / 1000.0) } else { format!("{m:.2} m") }
}

pub fn fmt_value(unit: &str, v: f64) -> String {
    match unit {
        "bytes" => fmt_bytes(v),
        "s" => fmt_secs(v),
        "us" if v < 1e6 => format!("{:.1} ms", v / 1e3),
        "us" => fmt_secs(v / 1e6),
        "count" | "pages" => fmt_count(v),
        "%" => format!("{v:.1} %"),
        "degC" => format!("{v:.1} °C"),
        "mAh" => format!("{v:.0} mAh"),
        "J" => fmt_energy(v),
        "W" => format!("{v:.1} W"),
        "rpm" => format!("{v:.0} rpm"),
        "deg" => format!("{v:.0}°"),
        "h" => format!("{} 時間", fmt_count(v)),
        "rev" => format!("{} 回転", fmt_count(v)),
        "m" => fmt_distance(v),
        _ => format!("{v} {unit}"),
    }
}

// ---------------------------------------------------------------- status

pub fn status(paths: &Paths) -> R {
    println!("Macodo v{VERSION}");
    println!("データ: {}", paths.dir.display());
    let cfg = Config::load(&paths.config()).unwrap_or_default();
    let conn = match db::open_readonly(&paths.db()) {
        Ok(c) => c,
        Err(err) => {
            println!("{err}");
            return Ok(());
        }
    };
    println!("DB: {}（WAL 込み）", fmt_bytes(paths.db_total_bytes() as f64));

    let now = now_f64() as i64;
    match query::kv(&conn, "daemon.last_flush").map_err(e)?.and_then(|s| s.parse::<i64>().ok()) {
        Some(t) => {
            let pid = query::kv(&conn, "daemon.pid").map_err(e)?.and_then(|s| s.parse::<i32>().ok());
            let alive = pid.is_some_and(|p| unsafe { libc::kill(p, 0) } == 0);
            println!(
                "デーモン: {}（最終書き込み {}、{} 秒前）",
                if alive { format!("稼働中 pid {}", pid.unwrap_or(0)) } else { "停止中".to_string() },
                format_local(t),
                now - t
            );
        }
        None => println!("デーモン: まだ書き込んでいません（起動後、最初の分の区切りで書き込みます）"),
    }

    println!("\nコレクター:");
    for c in query::collectors(&conn).map_err(e)? {
        let on = cfg.is_enabled(&c.id);
        let state = if !on { "オフ".to_string() } else { c.state.clone().unwrap_or_else(|| "-".into()) };
        let span = match (c.covered_since, c.covered_until) {
            (Some(a), Some(b)) => format!("{} 〜 {}", format_local(a), format_local(b)),
            _ => String::new(),
        };
        println!("  {:<10} {:<10} {:<14} {}", c.id, state, c.title, span);
        if let Some(d) = c.detail.filter(|_| on) {
            println!("             └ {d}");
        }
        if c.error_count > 0 {
            println!("             └ エラー {} 回（最後: {}）", c.error_count, c.last_error.unwrap_or_default());
        }
    }

    let events = query::recent_events(&conn, 10).map_err(e)?;
    if !events.is_empty() {
        println!("\n最近のイベント:");
        for ev in events {
            println!(
                "  {}  {:<14} {}",
                format_local(ev.ts as i64),
                ev.kind,
                ev.detail.unwrap_or_default()
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- stats

pub fn stats(paths: &Paths, today: bool) -> R {
    let conn = db::open_readonly(&paths.db()).map_err(e)?;
    let now = now_f64() as i64;
    let rows = if today {
        println!("今日（{} 〜）", format_local(local_day_start(now)));
        query::counters_between(&conn, local_day_start(now), now + 60).map_err(e)?
    } else {
        println!("生涯累計");
        query::lifetime_counters(&conn).map_err(e)?
    };
    // 機能ごとに registry の順でまとめる
    let order = |c: &str| registry::COLLECTORS.iter().position(|d| d.id == c).unwrap_or(usize::MAX);
    let mut rows = rows;
    rows.sort_by(|a, b| (order(&a.collector), &a.key).cmp(&(order(&b.collector), &b.key)));
    let mut last_collector = String::new();
    for r in &rows {
        if r.collector != last_collector {
            let title = registry::collector(&r.collector).map(|c| c.title).unwrap_or("");
            println!("\n[{}] {}", r.collector, title);
            last_collector = r.collector.clone();
        }
        println!("  {:<26} {:>16}", r.key, fmt_value(&r.unit, r.value));
    }
    if today {
        return Ok(());
    }

    let gauges = query::latest_gauges(&conn).map_err(e)?;
    if !gauges.is_empty() {
        println!("\n最新値");
        for g in gauges {
            println!("  {:<26} {:>16}  ({})", g.key, fmt_value(&g.unit, g.value), format_local(g.ts));
        }
    }
    if let Some((boot, secs)) = query::longest_uptime(&conn).map_err(e)? {
        println!("\n最長無再起動: {}（{} 起動）", fmt_secs(secs as f64), format_local(boot));
    }
    for (metric, title) in [("net.if.rx_bytes", "受信量の多いインターフェース"), ("disk.dev.write_bytes", "書き込みの多いディスク")]
    {
        let top = query::top_dims(&conn, metric, 5).map_err(e)?;
        if !top.is_empty() {
            println!("\n{title}");
            for (key, label, v) in top {
                println!("  {:<10} {:>14}  {}", key, fmt_bytes(v), label.unwrap_or_default());
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- config

pub fn config(paths: &Paths, args: &[String]) -> R {
    let path = paths.config();
    let mut cfg = Config::load(&path).map_err(e)?;
    match args.first().map(String::as_str) {
        None | Some("show") => {
            println!("設定ファイル: {}{}", path.display(), if path.exists() { "" } else { "（未作成・既定値）" });
            println!("\nコレクター:");
            for c in registry::COLLECTORS {
                let on = cfg.is_enabled(c.id);
                let lock = if c.toggleable { "" } else { "（常にオン）" };
                println!("  {:<8} {:<4} {}{}  — {}", c.id, if on { "オン" } else { "オフ" }, c.title, lock, c.description);
            }
            println!("\nsample_interval_secs = {}", cfg.sample_interval_secs);
            println!("flush_every_minutes  = {}", cfg.flush_every_minutes);
            println!("retention.minute_days = {}", cfg.retention.minute_days);
            println!("retention.hour_days   = {}", cfg.retention.hour_days);
            Ok(())
        }
        Some("path") => {
            println!("{}", path.display());
            Ok(())
        }
        Some("set") => {
            let (Some(key), Some(val)) = (args.get(1), args.get(2)) else {
                return Err("使い方: macodod config set <collector|key> <on|off|数値>".into());
            };
            if let Some(c) = registry::collector(key) {
                let on = match val.as_str() {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    _ => return Err(format!("on / off で指定してください: {val}")),
                };
                if !c.toggleable && !on {
                    return Err(format!("{key} はオフにできません"));
                }
                cfg.set_enabled(key, on);
            } else {
                let n: u32 = val.parse().map_err(|_| format!("数値で指定してください: {val}"))?;
                match key.as_str() {
                    "sample_interval_secs" => cfg.sample_interval_secs = n,
                    "flush_every_minutes" => cfg.flush_every_minutes = n,
                    "retention.minute_days" => cfg.retention.minute_days = n,
                    "retention.hour_days" => cfg.retention.hour_days = n,
                    _ => return Err(format!("不明なキー: {key}")),
                }
            }
            cfg.sanitized().save_atomic(&path).map_err(e)?;
            println!("保存しました（稼働中のデーモンは数秒以内に反映します）");
            Ok(())
        }
        Some(other) => Err(format!("不明なサブコマンド: config {other}")),
    }
}

// ---------------------------------------------------------------- export

fn take_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

pub fn export(paths: &Paths, args: &[String]) -> R {
    let table_name = take_value(args, "--table").unwrap_or_else(|| "samples".into());
    let res = take_value(args, "--res").unwrap_or_else(|| "1h".into());
    let format = match take_value(args, "--format").as_deref().unwrap_or("csv") {
        "csv" => Format::Csv,
        "json" => Format::Json,
        f => return Err(format!("--format は csv か json: {f}")),
    };
    let from = match take_value(args, "--from") {
        Some(s) => Some(parse_local_date(&s).ok_or(format!("日付は YYYY-MM-DD: {s}"))?),
        None => None,
    };
    let to = match take_value(args, "--to") {
        // --to の日も含める
        Some(s) => Some(next_local_day_start(parse_local_date(&s).ok_or(format!("日付は YYYY-MM-DD: {s}"))?)),
        None => None,
    };
    let table = Table::parse(&table_name, &res)
        .ok_or(format!("--table samples|dims|events と --res 1m|1h|1d の組み合わせが不正: {table_name} {res}"))?;
    let conn = db::open_readonly(&paths.db()).map_err(e)?;
    let out: Box<dyn Write> = match take_value(args, "--out") {
        Some(p) => Box::new(std::fs::File::create(&p).map_err(|err| format!("{p}: {err}"))?),
        None => Box::new(std::io::stdout().lock()),
    };
    let mut out = BufWriter::new(out);
    let n = export::export(&conn, table, from, to, format, &mut out).map_err(e)?;
    out.flush().map_err(e)?;
    eprintln!("{n} 行を書き出しました");
    Ok(())
}

// ---------------------------------------------------------------- probe

/// 各コレクターを DB に書かずに 3 秒ほど動かし、何が取れるかを表示する（実機確認用）。
pub fn probe(paths: &Paths, args: &[String]) -> R {
    let device = sys::device_info();
    let boot = sys::boot_info();
    println!("機種: {}  起動: {}  ({})", device.model, format_local(boot.boot_ts), boot.uuid);

    let clock = Clock::new();
    let mut tracker = CounterTracker::new(boot.uuid.clone());
    let mut rec = Recorder::new(now_f64() as i64);
    let mut cs: Vec<_> = collectors::all(paths)
        .into_iter()
        .filter(|c| args.is_empty() || args.iter().any(|a| a == c.id()))
        .collect();
    cs.retain_mut(|c| match c.start() {
        Ok(()) => true,
        Err(err) => {
            println!("  {:<8} 開始できません: {err:?}", c.id());
            false
        }
    });

    let mut last_awake = clock.awake();
    for round in 0..3 {
        if round > 0 {
            std::thread::sleep(Duration::from_millis(1500));
        }
        let now = now_f64();
        let awake = clock.awake();
        let ctx = TickCtx { now, dt_awake: awake - last_awake, sleep: None };
        last_awake = awake;
        for c in cs.iter_mut() {
            if let Err(err) = c.tick(&ctx, &mut rec) {
                println!("  {:<8} tick: {err:?}", c.id());
            }
        }
        let mut mctx = MinuteCtx { now, counters: &mut tracker };
        for c in cs.iter_mut() {
            if let Err(err) = c.minute(&mut mctx, &mut rec) {
                println!("  {:<8} minute: {err:?}", c.id());
            }
        }
    }

    let unit = |k: &str| registry::metric(k).map(|m| m.unit).unwrap_or("");
    println!("\nカウンタ（約 3 秒ぶん）");
    for (k, v) in &rec.minute.counters {
        println!("  {:<26} {:>16}", k, fmt_value(unit(k), *v));
    }
    println!("\nゲージ");
    for (k, g) in &rec.minute.gauges {
        println!("  {:<26} {:>16}", k, fmt_value(unit(k), g.mean()));
    }
    if !rec.dims.values.is_empty() {
        println!("\nディメンション別");
        for ((k, d), v) in &rec.dims.values {
            let kind = registry::metric(k).and_then(|m| m.dim).unwrap_or("");
            let label = rec.dims.labels.get(&(kind, d.clone())).cloned().unwrap_or_default();
            println!("  {:<22} {:<10} {:>14}  {}", k, d, fmt_value(unit(k), *v), label);
        }
    }
    if !rec.events.is_empty() {
        println!("\nイベント");
        for ev in &rec.events {
            println!("  {} {} {}", format_local(ev.ts as i64), ev.kind, ev.detail.clone().unwrap_or_default());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- debug（実機調査用）

/// `macodod debug ioreport [group]` など、非公開 API の生の値を見るための調査コマンド。
pub fn debug(args: &[String]) -> R {
    match args.first().map(String::as_str) {
        Some("ioreport") => {
            let group = args.get(1).map(String::as_str).unwrap_or("Energy Model");
            let secs: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2.0);
            let sub = crate::sys::ioreport::Subscription::new(group)
                .ok_or(format!("IOReport: グループ {group} を購読できません"))?;
            let a = sub.sample().ok_or("IOReport: サンプルを取れません")?;
            std::thread::sleep(Duration::from_secs_f64(secs));
            let b = sub.sample().ok_or("IOReport: サンプルを取れません")?;
            println!("{:<28} {:<20} {:<6} {:>20} {:>14} {:>10}", "channel", "subgroup", "unit", "value", "delta", "W");
            for (x, y) in a.iter().zip(b.iter()) {
                let d = y.value - x.value;
                let w = y.joules().zip(x.joules()).map(|(j1, j0)| (j1 - j0) / secs);
                println!(
                    "{:<28} {:<20} {:<6} {:>20} {:>14} {:>10}",
                    y.name,
                    y.subgroup,
                    y.unit,
                    y.value,
                    d,
                    w.map(|w| format!("{w:.3}")).unwrap_or_default()
                );
            }
            Ok(())
        }
        Some("ioreport-energy") => {
            // 全グループから、単位がジュール系のチャネルを探し、更新されているかを見る
            let secs: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
            let sub = crate::sys::ioreport::Subscription::all().ok_or("IOReport: 全チャネルを購読できません")?;
            let a = sub.sample().ok_or("IOReport: サンプルを取れません")?;
            std::thread::sleep(Duration::from_secs_f64(secs));
            let b = sub.sample().ok_or("IOReport: サンプルを取れません")?;
            let mut n = 0;
            for (x, y) in a.iter().zip(b.iter()) {
                if y.joules().is_none() || x.name != y.name {
                    continue;
                }
                n += 1;
                let w = (y.joules().unwrap_or(0.0) - x.joules().unwrap_or(0.0)) / secs;
                println!("{:<22} {:<26} {:<28} {:<4} {:>18} {:>10.3} W", y.group, y.subgroup, y.name, y.unit, y.value, w);
            }
            println!("({n} channels)");
            Ok(())
        }
        Some("keys") => {
            // 上段キー・特殊キーが実機でどのイベントとして届くかを見る。
            // 文字キー（キーコード 0〜95 のうち F キー・音量キー以外）は表示しない。
            use crate::collectors::input::{decode_aux_key, media_key_name};
            use crate::sys::cgevent;
            let secs: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30.0);
            let mask = cgevent::mask(&[
                cgevent::EV_KEY_DOWN,
                cgevent::EV_KEY_UP,
                cgevent::EV_FLAGS_CHANGED,
                cgevent::EV_SYSTEM_DEFINED,
            ]);
            let t0 = std::time::Instant::now();
            let handler: cgevent::Handler = Box::new(move |etype, ev| {
                // 経過時間と、イベントを作ったプロセス・ソース（合成された重複を見分けるため）
                let head = format!(
                    "{:>6}ms pid={:<6} src={:<3}",
                    t0.elapsed().as_millis(),
                    cgevent::integer_field(ev, cgevent::FIELD_SOURCE_PID),
                    cgevent::integer_field(ev, cgevent::FIELD_SOURCE_STATE_ID)
                );
                match etype {
                    cgevent::EV_KEY_DOWN | cgevent::EV_KEY_UP => {
                        let kc = cgevent::integer_field(ev, cgevent::FIELD_KEYCODE);
                        if kc >= 96 || matches!(kc, 64 | 72 | 73 | 74 | 79 | 80 | 90) {
                            let rep = cgevent::integer_field(ev, cgevent::FIELD_KEY_AUTOREPEAT);
                            let kind = if etype == cgevent::EV_KEY_DOWN { "keyDown" } else { "keyUp  " };
                            println!("{head} {kind}     keycode={kc:<4} repeat={rep} flags={:#010x}", cgevent::flags(ev));
                        }
                    }
                    cgevent::EV_FLAGS_CHANGED => {
                        let kc = cgevent::integer_field(ev, cgevent::FIELD_KEYCODE);
                        if kc == 63 {
                            println!("{head} flagsChanged keycode=63 (fn) flags={:#010x}", cgevent::flags(ev));
                        }
                    }
                    cgevent::EV_SYSTEM_DEFINED => {
                        let st = cgevent::integer_field(ev, cgevent::FIELD_SYSDEF_SUBTYPE);
                        let d1 = cgevent::integer_field(ev, cgevent::FIELD_SYSDEF_DATA1);
                        match decode_aux_key(st, d1) {
                            Some((t, down, rep)) => println!(
                                "{head} sysDefined  keytype={t:<3} {} repeat={} name={}",
                                if down { "down" } else { "up  " },
                                rep as u8,
                                media_key_name(t).unwrap_or("(数えない)")
                            ),
                            None if st != 7 => println!("{head} sysDefined  subtype={st} data1={d1:#x}"),
                            None => {}
                        }
                    }
                    _ => {}
                }
            });
            let tap = cgevent::EventTap::start("debug-keys", mask, handler)?;
            println!("{secs} 秒間、上段のキー（明るさ・音量・再生など）や fn を押してください。文字キーは表示しません。");
            std::thread::sleep(Duration::from_secs_f64(secs));
            drop(tap);
            Ok(())
        }
        Some("lid-angle") => {
            let s = crate::sys::lidangle::LidAngleSensor::open()?;
            for _ in 0..5 {
                let raw = s.raw();
                println!(
                    "raw={}  angle={}",
                    raw.as_deref().map(crate::sys::smc::hex).unwrap_or_else(|| "(読めない)".into()),
                    raw.as_deref().and_then(crate::sys::lidangle::decode).map(|a| format!("{a}°")).unwrap_or_default()
                );
                std::thread::sleep(Duration::from_millis(700));
            }
            Ok(())
        }
        Some("smart") => {
            let (dev, name) = crate::sys::nvme::find_device().ok_or("SMART に対応した NVMe SSD がありません")?;
            let s = crate::sys::nvme::read_smart(&dev)?;
            println!("{name}");
            println!("{s:#?}");
            println!("総書き込み: {}", fmt_bytes(s.data_units_written as f64 * crate::sys::nvme::SmartLog::UNIT_BYTES));
            println!("総読み込み: {}", fmt_bytes(s.data_units_read as f64 * crate::sys::nvme::SmartLog::UNIT_BYTES));
            Ok(())
        }
        Some("smc-list") => {
            // 指定した接頭辞のキーを全部読む（例: debug smc-list P）
            let prefix = args.get(1).cloned().unwrap_or_default();
            let smc = crate::sys::smc::Smc::open().ok_or("AppleSMC を開けません")?;
            let n = smc.key_count().ok_or("#KEY を読めません")?;
            println!("keys: {n}");
            for i in 0..n {
                let Some(k) = smc.key_at(i) else { continue };
                if !k.starts_with(&prefix) {
                    continue;
                }
                if let Some((t, b)) = smc.read_raw(&k) {
                    let v = crate::sys::smc::decode(&t, &b).map(|v| format!("{v:.3}")).unwrap_or_default();
                    println!("{k:<6} {t:<6} {v}");
                }
            }
            Ok(())
        }
        Some("smc") => {
            let smc = crate::sys::smc::Smc::open().ok_or("AppleSMC を開けません")?;
            let keys: Vec<String> = if args.len() > 1 {
                args[1..].to_vec()
            } else {
                let n = smc.read_f64("FNum").unwrap_or(0.0) as usize;
                let mut k = vec!["FNum".to_string()];
                for i in 0..n {
                    for s in ["Ac", "Mn", "Mx", "Tg"] {
                        k.push(format!("F{i}{s}"));
                    }
                }
                k.push("PSTR".into());
                k
            };
            for k in keys {
                match smc.read_raw(&k) {
                    Some((t, b)) => println!(
                        "{k:<6} {t:<6} {:<24} {}",
                        crate::sys::smc::hex(&b),
                        crate::sys::smc::decode(&t, &b).map(|v| format!("{v:.3}")).unwrap_or_default()
                    ),
                    None => println!("{k:<6} (読めません)"),
                }
            }
            Ok(())
        }
        _ => Err("使い方: macodod debug ioreport [group] [秒] | ioreport-energy [秒] | smc [キー ...] | smc-list [接頭辞] | smart | keys [秒]".into()),
    }
}

// ---------------------------------------------------------------- permissions

pub fn permissions(args: &[String]) -> R {
    let ok = crate::sys::cgevent::listen_access();
    println!("入力監視: {}", if ok { "許可されています" } else { "許可されていません" });
    if !ok {
        println!("  キーボード・ショートカットの記録に必要です（マウスなど他の記録は許可が無くても続きます）。");
        println!("  システム設定 > プライバシーとセキュリティ > 入力監視 で「Macodo」を許可してください");
        println!("  （ログイン項目のデーモンは Macodo アプリの許可で判定される。ターミナルから起動した場合はそのターミナル）。");
        println!("  許可は起動時に読まれるので、許可したあとはデーモンを起動し直してください。");
        if args.iter().any(|a| a == "--request") {
            let r = crate::sys::cgevent::request_listen_access();
            println!("許可を求めました: {}", if r { "許可済み" } else { "ダイアログを確認してください" });
        }
    }
    use crate::sys::wifi::{self, Link};
    let wifi = match wifi::current().map(|s| s.link) {
        None => "Wi‑Fi インターフェースがありません".to_string(),
        Some(Link::Disconnected) => "Wi‑Fi につながっていません（読めるかは分かりません）".to_string(),
        Some(Link::Connected(s)) => format!("読めます（{s}）"),
        Some(Link::Hidden) => "読めません（位置情報サービスの許可が必要）".to_string(),
    };
    println!("Wi‑Fi のネットワーク名: {wifi}");
    println!("  任意の機能 wifi に必要です。システム設定 > プライバシーとセキュリティ > 位置情報サービス で「Macodo」を許可してください");
    println!("  （ターミナルから起動した場合は、そのターミナルの許可で判定されます）。");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        assert_eq!(fmt_bytes(999.0), "999 B");
        assert_eq!(fmt_bytes(1_234_567.0), "1.23 MB");
        assert_eq!(fmt_count(1234567.0), "1,234,567");
        assert_eq!(fmt_count(12.0), "12");
        assert_eq!(fmt_secs(90.0), "1.5 分");
    }
}
