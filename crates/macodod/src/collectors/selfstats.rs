//! Macodo 自身の負荷（オブザーバー効果の監視）。オフにはできない。
//!
//! - CPU 時間: getrusage
//! - ウェイクアップ回数・物理フットプリント・ディスク書き込み: proc_pid_rusage(RUSAGE_INFO_V2)
//! - DB サイズ: ファイルサイズ（本体 + WAL + SHM）

use macodo_core::paths::Paths;
use macodo_core::record::Recorder;

use super::{CResult, Collector, MinuteCtx};

pub struct SelfStats {
    paths: Paths,
    prev: Option<Sample>,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub cpu_us: u64,
    pub wakeups: u64,
    pub disk_written: u64,
    pub footprint: u64,
}

impl SelfStats {
    pub fn new(paths: Paths) -> Self {
        SelfStats { paths, prev: None }
    }
}

pub fn sample() -> Sample {
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe {
        libc::getrusage(libc::RUSAGE_SELF, &mut ru);
    }
    let tv_us = |tv: libc::timeval| tv.tv_sec as u64 * 1_000_000 + tv.tv_usec as u64;
    let cpu_us = tv_us(ru.ru_utime) + tv_us(ru.ru_stime);

    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    let r = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V2,
            &mut info as *mut libc::rusage_info_v2 as *mut libc::rusage_info_t,
        )
    };
    let (wakeups, disk_written, footprint) = if r == 0 {
        (info.ri_interrupt_wkups + info.ri_pkg_idle_wkups, info.ri_diskio_byteswritten, info.ri_phys_footprint)
    } else {
        (0, 0, 0)
    };
    Sample { cpu_us, wakeups, disk_written, footprint }
}

impl Collector for SelfStats {
    fn id(&self) -> &'static str {
        "daemon"
    }

    fn minute(&mut self, _ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let s = sample();
        if let Some(p) = self.prev {
            rec.add("macodo.cpu_us", s.cpu_us.saturating_sub(p.cpu_us) as f64);
            rec.add("macodo.wakeups", s.wakeups.saturating_sub(p.wakeups) as f64);
            rec.add("macodo.disk_write_bytes", s.disk_written.saturating_sub(p.disk_written) as f64);
        }
        self.prev = Some(s);
        rec.gauge("macodo.footprint_bytes", s.footprint as f64, 60.0);
        rec.gauge("macodo.db_bytes", self.paths.db_total_bytes() as f64, 60.0);
        Ok(())
    }

    fn stop(&mut self) {
        self.prev = None;
    }
}
