//! IOKit（IORegistry の読み取りのみ）。必要な関数だけを自前で宣言する。

use core_foundation::base::{CFType, TCFType};
use core_foundation::string::CFString;
use core_foundation_sys::base::{CFAllocatorRef, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::{CFDictionaryRef, CFMutableDictionaryRef};
use core_foundation_sys::string::CFStringRef;
use std::ffi::{CString, c_char};

type KernReturn = i32;
type MachPort = u32;
type RawObject = MachPort;

/// kIOMainPortDefault (= MACH_PORT_NULL)
const MAIN_PORT_DEFAULT: MachPort = 0;
const ITERATE_RECURSIVELY: u32 = 1;
const ITERATE_PARENTS: u32 = 2;
const PLANE_SERVICE: &[u8] = b"IOService\0";

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
    fn IOServiceGetMatchingService(main: MachPort, matching: CFDictionaryRef) -> RawObject;
    fn IOServiceGetMatchingServices(main: MachPort, matching: CFDictionaryRef, existing: *mut RawObject)
    -> KernReturn;
    fn IOIteratorNext(iterator: RawObject) -> RawObject;
    fn IOObjectRelease(object: RawObject) -> KernReturn;
    fn IORegistryEntryCreateCFProperty(
        entry: RawObject,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;
    fn IORegistryEntryGetName(entry: RawObject, name: *mut c_char) -> KernReturn;
    fn IORegistryEntrySearchCFProperty(
        entry: RawObject,
        plane: *const c_char,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;
}

/// 所有権付きの io_object_t。Drop で解放する。
#[derive(Debug)]
pub struct IoObject(RawObject);

impl Drop for IoObject {
    fn drop(&mut self) {
        unsafe {
            IOObjectRelease(self.0);
        }
    }
}

fn matching_dict(class: &str) -> Option<CFMutableDictionaryRef> {
    let name = CString::new(class).ok()?;
    let dict = unsafe { IOServiceMatching(name.as_ptr()) };
    if dict.is_null() { None } else { Some(dict) }
}

impl IoObject {
    /// クラス名で最初の 1 件を探す。
    pub fn matching(class: &str) -> Option<IoObject> {
        let dict = matching_dict(class)?;
        // IOServiceGetMatchingService は matching の参照を消費する
        let obj = unsafe { IOServiceGetMatchingService(MAIN_PORT_DEFAULT, dict as CFDictionaryRef) };
        if obj == 0 { None } else { Some(IoObject(obj)) }
    }

    /// クラス名で全件を探す。
    pub fn all_matching(class: &str) -> Vec<IoObject> {
        let mut out = Vec::new();
        let Some(dict) = matching_dict(class) else { return out };
        let mut iter: RawObject = 0;
        let kr = unsafe { IOServiceGetMatchingServices(MAIN_PORT_DEFAULT, dict as CFDictionaryRef, &mut iter) };
        if kr != 0 || iter == 0 {
            return out;
        }
        let iter = IoObject(iter);
        loop {
            let o = unsafe { IOIteratorNext(iter.0) };
            if o == 0 {
                break;
            }
            out.push(IoObject(o));
        }
        out
    }

    pub fn raw(&self) -> RawObject {
        self.0
    }

    /// IORegistry 上の名前（例: "AppleSMCKeysEndpoint"）。
    pub fn name(&self) -> Option<String> {
        let mut buf = [0 as c_char; 128];
        let kr = unsafe { IORegistryEntryGetName(self.0, buf.as_mut_ptr()) };
        if kr != 0 {
            return None;
        }
        Some(unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned())
    }

    /// このエントリ自身のプロパティ。
    pub fn property(&self, key: &str) -> Option<CFType> {
        let k = CFString::new(key);
        let v = unsafe { IORegistryEntryCreateCFProperty(self.0, k.as_concrete_TypeRef(), kCFAllocatorDefault, 0) };
        if v.is_null() { None } else { Some(unsafe { CFType::wrap_under_create_rule(v) }) }
    }

    /// 子孫（`parents == false`）または祖先（`parents == true`）をたどってプロパティを探す。
    pub fn search(&self, key: &str, parents: bool) -> Option<CFType> {
        let k = CFString::new(key);
        let opts = ITERATE_RECURSIVELY | if parents { ITERATE_PARENTS } else { 0 };
        let v = unsafe {
            IORegistryEntrySearchCFProperty(
                self.0,
                PLANE_SERVICE.as_ptr() as *const c_char,
                k.as_concrete_TypeRef(),
                kCFAllocatorDefault,
                opts,
            )
        };
        if v.is_null() { None } else { Some(unsafe { CFType::wrap_under_create_rule(v) }) }
    }
}
