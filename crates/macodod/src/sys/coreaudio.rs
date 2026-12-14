//! CoreAudio（HAL）の読み取り。音声データには触れず、デバイスの状態だけを見る。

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

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Addr,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioHardwareServiceGetPropertyData(
        object: u32,
        address: *const Addr,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

const fn fcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

const SYSTEM_OBJECT: u32 = 1;
const SCOPE_GLOBAL: u32 = fcc(b"glob");
const SCOPE_OUTPUT: u32 = fcc(b"outp");
const ELEMENT_MAIN: u32 = 0;

fn get<T: Copy + Default>(obj: u32, selector: u32, scope: u32) -> Option<T> {
    let addr = Addr { selector, scope, element: ELEMENT_MAIN };
    let mut v = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    let r = unsafe {
        AudioObjectGetPropertyData(obj, &addr, 0, std::ptr::null(), &mut size, &mut v as *mut T as *mut c_void)
    };
    if r == 0 { Some(v) } else { None }
}

fn get_string(obj: u32, selector: u32) -> Option<String> {
    let addr = Addr { selector, scope: SCOPE_GLOBAL, element: ELEMENT_MAIN };
    let mut s: CFStringRef = std::ptr::null();
    let mut size = std::mem::size_of::<CFStringRef>() as u32;
    let r = unsafe {
        AudioObjectGetPropertyData(obj, &addr, 0, std::ptr::null(), &mut size, &mut s as *mut CFStringRef as *mut c_void)
    };
    if r != 0 || s.is_null() {
        return None;
    }
    Some(unsafe { CFString::wrap_under_create_rule(s) }.to_string())
}

/// 既定の出力（`output = true`）または入力デバイス。
pub fn default_device(output: bool) -> Option<u32> {
    let sel = if output { fcc(b"dOut") } else { fcc(b"dIn ") };
    get::<u32>(SYSTEM_OBJECT, sel, SCOPE_GLOBAL).filter(|&d| d != 0)
}

/// どこかのプロセスがこのデバイスの入出力を動かしているか（kAudioDevicePropertyDeviceIsRunningSomewhere）。
pub fn running_somewhere(dev: u32) -> Option<bool> {
    get::<u32>(dev, fcc(b"gone"), SCOPE_GLOBAL).map(|v| v != 0)
}

pub fn uid(dev: u32) -> Option<String> {
    get_string(dev, fcc(b"uid "))
}

pub fn name(dev: u32) -> Option<String> {
    get_string(dev, fcc(b"lnam"))
}

/// 出力の音量 0.0〜1.0（kAudioHardwareServiceDeviceProperty_VirtualMainVolume）。対応しないデバイスは None。
pub fn volume(dev: u32) -> Option<f32> {
    let addr = Addr { selector: fcc(b"vmvc"), scope: SCOPE_OUTPUT, element: ELEMENT_MAIN };
    let mut v: f32 = 0.0;
    let mut size = std::mem::size_of::<f32>() as u32;
    let r = unsafe {
        AudioHardwareServiceGetPropertyData(dev, &addr, 0, std::ptr::null(), &mut size, &mut v as *mut f32 as *mut c_void)
    };
    if r == 0 && v.is_finite() { Some(v.clamp(0.0, 1.0)) } else { None }
}

pub fn muted(dev: u32) -> Option<bool> {
    get::<u32>(dev, fcc(b"mute"), SCOPE_OUTPUT).map(|v| v != 0)
}
