//! フタの角度（ヒンジの角度センサー、非公開 HID）。5 秒ごとに読み、平均・最小・最大と、
//! 10° ごとの滞在時間（分布）を記録する。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, TickCtx};
use crate::sys::lidangle::LidAngleSensor;

#[derive(Default)]
pub struct LidAngle {
    sensor: Option<LidAngleSensor>,
}

/// 10° ごとの区間（"000"〜"180"）。
pub fn bucket(angle: f64) -> String {
    format!("{:03}", ((angle / 10.0).floor() * 10.0).clamp(0.0, 180.0) as u32)
}

impl Collector for LidAngle {
    fn id(&self) -> &'static str {
        "lid_angle"
    }

    fn start(&mut self) -> CResult {
        self.sensor = Some(LidAngleSensor::open().map_err(CollectError::Unavailable)?);
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let s = self.sensor.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))?;
        let angle = s.angle().ok_or_else(|| CollectError::Failed("角度を読めません".into()))?;
        let dt = ctx.dt_awake.max(0.001);
        rec.gauge("lid.angle_deg", angle, dt);
        if ctx.dt_awake > 0.0 {
            rec.dim("lid.angle_s", &bucket(angle), ctx.dt_awake);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.sensor = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets() {
        assert_eq!(bucket(0.0), "000");
        assert_eq!(bucket(107.9), "100");
        assert_eq!(bucket(110.0), "110");
        assert_eq!(bucket(200.0), "180");
    }
}
