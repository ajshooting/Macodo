//! 稼働状態: 起きていた時間 = アクティブ + アイドル + ロック中。スリープ時間と回数。
//!
//! - アクティブ/アイドル: IOHIDSystem の `HIDIdleTime`（最後の入力からの経過）。権限不要。
//! - ロック: `CGSessionCopyCurrentDictionary` の `CGSSessionScreenIsLocked`。
//! - スリープ: デーモンが単調時計の差から求めた区間（`TickCtx::sleep`）。
//!   眠っていた分は実際の時刻の 1 分バケットへ後付けで割り振る。

use macodo_core::record::Recorder;

use super::{CResult, Collector, StateTimer, TickCtx};
use crate::sys::{self, cf, cg, iokit::IoObject};

/// 最後の入力からこの秒数以内なら「アクティブ」。
const IDLE_THRESHOLD_SECS: f64 = 120.0;

#[derive(Default)]
pub struct System {
    hid: Option<IoObject>,
    locked: StateTimer<bool>,
}

impl System {
    fn idle_secs(&self) -> Option<f64> {
        let v = self.hid.as_ref()?.property("HIDIdleTime")?;
        cf::as_f64(&v).map(|ns| ns / 1e9)
    }
}

impl Collector for System {
    fn id(&self) -> &'static str {
        "system"
    }

    fn start(&mut self) -> CResult {
        self.hid = IoObject::matching("IOHIDSystem");
        if self.hid.is_none() {
            log::warn!("system: IOHIDSystem が見つからないため、アクティブ/アイドルは記録しません");
        }
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let dt = ctx.dt_awake;
        rec.add("system.awake_s", dt);

        if let Some(s) = ctx.sleep {
            rec.spread("system.sleep_s", s.start, s.end, s.secs);
            rec.add("system.sleep_count", 1.0);
            rec.event(s.start, "sleep", sys::pm_root_string("Last Sleep Reason"));
            rec.event(s.end, "wake", sys::pm_root_string("Wake Reason"));
        }

        let locked_now = cg::screen_locked();
        let prev_locked = match locked_now {
            Some(l) => {
                let (prev, changed) = self.locked.observe(l);
                if changed {
                    rec.event(ctx.now, if l { "lock" } else { "unlock" }, None);
                }
                prev.unwrap_or(l)
            }
            None => self.locked.current().unwrap_or(false),
        };

        if dt > 0.0 {
            if prev_locked {
                rec.add("system.locked_s", dt);
            } else if let Some(idle) = self.idle_secs() {
                // 区間 [now-dt, now] のうち「最後の入力から閾値以内」だった部分をアクティブとする
                let active = (IDLE_THRESHOLD_SECS + dt - idle).clamp(0.0, dt);
                rec.add("system.active_s", active);
                rec.add("system.idle_s", dt - active);
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.hid = None;
        self.locked.reset();
    }
}
