//! NVMe SMART（**非公開 API**: NVMeSMARTLib.plugin の CFPlugIn インターフェース）。
//!
//! smartmontools の macOS 版と同じ手順:
//! `IOCreatePlugInInterfaceForService(dev, kIONVMeSMARTUserClientTypeID, kIOCFPlugInInterfaceID)`
//! → `QueryInterface(kIONVMeSMARTInterfaceID)` → `SMARTReadData()` で SMART ログ（512 バイト）を読む。
//! macOS 27.2 / M3 では `IOEmbeddedNVMeBlockDevice` がこのプラグインを持つ。

use core_foundation_sys::uuid::{CFUUIDBytes, CFUUIDGetUUIDBytes, CFUUIDRef};
use std::ffi::c_void;

use super::cf;
use super::iokit::IoObject;

type HResult = i32;

#[repr(C)]
struct PlugInVTbl {
    _reserved: *mut c_void,
    query_interface: extern "C" fn(this: *mut c_void, iid: CFUUIDBytes, ppv: *mut *mut c_void) -> HResult,
    _add_ref: extern "C" fn(this: *mut c_void) -> u32,
    _release: extern "C" fn(this: *mut c_void) -> u32,
}

#[repr(C)]
struct SmartVTbl {
    _reserved: *mut c_void,
    _query_interface: extern "C" fn(this: *mut c_void, iid: CFUUIDBytes, ppv: *mut *mut c_void) -> HResult,
    _add_ref: extern "C" fn(this: *mut c_void) -> u32,
    release: extern "C" fn(this: *mut c_void) -> u32,
    _version: u16,
    _revision: u16,
    smart_read_data: extern "C" fn(this: *mut c_void, data: *mut u8) -> i32,
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOCreatePlugInInterfaceForService(
        service: u32,
        plugin_type: CFUUIDRef,
        interface_type: CFUUIDRef,
        the_interface: *mut *mut *mut PlugInVTbl,
        the_score: *mut i32,
    ) -> i32;
    fn IODestroyPlugInInterface(interface: *mut *mut PlugInVTbl) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn CFUUIDGetConstantUUIDWithBytes(
        alloc: *const c_void,
        b0: u8,
        b1: u8,
        b2: u8,
        b3: u8,
        b4: u8,
        b5: u8,
        b6: u8,
        b7: u8,
        b8: u8,
        b9: u8,
        b10: u8,
        b11: u8,
        b12: u8,
        b13: u8,
        b14: u8,
        b15: u8,
    ) -> CFUUIDRef;
}

fn uuid(b: [u8; 16]) -> CFUUIDRef {
    unsafe {
        CFUUIDGetConstantUUIDWithBytes(
            std::ptr::null(),
            b[0],
            b[1],
            b[2],
            b[3],
            b[4],
            b[5],
            b[6],
            b[7],
            b[8],
            b[9],
            b[10],
            b[11],
            b[12],
            b[13],
            b[14],
            b[15],
        )
    }
}

/// AA0FA6F9-C2D6-457F-B10B-59A13253292F
const SMART_USER_CLIENT_TYPE: [u8; 16] =
    [0xAA, 0x0F, 0xA6, 0xF9, 0xC2, 0xD6, 0x45, 0x7F, 0xB1, 0x0B, 0x59, 0xA1, 0x32, 0x53, 0x29, 0x2F];
/// CCD1DB19-FD9A-4DAF-BF95-12454B230AB6
const SMART_INTERFACE: [u8; 16] =
    [0xCC, 0xD1, 0xDB, 0x19, 0xFD, 0x9A, 0x4D, 0xAF, 0xBF, 0x95, 0x12, 0x45, 0x4B, 0x23, 0x0A, 0xB6];
/// kIOCFPlugInInterfaceID = C244E858-109C-11D4-91D4-0050E4C6426F
const CF_PLUGIN_INTERFACE: [u8; 16] =
    [0xC2, 0x44, 0xE8, 0x58, 0x10, 0x9C, 0x11, 0xD4, 0x91, 0xD4, 0x00, 0x50, 0xE4, 0xC6, 0x42, 0x6F];

