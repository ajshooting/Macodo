//! SSD の読み書き（IOBlockStorageDriver の Statistics）。
//!
//! 注意: 統計キーは "Bytes (Write)"（"Bytes (Written)" ではない。macOS 27.2 で確認）。
//! これは論理 I/O で、NAND への実書き込み（書き込み増幅込み）ではない。SSD 寿命は
//! NVMe SMART（Phase 2）で別に取る。

use macodo_core::record::Recorder;

use super::{CResult, Collector, MinuteCtx};
use crate::sys::{cf, iokit::IoObject};

pub struct Disk;

#[derive(Debug)]
pub struct DriveStats {
    pub bsd: String,
    pub internal: bool,
    pub model: Option<String>,
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub read_ops: u64,
    pub write_ops: u64,
}

pub fn read_drives() -> Vec<DriveStats> {
    let mut out = Vec::new();
    for drv in IoObject::all_matching("IOBlockStorageDriver") {
        let Some(stats) = drv.property("Statistics") else { continue };
        let get = |k: &str| cf::dict_get(&stats, k).and_then(|v| cf::as_i64(&v)).unwrap_or(0).max(0) as u64;
        let Some(bsd) = drv.search("BSD Name", false).and_then(|v| cf::as_string(&v)) else { continue };
        let internal = drv
            .search("Protocol Characteristics", true)
            .and_then(|pc| cf::dict_get(&pc, "Physical Interconnect Location"))
            .and_then(|v| cf::as_string(&v))
            .is_some_and(|s| s == "Internal");
        let model = drv
            .search("Device Characteristics", true)
            .and_then(|dc| cf::dict_get(&dc, "Product Name"))
            .and_then(|v| cf::as_string(&v))
            .map(|s| s.trim().to_string());
        out.push(DriveStats {
            bsd,
            internal,
            model,
            read_bytes: get("Bytes (Read)"),
            write_bytes: get("Bytes (Write)"),
            read_ops: get("Operations (Read)"),
            write_ops: get("Operations (Write)"),
        });
    }
    out
}

impl Collector for Disk {
    fn id(&self) -> &'static str {
        "disk"
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let now = ctx.now_i64();
        for d in read_drives() {
            let mut delta = |f: &str, raw: u64| ctx.counters.delta(&format!("disk:{}:{f}", d.bsd), raw, now).unwrap_or(0);
            let rb = delta("rb", d.read_bytes);
            let wb = delta("wb", d.write_bytes);
            let ro = delta("ro", d.read_ops);
            let wo = delta("wo", d.write_ops);
            rec.dim("disk.dev.read_bytes", &d.bsd, rb as f64);
            rec.dim("disk.dev.write_bytes", &d.bsd, wb as f64);
            if let Some(m) = &d.model {
                rec.dim_label("disk", &d.bsd, m);
            }
            if d.internal {
                rec.add("disk.read_bytes", rb as f64);
                rec.add("disk.write_bytes", wb as f64);
                rec.add("disk.read_ops", ro as f64);
                rec.add("disk.write_ops", wo as f64);
            }
        }
        Ok(())
    }
}
