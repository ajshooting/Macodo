//! USB 機器の抜き差しと接続時間（IOUSBHostDevice を tick ごとに見る。ハブは除く）。

use std::collections::BTreeMap;

use macodo_core::record::Recorder;

use super::{CResult, Collector, TickCtx};
use crate::sys::{cf, iokit::IoObject};

#[derive(Default)]
pub struct Usb {
    prev: Option<BTreeMap<String, String>>,
}

/// 接続中の USB 機器: キー（vendor:product@location）→ 表示名
pub fn devices() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for d in IoObject::all_matching("IOUSBHostDevice") {
        let int = |k: &str| d.property(k).and_then(|v| cf::as_i64(&v));
        if int("bDeviceClass") == Some(9) {
            continue; // ハブ
        }
        let (Some(vid), Some(pid), Some(loc)) = (int("idVendor"), int("idProduct"), int("locationID")) else { continue };
        let name = d
            .property("USB Product Name")
            .and_then(|v| cf::as_string(&v))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| format!("USB {vid:04x}:{pid:04x}"));
        out.insert(format!("{vid:04x}:{pid:04x}@{loc:08x}"), name);
    }
    out
}

impl Collector for Usb {
    fn id(&self) -> &'static str {
        "usb"
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let now = devices();
        if let Some(prev) = &self.prev {
            for (k, name) in &now {
                rec.dim_label("usb", k, name);
                if prev.contains_key(k) {
                    rec.dim("usb.dev.connected_s", k, ctx.dt_awake);
                } else {
                    rec.add("usb.connect_count", 1.0);
                    rec.dim("usb.dev.connects", k, 1.0);
                    rec.event(ctx.now, "usb_connect", Some(name.clone()));
                }
            }
            for (k, name) in prev {
                if !now.contains_key(k) {
                    rec.event(ctx.now, "usb_disconnect", Some(name.clone()));
                }
            }
        }
        self.prev = Some(now);
        Ok(())
    }

    fn stop(&mut self) {
        self.prev = None;
    }
}