/// NVMe の SMART / Health ログ（NVMe 仕様の Log Page 02h）から必要なものだけ。
#[derive(Debug, Clone, PartialEq)]
pub struct SmartLog {
    pub critical_warning: u8,
    pub temperature_c: f64,
    pub available_spare_pct: u8,
    pub percentage_used: u8,
    /// 1 単位 = 512,000 バイト
    pub data_units_read: u128,
    pub data_units_written: u128,
    pub power_cycles: u128,
    pub power_on_hours: u128,
    pub unsafe_shutdowns: u128,
    pub media_errors: u128,
}

impl SmartLog {
    pub const UNIT_BYTES: f64 = 512_000.0;

    pub fn parse(b: &[u8; 512]) -> SmartLog {
        let u128_at = |off: usize| u128::from_le_bytes(b[off..off + 16].try_into().expect("16 bytes"));
        let kelvin = u16::from_le_bytes([b[1], b[2]]) as f64;
        SmartLog {
            critical_warning: b[0],
            temperature_c: if kelvin > 0.0 { kelvin - 273.15 } else { f64::NAN },
            available_spare_pct: b[3],
            percentage_used: b[5],
            data_units_read: u128_at(32),
            data_units_written: u128_at(48),
            power_cycles: u128_at(112),
            power_on_hours: u128_at(128),
            unsafe_shutdowns: u128_at(144),
            media_errors: u128_at(160),
        }
    }
}

/// SMART に対応した内蔵 NVMe デバイス（最初の 1 台）と、その製品名。
pub fn find_device() -> Option<(IoObject, String)> {
    for class in ["IOEmbeddedNVMeBlockDevice", "IONVMeBlockStorageDevice"] {
        for dev in IoObject::all_matching(class) {
            let capable = dev.property("NVMe SMART Capable").and_then(|v| cf::as_bool(&v)).unwrap_or(false);
            if !capable {
                continue;
            }
            let name = dev
                .property("Device Characteristics")
                .and_then(|d| cf::dict_get(&d, "Product Name"))
                .and_then(|v| cf::as_string(&v))
                .unwrap_or_default();
            return Some((dev, name));
        }
    }
    None
}

/// SMART ログを読む。プラグインは読むたびに作って捨てる（1 時間に 1 回しか呼ばないので）。
pub fn read_smart(dev: &IoObject) -> Result<SmartLog, String> {
    unsafe {
        let mut plugin: *mut *mut PlugInVTbl = std::ptr::null_mut();
        let mut score = 0i32;
        let kr = IOCreatePlugInInterfaceForService(
            dev.raw(),
            uuid(SMART_USER_CLIENT_TYPE),
            uuid(CF_PLUGIN_INTERFACE),
            &mut plugin,
            &mut score,
        );
        if kr != 0 || plugin.is_null() {
            return Err(format!("IOCreatePlugInInterfaceForService failed: 0x{kr:x}"));
        }
        let mut smart: *mut c_void = std::ptr::null_mut();
        let iid = CFUUIDGetUUIDBytes(uuid(SMART_INTERFACE));
        let hr = ((**plugin).query_interface)(plugin as *mut c_void, iid, &mut smart);
        if hr != 0 || smart.is_null() {
            IODestroyPlugInInterface(plugin);
            return Err(format!("QueryInterface(SMART) failed: 0x{hr:x}"));
        }
        let vt = *(smart as *mut *mut SmartVTbl);
        let mut buf = [0u8; 512];
        let r = ((*vt).smart_read_data)(smart, buf.as_mut_ptr());
        ((*vt).release)(smart);
        // plugin 本体の解放は IODestroyPlugInInterface が行う（Release を重ねて呼ばない）
        IODestroyPlugInInterface(plugin);
        if r != 0 {
            return Err(format!("SMARTReadData failed: 0x{r:x}"));
        }
        Ok(SmartLog::parse(&buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_smart_log() {
        let mut b = [0u8; 512];
        b[1..3].copy_from_slice(&(273u16 + 40).to_le_bytes());
        b[3] = 100;
        b[5] = 2;
        b[48..64].copy_from_slice(&123_456u128.to_le_bytes());
        b[128..144].copy_from_slice(&9_000u128.to_le_bytes());
        let s = SmartLog::parse(&b);
        assert_eq!(s.percentage_used, 2);
        assert_eq!(s.available_spare_pct, 100);
        assert_eq!(s.data_units_written, 123_456);
        assert_eq!(s.power_on_hours, 9_000);
        assert!((s.temperature_c - 39.85).abs() < 1e-9);
    }
}
