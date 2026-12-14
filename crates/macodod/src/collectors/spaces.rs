//! デスクトップ（Spaces）を切り替えた回数（NSWorkspaceActiveSpaceDidChangeNotification）。

use std::sync::atomic::Ordering;

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, MinuteCtx};
use crate::sys::objc;

pub struct Spaces;

impl Collector for Spaces {
    fn id(&self) -> &'static str {
        "spaces"
    }

    fn start(&mut self) -> CResult {
        objc::SPACE_CHANGES.store(0, Ordering::Relaxed);
        if objc::observe_spaces(true) { Ok(()) } else { Err(CollectError::Unavailable("NSWorkspace の通知を購読できません".into())) }
    }

    fn minute(&mut self, _ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        rec.add("spaces.switches", objc::SPACE_CHANGES.swap(0, Ordering::Relaxed) as f64);
        Ok(())
    }

    fn stop(&mut self) {
        objc::observe_spaces(false);
    }
}
