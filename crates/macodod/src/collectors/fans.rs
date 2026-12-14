//! ファン（AppleSMC の FNum / F{n}Ac）。
//!
//! 回転数は瞬間値なので tick ごとに読み、**起きていた区間だけ**台形積分して総回転数にする。
//! 間にスリープを挟んだ区間は積分しない（復帰直後の値で長時間ぶんを数えない）。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, TickCtx};
use crate::sys::smc::Smc;

#[derive(Default)]
pub struct Fans {
    smc: Option<Smc>,
    count: usize,
    prev: Vec<Option<f64>>,
}

impl Collector for Fans {
    fn id(&self) -> &'static str {
        "fans"
    }

    fn start(&mut self) -> CResult {
        let smc = Smc::open().ok_or_else(|| CollectError::Unavailable("AppleSMC を開けません".into()))?;
        let n = smc.read_f64("FNum").unwrap_or(0.0) as usize;
        if n == 0 {
            return Err(CollectError::Unavailable("ファンがありません".into()));
        }
        self.count = n.min(8);
        self.prev = vec![None; self.count];
        self.smc = Some(smc);
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let smc = self.smc.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))?;
        let dt = ctx.dt_awake;
        let mut max_rpm: Option<f64> = None;
        let mut any_running = false;
        for i in 0..self.count {
            let Some(rpm) = smc.read_f64(&format!("F{i}Ac")).map(|v| v.max(0.0)) else { continue };
            if let (Some(prev), None) = (self.prev[i], ctx.sleep) {
                let revs = (prev + rpm) / 2.0 * dt / 60.0;
                rec.add("fan.revolutions", revs);
                rec.dim("fan.dev.revolutions", &i.to_string(), revs);
                if prev > 0.0 || rpm > 0.0 {
                    any_running = true;
                }
            }
            self.prev[i] = Some(rpm);
            max_rpm = Some(max_rpm.map_or(rpm, |m: f64| m.max(rpm)));
        }
        let rpm = max_rpm.ok_or_else(|| CollectError::Failed("F0Ac を読めません".into()))?;
        if any_running && ctx.sleep.is_none() {
            rec.add("fan.running_s", dt);
        }
        rec.gauge("fan.rpm", rpm, dt.max(0.001));
        Ok(())
    }

    fn stop(&mut self) {
        *self = Fans::default();
    }
}
