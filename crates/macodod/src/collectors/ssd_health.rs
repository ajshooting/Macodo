//! SSD の寿命（NVMe SMART、**非公開 API**）。1 時間に 1 回だけ読む。
//!
//! 出荷時からの累積（総書き込み量・通電時間など）を瞬間値として記録するので、オドメーターを
//! Macodo を入れた日ではなく、SSD の本当の生涯値から始められる。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, MinuteCtx};
use crate::sys::iokit::IoObject;
use crate::sys::nvme::{self, SmartLog};

const INTERVAL_SECS: f64 = 3600.0;

#[derive(Default)]
pub struct SsdHealth {
    dev: Option<IoObject>,
    last_read: f64,
}

impl Collector for SsdHealth {
    fn id(&self) -> &'static str {
        "ssd_health"
    }

    fn start(&mut self) -> CResult {
        let (dev, _) =
            nvme::find_device().ok_or_else(|| CollectError::Unavailable("SMART に対応した NVMe SSD がありません".into()))?;
        // 読めるかを最初に確かめる（読めない OS なら待機に回す）
        nvme::read_smart(&dev).map_err(CollectError::Unavailable)?;
        self.dev = Some(dev);
        self.last_read = 0.0;
        Ok(())
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        if ctx.now - self.last_read < INTERVAL_SECS {
            return Ok(());
        }
        let dev = self.dev.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))?;
        let s = nvme::read_smart(dev).map_err(CollectError::Failed)?;
        self.last_read = ctx.now;
        let w = 60.0;
        rec.gauge("ssd.percentage_used", s.percentage_used as f64, w);
        rec.gauge("ssd.available_spare", s.available_spare_pct as f64, w);
        rec.gauge("ssd.lifetime_written_bytes", s.data_units_written as f64 * SmartLog::UNIT_BYTES, w);
        rec.gauge("ssd.lifetime_read_bytes", s.data_units_read as f64 * SmartLog::UNIT_BYTES, w);
        rec.gauge("ssd.power_on_hours", s.power_on_hours as f64, w);
        rec.gauge("ssd.power_cycles", s.power_cycles as f64, w);
        rec.gauge("ssd.unsafe_shutdowns", s.unsafe_shutdowns as f64, w);
        rec.gauge("ssd.media_errors", s.media_errors as f64, w);
        if s.temperature_c.is_finite() {
            rec.gauge("ssd.temperature_c", s.temperature_c, w);
        }
        if s.critical_warning != 0 {
            rec.event(ctx.now, "ssd_warning", Some(format!("critical_warning=0x{:02x}", s.critical_warning)));
        }
        Ok(())
    }

    fn stop(&mut self) {
        *self = SsdHealth::default();
    }
}
