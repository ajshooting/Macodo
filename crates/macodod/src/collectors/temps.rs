//! 温度センサー（SMC の T で始まるキー、約 170 個）。
//!
//! - 起動時に一度だけキーを列挙し、温度らしい値（5〜150 ℃）を返すものだけを残す
//! - 15 秒ごとに全部読み（型とサイズは覚えておき、1 キー 1 回の呼び出し）、部品ごとの最高温度をゲージに、
//!   センサーごとの最新・最高・最低を `sensor` 表に入れる
//! - キー名から部品を推定する（Apple は位置を公開していない）。対応は `group()`

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, TickCtx};
use crate::sys::smc::{Smc, fourcc};

const INTERVAL_SECS: f64 = 15.0;

struct Key {
    name: String,
    code: u32,
    data_type: String,
    size: u32,
    group: &'static str,
}

#[derive(Default)]
pub struct Temps {
    smc: Option<Smc>,
    keys: Vec<Key>,
    since_last: f64,
}

/// 実測の温度計ではない校正基準値（IORegistry 上の `PMU tcal` / `PMU2 tcal` 等）は除外する。
pub fn is_excluded(key: &str) -> bool {
    matches!(key, "TP0Z" | "TR0Z")
}

/// キー名から部品を推定する（慣習的な命名と実測による。順番に意味があるので注意）。
pub fn group(key: &str) -> &'static str {
    let p = |s: &str| key.starts_with(s);
    if p("Tp") || p("TCM") {
        "cpu_p"
    } else if p("Te") {
        "cpu_e"
    } else if p("Tg") {
        "gpu"
    } else if key == "Ts1P" || key == "TsOP" || key == "Ts0P" {
        "palm"
    } else if p("Ts0") || p("Th") || key == "TVD0" {
        "soc"
    } else if p("TB") || p("TG") {
        "battery"
    } else if p("TH") {
        "ssd"
    } else if p("TW") {
        "wifi"
    } else if p("TD") {
        "display"
    } else if p("Ta") || key == "TAOL" || key == "TVA0" {
        "air"
    } else if p("TVS") {
        "skin"
    } else if p("TC") || p("TI") {
        "io"
    } else if p("TP") || p("TR") || p("TM") || p("TS") {
        "power"
    } else {
        "other"
    }
}

impl Collector for Temps {
    fn id(&self) -> &'static str {
        "temps"
    }

    fn start(&mut self) -> CResult {
        let smc = Smc::open().ok_or_else(|| CollectError::Unavailable("AppleSMC を開けません".into()))?;
        let n = smc.key_count().ok_or_else(|| CollectError::Unavailable("SMC のキー数を読めません".into()))?;
        let mut keys = Vec::new();
        for i in 0..n {
            let Some(name) = smc.key_at(i) else { continue };
            if !name.starts_with('T') || is_excluded(&name) {
                continue;
            }
            let Some((t, size)) = smc.key_type(&name) else { continue };
            if t != "flt " && t != "ioft" {
                continue;
            }
            let code = fourcc(&name);
            match smc.read_known(code, &t, size) {
                Some(v) if (5.0..150.0).contains(&v) => {
                    let group = group(&name);
                    keys.push(Key { name, code, data_type: t, size, group });
                }
                _ => {}
            }
        }
        if keys.is_empty() {
            return Err(CollectError::Unavailable("温度センサーが見つかりません".into()));
        }
        log::info!("temps: {} 個の温度センサー", keys.len());
        self.keys = keys;
        self.smc = Some(smc);
        self.since_last = INTERVAL_SECS; // 最初の tick ですぐ読む
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        self.since_last += ctx.dt_awake;
        if self.since_last < INTERVAL_SECS {
            return Ok(());
        }
        let weight = self.since_last.min(INTERVAL_SECS * 2.0);
        self.since_last = 0.0;
        let smc = self.smc.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))?;
        let ts = ctx.now as i64;
        let mut maxes: std::collections::BTreeMap<&'static str, f64> = Default::default();
        let mut overall = f64::MIN;
        let mut display = (0.0, 0usize);
        let mut read = 0;
        for k in &self.keys {
            let Some(v) = smc.read_known(k.code, &k.data_type, k.size) else { continue };
            // コア休止時などに 0.0 ℃ 付近の無効値が返ることがあるため、起動時と同じ有効範囲で弾く
            if !(5.0..150.0).contains(&v) {
                continue;
            }
            read += 1;
            rec.sensor("temp", &k.name, k.group, v, ts);
            overall = overall.max(v);
            let m = maxes.entry(k.group).or_insert(f64::MIN);
            *m = m.max(v);
            if k.group == "display" {
                display.0 += v;
                display.1 += 1;
            }
        }
        if read == 0 {
            return Err(CollectError::Failed("温度センサーを読めません".into()));
        }
        rec.gauge("temp.max_c", overall, weight);
        for (g, metric) in [
            ("battery", "temp.battery_c"),
            ("ssd", "temp.ssd_c"),
            ("palm", "temp.palm_c"),
            ("power", "temp.power_c"),
            ("gpu", "temp.gpu_c"),
        ] {
            if let Some(v) = maxes.get(g) {
                rec.gauge(metric, *v, weight);
            }
        }
        let cpu = [maxes.get("cpu_p"), maxes.get("cpu_e")].into_iter().flatten().cloned().fold(f64::MIN, f64::max);
        if cpu > f64::MIN {
            rec.gauge("temp.cpu_c", cpu, weight);
        }
        if display.1 > 0 {
            rec.gauge("temp.display_c", display.0 / display.1 as f64, weight);
        }
        Ok(())
    }

    fn stop(&mut self) {
        *self = Temps::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups() {
        assert_eq!(group("Tp0Q"), "cpu_p");
        assert_eq!(group("TCMz"), "cpu_p");
        assert_eq!(group("Te04"), "cpu_e");
        assert_eq!(group("Tg0C"), "gpu");
        assert_eq!(group("Ts1P"), "palm");
        assert_eq!(group("TsOP"), "palm");
        assert_eq!(group("Ts0P"), "palm");
        assert_eq!(group("Ts0G"), "soc");
        assert_eq!(group("TVD0"), "soc");
        assert_eq!(group("TVS0"), "skin");
        assert_eq!(group("TVSx"), "skin");
        assert_eq!(group("TB0T"), "battery");
        assert_eq!(group("TG0B"), "battery");
        assert_eq!(group("TH0a"), "ssd");
        assert_eq!(group("TD12"), "display");
        assert_eq!(group("TVA0"), "air");
        assert_eq!(group("TCHP"), "io");
        assert_eq!(group("TSCD"), "power");
        assert_eq!(group("TPD0"), "power");
        assert!(is_excluded("TR0Z"));
        assert!(is_excluded("TP0Z"));
        assert!(!is_excluded("TR1d"));
    }
}
