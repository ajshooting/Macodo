//! フタの角度センサー（HID: Usage Page 0x20 Sensor / Usage 0x8A、Product "las"）。**非公開**。
//!
//! M シリーズの MacBook のヒンジに付いているセンサー。Feature Report 1 に角度（度）が入っている。
//! 読み方は公開されていないので、実機で確かめた形式だけを受け付け、外れたら None を返す。

use std::ffi::c_void;

use super::cf;
use super::iokit::IoObject;

type IOHIDDeviceRef = *mut c_void;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDDeviceCreate(allocator: *const c_void, service: u32) -> IOHIDDeviceRef;
    fn IOHIDDeviceOpen(device: IOHIDDeviceRef, options: u32) -> i32;
    fn IOHIDDeviceClose(device: IOHIDDeviceRef, options: u32) -> i32;
    fn IOHIDDeviceGetReport(
        device: IOHIDDeviceRef,
        report_type: u32,
        report_id: isize,
        report: *mut u8,
        report_length: *mut isize,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

const USAGE_PAGE_SENSOR: i64 = 0x20;
const USAGE_LID_ANGLE: i64 = 0x8A;
const REPORT_TYPE_FEATURE: u32 = 2;

pub struct LidAngleSensor {
    device: IOHIDDeviceRef,
}

impl LidAngleSensor {
    pub fn open() -> Result<LidAngleSensor, String> {
        let svc = IoObject::all_matching("IOHIDDevice")
            .into_iter()
            .find(|d| {
                let get = |k: &str| d.property(k).and_then(|v| cf::as_i64(&v));
                get("PrimaryUsagePage") == Some(USAGE_PAGE_SENSOR) && get("PrimaryUsage") == Some(USAGE_LID_ANGLE)
            })
            .ok_or("フタの角度センサーがありません")?;
        let device = unsafe { IOHIDDeviceCreate(std::ptr::null(), svc.raw()) };
        if device.is_null() {
            return Err("IOHIDDeviceCreate failed".into());
        }
        let r = unsafe { IOHIDDeviceOpen(device, 0) };
        if r != 0 {
            unsafe { CFRelease(device) };
            return Err(format!("IOHIDDeviceOpen failed: 0x{:x}", r as u32));
        }
        Ok(LidAngleSensor { device })
    }

    /// 生の Feature Report 1。
    pub fn raw(&self) -> Option<Vec<u8>> {
        let mut buf = [0u8; 16];
        let mut len: isize = buf.len() as isize;
        let r = unsafe { IOHIDDeviceGetReport(self.device, REPORT_TYPE_FEATURE, 1, buf.as_mut_ptr(), &mut len) };
        if r != 0 || len <= 0 {
            return None;
        }
        Some(buf[..len as usize].to_vec())
    }

    /// 角度（度）。0〜360 の範囲外なら None。
    pub fn angle(&self) -> Option<f64> {
        decode(&self.raw()?)
    }
}

/// [report id, 角度 下位, 角度 上位, ...]
pub fn decode(b: &[u8]) -> Option<f64> {
    if b.len() < 3 || b[0] != 1 {
        return None;
    }
    let v = u16::from_le_bytes([b[1], b[2]]) as f64;
    if (0.0..=360.0).contains(&v) { Some(v) } else { None }
}

impl Drop for LidAngleSensor {
    fn drop(&mut self) {
        unsafe {
            IOHIDDeviceClose(self.device, 0);
            CFRelease(self.device);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_report() {
        assert_eq!(decode(&[1, 120, 0, 0]), Some(120.0));
        assert_eq!(decode(&[1, 0x2c, 0x01]), Some(300.0));
        assert_eq!(decode(&[2, 120, 0]), None);
        assert_eq!(decode(&[1, 0xff, 0xff]), None);
    }
}
