//! CoreFoundation の値の取り出し。

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_foundation_sys::dictionary::{CFDictionaryGetTypeID, CFDictionaryGetValue, CFDictionaryRef};
use std::ffi::c_void;

pub fn as_i64(v: &CFType) -> Option<i64> {
    let n = v.downcast::<CFNumber>()?;
    n.to_i64().or_else(|| n.to_f64().map(|f| f as i64))
}

pub fn as_f64(v: &CFType) -> Option<f64> {
    v.downcast::<CFNumber>()?.to_f64()
}

pub fn as_bool(v: &CFType) -> Option<bool> {
    if let Some(b) = v.downcast::<CFBoolean>() {
        return Some(b.into());
    }
    as_i64(v).map(|x| x != 0)
}

pub fn as_string(v: &CFType) -> Option<String> {
    v.downcast::<CFString>().map(|s| s.to_string())
}

/// CFDictionary から値を取り出す（`dict` が辞書でなければ None）。
pub fn dict_get(dict: &CFType, key: &str) -> Option<CFType> {
    if dict.type_of() != unsafe { CFDictionaryGetTypeID() } {
        return None;
    }
    let k = CFString::new(key);
    let v = unsafe {
        CFDictionaryGetValue(dict.as_CFTypeRef() as CFDictionaryRef, k.as_concrete_TypeRef() as *const c_void)
    };
    if v.is_null() { None } else { Some(unsafe { CFType::wrap_under_get_rule(v) }) }
}
