//! CoreGraphics のセッション情報（画面ロック状態）。

use core_foundation::base::{CFType, TCFType};
use core_foundation_sys::dictionary::CFDictionaryRef;

use super::cf;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
}

/// 画面がロックされているか。GUI セッションに属していない（ログイン前・SSH 等）なら None。
pub fn screen_locked() -> Option<bool> {
    let d = unsafe { CGSessionCopyCurrentDictionary() };
    if d.is_null() {
        return None;
    }
    let dict = unsafe { CFType::wrap_under_create_rule(d as _) };
    // ロック中だけキーが現れる
    Some(cf::dict_get(&dict, "CGSSessionScreenIsLocked").and_then(|v| cf::as_bool(&v)).unwrap_or(false))
}
