//! メモリ・スワップ（host_statistics64 / vm.swapusage）。
//!
//! スワップの「発生量」は vm.swapusage（現在の使用量）ではなく swapouts の累積から求める。

use macodo_core::record::Recorder;
use std::sync::OnceLock;

use super::{CResult, CollectError, Collector, MinuteCtx};
use crate::sys::sysctl;

#[derive(Default)]
pub struct Memory;

fn host_port() -> libc::mach_port_t {
    // mach_host_self() は呼ぶたびに send right を増やすので 1 回だけ取る
    static PORT: OnceLock<libc::mach_port_t> = OnceLock::new();
    *PORT.get_or_init(|| unsafe {
        #[allow(deprecated)]
        libc::mach_host_self()
    })
}

pub fn vm_stats() -> Option<libc::vm_statistics64> {
    let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let kr = unsafe {
        libc::host_statistics64(
            host_port(),
            libc::HOST_VM_INFO64,
            &mut vm as *mut libc::vm_statistics64 as libc::host_info64_t,
            &mut count,
        )
    };
    if kr == 0 { Some(vm) } else { None }
}

pub fn page_size() -> u64 {
    let p = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if p > 0 { p as u64 } else { 16384 }
}

impl Collector for Memory {
    fn id(&self) -> &'static str {
        "memory"
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let vm = vm_stats().ok_or_else(|| CollectError::Failed("host_statistics64 failed".into()))?;
        let page = page_size() as f64;
        let now = ctx.now_i64();
        let pageins = vm.pageins;
        let pageouts = vm.pageouts;
        let swapins = vm.swapins;
        let swapouts = vm.swapouts;
        let compressions = vm.compressions;
        let decompressions = vm.decompressions;
        let compressor_pages = vm.compressor_page_count;
        let bytes = [
            ("memory:pageins", pageins, "mem.pagein_bytes"),
            ("memory:pageouts", pageouts, "mem.pageout_bytes"),
            ("memory:swapins", swapins, "mem.swapin_bytes"),
            ("memory:swapouts", swapouts, "mem.swapout_bytes"),
        ];
        for (k, raw, metric) in bytes {
            if let Some(d) = ctx.counters.delta(k, raw, now) {
                rec.add(metric, d as f64 * page);
            }
        }
        for (k, raw, metric) in
            [("memory:compressions", compressions, "mem.compressions"), ("memory:decompressions", decompressions, "mem.decompressions")]
        {
            if let Some(d) = ctx.counters.delta(k, raw, now) {
                rec.add(metric, d as f64);
            }
        }
        rec.gauge("mem.compressor_bytes", compressor_pages as f64 * page, 60.0);
        if let Some(sw) = sysctl::read::<libc::xsw_usage>("vm.swapusage") {
            rec.gauge("mem.swap_used_bytes", sw.xsu_used as f64, 60.0);
        }
        Ok(())
    }
}
