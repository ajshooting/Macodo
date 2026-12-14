//! バッテリー・電源（IORegistry の AppleSmartBattery）。
//!
//! キー名は非公開（ドキュメント無し）なので、取れなければその項目だけ記録しない。
//! macOS 27.2 / M3 で確認済み（トップレベル）: ExternalConnected, IsCharging, CurrentCapacity, MaxCapacity,
//! CycleCount, AdapterDetails.Watts。`BatteryData` 内: AppleRawMaxCapacity, NominalChargeCapacity,
//! DesignCapacity。Temperature は macOS 27.2 では公開されていない（取れれば記録する）。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, MinuteCtx, StateTimer, TickCtx};
use crate::sys::{cf, iokit::IoObject};

/// 劣化系（容量・サイクル数）は変化が遅いので 1 時間に 1 回読む。
const HEALTH_INTERVAL_SECS: f64 = 3600.0;

#[derive(Default)]
pub struct Battery {
    svc: Option<IoObject>,
    ac: StateTimer<bool>,
    charging: StateTimer<bool>,
    watts: Option<i64>,
    last_health: f64,
}

impl Battery {
    fn svc(&self) -> Result<&IoObject, CollectError> {
        self.svc.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))
    }

    /// トップレベル → `BatteryData` 辞書の順に探す。
    /// macOS 27 では AppleRawMaxCapacity / NominalChargeCapacity / DesignCapacity は
    /// トップレベルから消え、`BatteryData` の中にだけある。
    fn int(&self, key: &str) -> Option<i64> {
        let svc = self.svc.as_ref()?;
        if let Some(v) = svc.property(key).and_then(|v| cf::as_i64(&v)) {
            return Some(v);
        }
        let data = svc.property("BatteryData")?;
        cf::dict_get(&data, key).and_then(|v| cf::as_i64(&v))
    }

    fn boolean(&self, key: &str) -> Option<bool> {
        self.svc.as_ref()?.property(key).and_then(|v| cf::as_bool(&v))
    }

    fn adapter_watts(&self) -> Option<i64> {
        let details = self.svc.as_ref()?.property("AdapterDetails")?;
        cf::dict_get(&details, "Watts").and_then(|v| cf::as_i64(&v)).filter(|w| *w > 0)
    }
}

impl Collector for Battery {
    fn id(&self) -> &'static str {
        "battery"
    }

    fn start(&mut self) -> CResult {
        let svc = IoObject::matching("AppleSmartBattery")
            .ok_or_else(|| CollectError::Unavailable("バッテリーがありません".into()))?;
        let installed = svc.property("BatteryInstalled").and_then(|v| cf::as_bool(&v)).unwrap_or(true);
        if !installed {
            return Err(CollectError::Unavailable("バッテリーが装着されていません".into()));
        }
        self.svc = Some(svc);
        self.last_health = 0.0;
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        self.svc()?;
        let ac = self
            .boolean("ExternalConnected")
            .ok_or_else(|| CollectError::Failed("ExternalConnected を読めません".into()))?;
        let charging = self.boolean("IsCharging").unwrap_or(false);
        let dt = ctx.dt_awake;

        let (prev_ac, ac_changed) = self.ac.observe(ac);
        if let Some(prev) = prev_ac {
            if prev {
                rec.add("power.ac_s", dt);
                if let Some(w) = self.watts {
                    rec.dim("power.ac_by_watts_s", &w.to_string(), dt);
                }
            } else {
                rec.add("power.battery_s", dt);
            }
        }
        if ac_changed || (ac && self.watts.is_none()) {
            self.watts = if ac { self.adapter_watts() } else { None };
        }
        if ac_changed {
            if ac {
                rec.add("power.plug_in_count", 1.0);
                rec.event(ctx.now, "ac_connect", self.watts.map(|w| format!("{w}W")));
            } else {
                rec.add("power.unplug_count", 1.0);
                rec.event(ctx.now, "ac_disconnect", None);
            }
        }

        if let (Some(true), _) = self.charging.observe(charging) {
            rec.add("power.charging_s", dt);
        }
        Ok(())
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        self.svc()?;
        if let (Some(cur), Some(max)) = (self.int("CurrentCapacity"), self.int("MaxCapacity"))
            && max > 0 {
                rec.gauge("battery.percent", cur as f64 * 100.0 / max as f64, 60.0);
            }
        if let Some(t) = self.int("Temperature") {
            rec.gauge("battery.temperature_c", t as f64 / 100.0, 60.0);
        }
        if ctx.now - self.last_health >= HEALTH_INTERVAL_SECS {
            self.last_health = ctx.now;
            for (key, metric) in [
                ("AppleRawMaxCapacity", "battery.raw_max_mah"),
                ("NominalChargeCapacity", "battery.nominal_mah"),
                ("DesignCapacity", "battery.design_mah"),
                ("CycleCount", "battery.cycle_count"),
            ] {
                if let Some(v) = self.int(key) {
                    rec.gauge(metric, v as f64, 60.0);
                }
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        *self = Battery::default();
    }
}
