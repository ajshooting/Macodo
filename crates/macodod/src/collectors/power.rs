//! マシン全体の消費電力（W）と電力量（J）。AppleSMC の瞬間値を tick ごとに読み、
//! **起きていた区間だけ**台形積分して J にする（スリープ中の消費は数えない）。
//!
//! - `PSTR`: システム全体の消費電力（W, `flt `）
//! - `PDTR`: AC アダプタからの入力電力（W）。アダプタ未接続なら 0
//!
//! AppleSmartBattery の `PowerTelemetryData` も候補だったが、累積値の単位と起点がキーごとに
//! ばらばらで更新も約 15 秒ごとなので採用していない（docs/PLATFORM-NOTES.md）。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, TickCtx};
use crate::sys::smc::Smc;

#[derive(Default)]
pub struct Power {
    smc: Option<Smc>,
    prev_system: Option<f64>,
    prev_adapter: Option<f64>,
}

fn read_w(smc: &Smc, key: &str) -> Option<f64> {
    smc.read_f64(key).filter(|w| (0.0..2000.0).contains(w))
}

impl Collector for Power {
    fn id(&self) -> &'static str {
        "power"
    }

    fn start(&mut self) -> CResult {
        let smc = Smc::open().ok_or_else(|| CollectError::Unavailable("AppleSMC を開けません".into()))?;
        if read_w(&smc, "PSTR").is_none() {
            return Err(CollectError::Unavailable("SMC に PSTR（システム電力）がありません".into()));
        }
        self.smc = Some(smc);
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let smc = self.smc.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))?;
        let dt = ctx.dt_awake;
        let awake_only = ctx.sleep.is_none();

        let system = read_w(smc, "PSTR").ok_or_else(|| CollectError::Failed("PSTR を読めません".into()))?;
        if let (Some(prev), true) = (self.prev_system, awake_only) {
            rec.add("energy.system_j", (prev + system) / 2.0 * dt);
        }
        self.prev_system = Some(system);
        rec.gauge("energy.system_w", system, dt.max(0.001));

        if let Some(adapter) = read_w(smc, "PDTR") {
            if let (Some(prev), true) = (self.prev_adapter, awake_only) {
                rec.add("energy.adapter_j", (prev + adapter) / 2.0 * dt);
            }
            self.prev_adapter = Some(adapter);
        }
        Ok(())
    }

    fn stop(&mut self) {
        *self = Power::default();
    }
}
