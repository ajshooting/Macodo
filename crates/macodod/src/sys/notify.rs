//! Darwin notify(3)。状態値をポーリング無しの共有メモリ参照で読める。

use std::ffi::{CStr, c_char, c_int};

unsafe extern "C" {
    fn notify_register_check(name: *const c_char, out_token: *mut c_int) -> u32;
    fn notify_get_state(token: c_int, state64: *mut u64) -> u32;
    fn notify_check(token: c_int, check: *mut c_int) -> u32;
    fn notify_cancel(token: c_int) -> u32;
    static kOSThermalNotificationPressureLevelName: *const c_char;
}

#[derive(Debug)]
pub struct NotifyToken(c_int);

impl NotifyToken {
    pub fn register(name: &CStr) -> Option<NotifyToken> {
        let mut token: c_int = 0;
        let status = unsafe { notify_register_check(name.as_ptr(), &mut token) };
        if status == 0 { Some(NotifyToken(token)) } else { None }
    }

    pub fn state(&self) -> Option<u64> {
        let mut v: u64 = 0;
        let status = unsafe { notify_get_state(self.0, &mut v) };
        if status == 0 { Some(v) } else { None }
    }

    /// 前回の呼び出しから通知が来たか（初回は true）。共有メモリを見るだけで、IPC はしない。
    /// 読めなかったときも true を返す（呼び出し側で読み直させるため）。
    pub fn check(&self) -> bool {
        let mut changed: c_int = 0;
        let status = unsafe { notify_check(self.0, &mut changed) };
        status != 0 || changed != 0
    }
}

impl Drop for NotifyToken {
    fn drop(&mut self) {
        unsafe {
            notify_cancel(self.0);
        }
    }
}

/// `kNotifySCNetworkChange`（notify_keys.h）。configd がネットワーク構成の変化（接続先の切り替えなど）で送る。
pub const NETWORK_CHANGE: &CStr = c"com.apple.system.config.network_change";

/// `kOSThermalNotificationPressureLevelName`（"com.apple.system.thermalpressurelevel"）。
pub fn thermal_pressure_name() -> &'static CStr {
    unsafe { CStr::from_ptr(kOSThermalNotificationPressureLevelName) }
}
