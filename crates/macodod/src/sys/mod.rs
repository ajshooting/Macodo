//! macOS の低レベル API への薄いラッパー。`unsafe` はできるだけこの下に閉じ込める。
//!
//! 非公開 API（IOReport, AppleSMC 等）を足すときも、ここにモジュールを作って
//! 呼び出し側（collectors）には安全な関数だけを見せること。

pub mod cf;
pub mod cg;
pub mod cgevent;
pub mod cmio;
pub mod coreaudio;
pub mod clock;
pub mod iokit;
pub mod lidangle;
pub mod lock;
pub mod ioreport;
pub mod notify;
pub mod nvme;
pub mod objc;
pub mod runloop;
pub mod signals;
pub mod smc;
pub mod sysctl;
pub mod wifi;

use macodo_core::store::{BootInfo, DeviceInfo};

/// このマシンの識別子（ハードウェア UUID）と機種名。
pub fn device_info() -> DeviceInfo {
    let hw_uuid = iokit::IoObject::matching("IOPlatformExpertDevice")
        .and_then(|o| o.property("IOPlatformUUID"))
        .and_then(|v| cf::as_string(&v))
        .unwrap_or_else(|| "unknown".to_string());
    let model = sysctl::string("hw.model").unwrap_or_else(|| "unknown".to_string());
    DeviceInfo { hw_uuid, model }
}

/// 現在の起動セッション。
pub fn boot_info() -> BootInfo {
    let uuid = sysctl::string("kern.bootsessionuuid").unwrap_or_else(|| "unknown".to_string());
    let boot_ts = sysctl::timeval("kern.boottime").map(|t| t as i64).unwrap_or(0);
    BootInfo { uuid, boot_ts }
}

/// IOPMrootDomain の文字列プロパティ（"Last Sleep Reason", "Wake Reason" など）。
pub fn pm_root_string(key: &str) -> Option<String> {
    iokit::IoObject::matching("IOPMrootDomain")
        .and_then(|o| o.property(key))
        .and_then(|v| cf::as_string(&v))
}
