//! Wi-Fi の接続先（CoreWLAN）。
//!
//! - macOS 14 以降、SSID / BSSID は位置情報として扱われる。位置情報サービスで許可されていないプロセスには
//!   `-[CWInterface ssid]` が nil を返す（RSSI などは許可なしで読める）。docs/PLATFORM-NOTES.md
//! - 許可されているかは、「つながっている（RSSI が 0 でない）のに SSID が読めない」ことで判断する。
//! - 位置そのもの（CoreLocation の座標）は読まない。

use std::ffi::c_void;

use super::objc::{Id, Pool, class, nsstring, send0, send0_isize};

#[link(name = "CoreWLAN", kind = "framework")]
unsafe extern "C" {
    static CWErrorDomain: Id;
}

/// CoreWLAN が読み込まれているか（リンクを残すために定数にも触れる）。
fn available() -> bool {
    let _ = unsafe { std::ptr::read_volatile(&raw const CWErrorDomain) };
    !class("CWWiFiClient").is_null()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// つながっていない（Wi-Fi オフ・未接続）
    Disconnected,
    /// つながっていて、SSID が読めた
    Connected(String),
    /// つながっているが SSID が読めない（位置情報サービスの許可が無い）
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiState {
    /// BSD のインターフェース名（例: en0）
    pub interface: String,
    pub link: Link,
}

/// 既定の Wi-Fi インターフェースの状態。Wi-Fi が無い機種・CoreWLAN が使えないときは None。
pub fn current() -> Option<WifiState> {
    if !available() {
        return None;
    }
    let _pool = Pool::new();
    unsafe {
        let client = send0(class("CWWiFiClient"), "sharedWiFiClient");
        let iface = send0(client, "interface");
        if iface.is_null() {
            return None;
        }
        let interface = nsstring(send0(iface, "interfaceName"))?;
        let ssid = nsstring(send0(iface, "ssid")).filter(|s| !s.is_empty()).or_else(|| ssid_hex(send0(iface, "ssidData")));
        let rssi = send0_isize(iface, "rssiValue");
        let link = match ssid {
            Some(s) => Link::Connected(s),
            None if rssi != 0 => Link::Hidden,
            None => Link::Disconnected,
        };
        Some(WifiState { interface, link })
    }
}

/// UTF-8 にならない SSID（NSString にならない）は 16 進で表す。
unsafe fn ssid_hex(data: Id) -> Option<String> {
    if data.is_null() {
        return None;
    }
    let len = unsafe { send0_isize(data, "length") };
    let ptr = unsafe { send0(data, "bytes") } as *const c_void as *const u8;
    if len <= 0 || ptr.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    Some(format!("0x{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}
