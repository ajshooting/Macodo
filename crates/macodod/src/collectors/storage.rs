//! ストレージ空き容量（statfs "/"。APFS コンテナの空きを共有している）。

use macodo_core::record::Recorder;
use std::ffi::CString;

use super::{CResult, CollectError, Collector, MinuteCtx};

pub struct Storage;

pub fn root_usage() -> Option<(u64, u64)> {
    let path = CString::new("/").ok()?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let bs = st.f_bsize as u64;
    Some((st.f_blocks * bs, st.f_bavail * bs))
}

impl Collector for Storage {
    fn id(&self) -> &'static str {
        "storage"
    }

    fn minute(&mut self, _ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let (total, free) = root_usage().ok_or_else(|| CollectError::Failed("statfs / failed".into()))?;
        rec.gauge("storage.total_bytes", total as f64, 60.0);
        rec.gauge("storage.free_bytes", free as f64, 60.0);
        Ok(())
    }
}
