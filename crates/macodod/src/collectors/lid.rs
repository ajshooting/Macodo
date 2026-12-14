//! フタの開閉（IOPMrootDomain の `AppleClamshellState`）。
//!
//! 「閉じる → すぐスリープ → 開けて復帰」はポーリングでは閉じた状態が見えない。
//! そこで、スリープをまたいだ前後がどちらも「開」で、スリープ理由が Clamshell なら
//! 1 回閉じて 1 回開けたものとして数える。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, StateTimer, TickCtx};
use crate::sys::{self, cf, iokit::IoObject};

#[derive(Default)]
pub struct Lid {
    root: Option<IoObject>,
    closed: StateTimer<bool>,
}

impl Lid {
    fn read(&self) -> Option<bool> {
        self.root.as_ref()?.property("AppleClamshellState").and_then(|v| cf::as_bool(&v))
    }
}

impl Collector for Lid {
    fn id(&self) -> &'static str {
        "lid"
    }

    fn start(&mut self) -> CResult {
        self.root = IoObject::matching("IOPMrootDomain");
        if self.read().is_none() {
            self.root = None;
            return Err(CollectError::Unavailable("フタ（クラムシェル）がありません".into()));
        }
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let closed = self.read().ok_or_else(|| CollectError::Failed("AppleClamshellState を読めません".into()))?;
        let (prev, changed) = self.closed.observe(closed);
        if prev == Some(true) {
            rec.add("lid.closed_awake_s", ctx.dt_awake);
        }
        if changed {
            if closed {
                rec.add("lid.close_count", 1.0);
                rec.event(ctx.now, "lid_close", None);
            } else {
                rec.add("lid.open_count", 1.0);
                rec.event(ctx.now, "lid_open", None);
            }
        } else if let (Some(false), false, Some(s)) = (prev, closed, ctx.sleep) {
            let reason = sys::pm_root_string("Last Sleep Reason").unwrap_or_default();
            if reason.contains("Clamshell") {
                rec.add("lid.close_count", 1.0);
                rec.add("lid.open_count", 1.0);
                rec.event(s.start, "lid_close", Some("inferred".into()));
                rec.event(s.end, "lid_open", Some("inferred".into()));
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        *self = Lid::default();
    }
}
