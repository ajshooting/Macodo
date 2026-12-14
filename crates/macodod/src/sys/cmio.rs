//! CoreMediaIO（カメラ）の読み取り。映像には触れず、カメラの権限も要らない。

use core_foundation::base::TCFType;
use core_foundation::string::CFString;
use core_foundation_sys::string::CFStringRef;
use std::ffi::c_void;

#[repr(C)]
struct Addr {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreMediaIO", kind = "framework")]
unsafe extern "C" {
    fn CMIOObjectGetPropertyDataSize(
        object: u32,
        address: *const Addr,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: *mut u32,
    ) -> i32;
    fn CMIOObjectGetPropertyData(
        object: u32,
        address: *const Addr,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: u32,
        data_used: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

const fn fcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

const SYSTEM_OBJECT: u32 = 1;
const SCOPE_GLOBAL: u32 = fcc(b"glob");

fn addr(selector: u32) -> Addr {
    Addr { selector, scope: SCOPE_GLOBAL, element: 0 }
}

pub fn devices() -> Vec<u32> {
    let a = addr(fcc(b"dev#"));
    let mut size = 0u32;
    if unsafe { CMIOObjectGetPropertyDataSize(SYSTEM_OBJECT, &a, 0, std::ptr::null(), &mut size) } != 0 || size == 0 {
        return Vec::new();
    }
    let mut ids = vec![0u32; size as usize / 4];
    let mut used = 0u32;
    let r = unsafe {
        CMIOObjectGetPropertyData(SYSTEM_OBJECT, &a, 0, std::ptr::null(), size, &mut used, ids.as_mut_ptr() as *mut c_void)
    };
    if r != 0 {
        return Vec::new();
    }
    ids.truncate(used as usize / 4);
    ids
}

/// kCMIODevicePropertyDeviceIsRunningSomewhere
pub fn running_somewhere(dev: u32) -> Option<bool> {
    let a = addr(fcc(b"gone"));
    let mut v = 0u32;
    let mut used = 0u32;
    let r = unsafe { CMIOObjectGetPropertyData(dev, &a, 0, std::ptr::null(), 4, &mut used, &mut v as *mut u32 as *mut c_void) };
    if r == 0 { Some(v != 0) } else { None }
}

pub fn name(dev: u32) -> Option<String> {
    let a = addr(fcc(b"lnam"));
    let mut s: CFStringRef = std::ptr::null();
    let mut used = 0u32;
    let size = std::mem::size_of::<CFStringRef>() as u32;
    let r = unsafe {
        CMIOObjectGetPropertyData(dev, &a, 0, std::ptr::null(), size, &mut used, &mut s as *mut CFStringRef as *mut c_void)
    };
    if r != 0 || s.is_null() {
        return None;
    }
    Some(unsafe { CFString::wrap_under_create_rule(s) }.to_string())
}
