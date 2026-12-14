//! 外部ディスプレイの接続時間と接続回数（CGGetOnlineDisplayList）。
//! 個体はベンダー・モデル・シリアル番号で区別する。

use std::collections::BTreeMap;

use macodo_core::record::Recorder;

use super::{CResult, Collector, TickCtx};
use crate::sys::cgevent;

#[derive(Default)]
pub struct Displays {
    prev: Option<BTreeMap<String, String>>,
}

impl Collector for Displays {
    fn id(&self) -> &'static str {
        "displays"
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let now: BTreeMap<String, String> = cgevent::online_displays()
            .into_iter()
            .filter(|d| !d.builtin)
            .map(|d| (d.key(), format!("{}x{} px", d.pixels.0, d.pixels.1)))
            .collect();
        if let Some(prev) = &self.prev {
            for (k, label) in &now {
                if !prev.contains_key(k) {
                    rec.add("display.connect_count", 1.0);
                    rec.event(ctx.now, "display_connect", Some(format!("{k} {label}")));
                }
            }
            for k in prev.keys() {
                if !now.contains_key(k) {
                    rec.event(ctx.now, "display_disconnect", Some(k.clone()));
                }
            }
            // 前回も今回もつながっていたものだけ時間を積算
            let mut any = false;
            for (k, label) in &now {
                if prev.contains_key(k) {
                    any = true;
                    rec.dim("display.dev.connected_s", k, ctx.dt_awake);
                    rec.dim_label("display", k, label);
                }
            }
            if any {
                rec.add("display.external_s", ctx.dt_awake);
            }
        }
        self.prev = Some(now);
        Ok(())
    }

    fn stop(&mut self) {
        self.prev = None;
    }
}
