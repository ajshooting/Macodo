//! Darwin notify(3)。状態値をポーリング無しの共有メモリ参照で読める。

use std::ffi::{CStr, c_char, c_int};

unsafe extern "C" {
    fn notify_register_check(name: *const c_char, out_token: *mut c_int) -> u32;
    fn notify_get_state(token: c_int, state64: *mut u64) -> u32;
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
}

impl Drop for NotifyToken {
    fn drop(&mut self) {
        unsafe {
            notify_cancel(self.0);
        }
    }
}

/// `kOSThermalNotificationPressureLevelName`（"com.apple.system.thermalpressurelevel"）。
pub fn thermal_pressure_name() -> &'static CStr {
    unsafe { CStr::from_ptr(kOSThermalNotificationPressureLevelName) }
}
