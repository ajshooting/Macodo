//! サーマルプレッシャー。`ProcessInfo.thermalState` の元になっている notify キー
//! （kOSThermalNotificationPressureLevelName）を直接読む。macOS では 0..=4 の 5 段階。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, StateTimer, TickCtx};
use crate::sys::notify::{NotifyToken, thermal_pressure_name};

#[derive(Default)]
pub struct Thermal {
    token: Option<NotifyToken>,
    level: StateTimer<u64>,
}

pub fn level_name(level: u64) -> &'static str {
    match level {
        0 => "nominal",
        1 => "moderate",
        2 => "heavy",
        3 => "trapping",
        _ => "sleeping",
    }
}

fn level_metric(level: u64) -> &'static str {
    match level {
        0 => "thermal.nominal_s",
        1 => "thermal.moderate_s",
        2 => "thermal.heavy_s",
        3 => "thermal.trapping_s",
        _ => "thermal.sleeping_s",
    }
}

impl Collector for Thermal {
    fn id(&self) -> &'static str {
        "thermal"
    }

    fn start(&mut self) -> CResult {
        self.token = Some(
            NotifyToken::register(thermal_pressure_name())
                .ok_or_else(|| CollectError::Unavailable("thermal pressure notify key を登録できません".into()))?,
        );
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let token = self.token.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))?;
        let level = token.state().ok_or_else(|| CollectError::Failed("notify_get_state failed".into()))?;
        let (prev, changed) = self.level.observe(level);
        if let Some(p) = prev {
            rec.add(level_metric(p), ctx.dt_awake);
        }
        if changed {
            rec.event(ctx.now, "thermal", Some(level_name(level).to_string()));
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.token = None;
        self.level.reset();
    }
}
