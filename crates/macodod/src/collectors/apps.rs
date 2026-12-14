//! 前面アプリ（NSWorkspace の切り替え通知）。アプリ別の前面時間と切り替え回数。
//!
//! 通知はメインスレッドの run loop で届き、`objc::APP_SWITCHES` に積まれる。ここではそれを
//! tick ごとに取り出して、切り替えた時刻で区切って前面時間を積算する。
//! アプリ番号は `InputHub` と共有し、キーボードのタップがアプリ別の打鍵数を数えるのに使う。

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use macodo_core::record::Recorder;
use macodo_core::timeutil::now_f64;

use super::input::InputHub;
use super::{CResult, CollectError, Collector, TickCtx};
use crate::sys::objc::{self, AppInfo};

pub struct Apps {
    hub: Arc<InputHub>,
    current: Option<(u32, f64)>,
}

impl Apps {
    pub fn new(hub: Arc<InputHub>) -> Self {
        Apps { hub, current: None }
    }

    fn intern(&self, app: &AppInfo) -> u32 {
        self.hub.shared.apps.lock().map(|mut t| t.intern(&app.bundle_id, &app.name)).unwrap_or(0)
    }

    fn credit(&self, rec: &mut Recorder, slot: u32, secs: f64) {
        if secs <= 0.0 || slot == 0 {
            return;
        }
        if let Ok(t) = self.hub.shared.apps.lock()
            && let Some((id, name)) = t.ids.get(slot as usize) {
                rec.dim("apps.app.active_s", id, secs);
                rec.dim_label("app", id, name);
            }
    }
}

impl Collector for Apps {
    fn id(&self) -> &'static str {
        "apps"
    }

    fn start(&mut self) -> CResult {
        if !objc::observe_apps(true) {
            return Err(CollectError::Unavailable("NSWorkspace の通知を購読できません".into()));
        }
        for list in [&objc::APP_SWITCHES, &objc::APP_LAUNCHES] {
            if let Ok(mut v) = list.lock() {
                v.clear();
            }
        }
        let slot = objc::frontmost_app().map(|a| self.intern(&a)).unwrap_or(0);
        self.hub.shared.current_app.store(slot, Relaxed);
        self.current = Some((slot, now_f64()));
        Ok(())
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let switches: Vec<(f64, AppInfo)> = match objc::APP_SWITCHES.lock() {
            Ok(mut v) => std::mem::take(&mut *v),
            Err(_) => return Err(CollectError::Failed("APP_SWITCHES lock".into())),
        };
        let launches: Vec<(f64, AppInfo)> = objc::APP_LAUNCHES.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
        for (_, app) in &launches {
            rec.add("apps.launches", 1.0);
            rec.dim("apps.app.launches", &app.bundle_id, 1.0);
            rec.dim_label("app", &app.bundle_id, &app.name);
        }
        let Some((mut slot, mut since)) = self.current else { return Ok(()) };
        if let Some(s) = ctx.sleep {
            since = since.max(s.end); // 眠っていた間は前面時間に数えない
        }
        for (ts, app) in switches {
            let new = self.intern(&app);
            if new == slot {
                continue;
            }
            let ts = ts.clamp(since, ctx.now);
            self.credit(rec, slot, ts - since);
            rec.add("apps.switches", 1.0);
            slot = new;
            since = ts;
            self.hub.shared.current_app.store(slot, Relaxed);
        }
        self.credit(rec, slot, ctx.now - since);
        self.current = Some((slot, ctx.now));
        Ok(())
    }

    fn stop(&mut self) {
        objc::observe_apps(false);
        self.hub.shared.current_app.store(0, Relaxed);
        self.current = None;
    }
}
