//! ネットワーク（sysctl NET_RT_IFLIST2 の 64bit カウンタ）。
//!
//! - 32bit で一周する `getifaddrs` の if_data は使わない。
//! - 合計（net.*）は物理インターフェース（en*）だけ。lo0 は除外。VPN（utun*）やブリッジは
//!   物理側と二重計上になるので合計には入れず、インターフェース別（net.if.*）にだけ残す。

use macodo_core::record::Recorder;
use std::ffi::{CStr, c_char};

use super::{CResult, CollectError, Collector, MinuteCtx};
use crate::sys::sysctl;

pub struct Network;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfStats {
    pub name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
    pub rx_errors: u64,
    pub tx_errors: u64,
}

pub fn read_interfaces() -> std::io::Result<Vec<IfStats>> {
    let mut mib = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
    let buf = sysctl::raw_by_mib(&mut mib)?;
    let mut out = Vec::new();
    let mut off = 0usize;
    let hdr_len = std::mem::size_of::<libc::if_msghdr2>();
    while off + 4 <= buf.len() {
        let msglen = u16::from_ne_bytes([buf[off], buf[off + 1]]) as usize;
        let msgtype = buf[off + 3] as i32;
        if msglen == 0 {
            break;
        }
        if msgtype == libc::RTM_IFINFO2 && off + hdr_len <= buf.len() {
            let m: libc::if_msghdr2 = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const _) };
            let flags = m.ifm_flags;
            let index = m.ifm_index;
            let d = m.ifm_data;
            if flags & libc::IFF_LOOPBACK == 0 {
                let mut name_buf = [0 as c_char; libc::IF_NAMESIZE];
                let p = unsafe { libc::if_indextoname(index as u32, name_buf.as_mut_ptr()) };
                if !p.is_null() {
                    let name = unsafe { CStr::from_ptr(name_buf.as_ptr()) }.to_string_lossy().into_owned();
                    out.push(IfStats {
                        name,
                        rx_bytes: d.ifi_ibytes,
                        tx_bytes: d.ifi_obytes,
                        rx_packets: d.ifi_ipackets,
                        tx_packets: d.ifi_opackets,
                        rx_errors: d.ifi_ierrors,
                        tx_errors: d.ifi_oerrors,
                    });
                }
            }
        }
        off += msglen;
    }
    Ok(out)
}

/// 合計に入れる物理インターフェースか。
pub fn is_physical(name: &str) -> bool {
    name.starts_with("en")
}

impl Collector for Network {
    fn id(&self) -> &'static str {
        "network"
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let ifs = read_interfaces().map_err(|e| CollectError::Failed(format!("NET_RT_IFLIST2: {e}")))?;
        let now = ctx.now_i64();
        let mut totals = [0u64; 6];
        for i in &ifs {
            let fields = [
                ("rxb", i.rx_bytes),
                ("txb", i.tx_bytes),
                ("rxp", i.rx_packets),
                ("txp", i.tx_packets),
                ("rxe", i.rx_errors),
                ("txe", i.tx_errors),
            ];
            let mut deltas = [0u64; 6];
            for (n, (f, raw)) in fields.iter().enumerate() {
                if let Some(d) = ctx.counters.delta(&format!("network:{}:{f}", i.name), *raw, now) {
                    deltas[n] = d;
                }
            }
            rec.dim("net.if.rx_bytes", &i.name, deltas[0] as f64);
            rec.dim("net.if.tx_bytes", &i.name, deltas[1] as f64);
            if is_physical(&i.name) {
                for n in 0..6 {
                    totals[n] += deltas[n];
                }
            }
        }
        for (n, key) in
            ["net.rx_bytes", "net.tx_bytes", "net.rx_packets", "net.tx_packets", "net.rx_errors", "net.tx_errors"]
                .iter()
                .enumerate()
        {
            rec.add(key, totals[n] as f64);
        }
        Ok(())
    }
}
