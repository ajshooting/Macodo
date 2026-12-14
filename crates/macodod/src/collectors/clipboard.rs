//! クリップボードの更新回数（NSPasteboard.changeCount の増分）。**中身は読まない。**
//!
//! アプリによる書き込み、スクリーンショットのコピー、ユニバーサルクリップボードも含む。
//! 人がコピーした回数（Cmd+C / X）は shortcuts 側で数える。権限は要らない。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, MinuteCtx};
use crate::sys::objc;

pub struct Clipboard;

impl Collector for Clipboard {
    fn id(&self) -> &'static str {
        "clipboard"
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let n = objc::pasteboard_change_count()
            .ok_or_else(|| CollectError::Failed("NSPasteboard を読めません".into()))?;
        let now = ctx.now_i64();
        if let Some(d) = ctx.counters.delta("clipboard:changeCount", n.max(0) as u64, now) {
            rec.add("clipboard.changes", d as f64);
        }
        Ok(())
    }
}
