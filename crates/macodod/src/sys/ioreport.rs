//! IOReport（**非公開 API**、/usr/lib/libIOReport.dylib）。
//!
//! "Energy Model" グループの各チャネルは、起動からの累積エネルギー（単位はチャネルごとに mJ / uJ / nJ）。
//! 累積値なので 1 分に 1 回読み、差分を取れば正確（高頻度で読む必要は無い）。
//! シグネチャは macmon などの既存実装と同じもの。将来の macOS で壊れたら、
//! このモジュールを使うコレクターだけが止まる。

use core_foundation::base::{CFType, TCFType};
use core_foundation::string::CFString;
use core_foundation_sys::array::{CFArrayGetCount, CFArrayGetValueAtIndex, CFArrayRef};
use core_foundation_sys::base::{CFRelease, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::{
    CFDictionaryCreateMutableCopy, CFDictionaryGetCount, CFDictionaryGetValue, CFDictionaryRef,
    CFMutableDictionaryRef,
};
use core_foundation_sys::string::CFStringRef;
use std::ffi::c_void;

#[link(name = "IOReport", kind = "dylib")]
unsafe extern "C" {
    fn IOReportCopyChannelsInGroup(
        group: CFStringRef,
        subgroup: CFStringRef,
        a: u64,
        b: u64,
        c: u64,
    ) -> CFDictionaryRef;
    fn IOReportCopyAllChannels(a: u64, b: u64) -> CFDictionaryRef;
    fn IOReportCreateSubscription(
        a: *const c_void,
        desired: CFMutableDictionaryRef,
        subscribed: *mut CFMutableDictionaryRef,
        channel_id: u64,
        b: CFTypeRef,
    ) -> CFTypeRef;
    fn IOReportCreateSamples(sub: CFTypeRef, channels: CFMutableDictionaryRef, a: CFTypeRef) -> CFDictionaryRef;
    fn IOReportSimpleGetIntegerValue(item: CFDictionaryRef, idx: i32) -> i64;
    fn IOReportChannelGetGroup(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetSubGroup(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetChannelName(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetUnitLabel(item: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetFormat(item: CFDictionaryRef) -> i32;
}

/// kIOReportFormatSimple
const FORMAT_SIMPLE: i32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    pub group: String,
    pub subgroup: String,
    pub name: String,
    pub unit: String,
    pub value: i64,
}

impl Channel {
    /// 1 単位あたりのジュール（単位がエネルギーでなければ None）。
    pub fn unit_scale(&self) -> Option<f64> {
        match self.unit.trim() {
            "J" => Some(1.0),
            "mJ" => Some(1e-3),
            "uJ" | "µJ" => Some(1e-6),
            "nJ" => Some(1e-9),
            _ => None,
        }
    }

    /// 値をジュールに換算する（単位が不明なら None）。
    pub fn joules(&self) -> Option<f64> {
        self.unit_scale().map(|s| self.value as f64 * s)
    }
}

fn cfstr(s: CFStringRef) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe { CFString::wrap_under_get_rule(s) }.to_string()
}

/// 1 つのグループへの購読。
pub struct Subscription {
    sub: CFTypeRef,
    channels: CFMutableDictionaryRef,
}

impl Subscription {
    pub fn new(group: &str) -> Option<Subscription> {
        let g = CFString::new(group);
        let chans = unsafe { IOReportCopyChannelsInGroup(g.as_concrete_TypeRef(), std::ptr::null(), 0, 0, 0) };
        Self::from_channels(chans)
    }

    /// 全チャネル（調査用。重いので常駐では使わない）。
    pub fn all() -> Option<Subscription> {
        Self::from_channels(unsafe { IOReportCopyAllChannels(0, 0) })
    }

    fn from_channels(chans: CFDictionaryRef) -> Option<Subscription> {
        unsafe {
            if chans.is_null() {
                return None;
            }
            let size = CFDictionaryGetCount(chans);
            let channels = CFDictionaryCreateMutableCopy(kCFAllocatorDefault, size, chans);
            CFRelease(chans as CFTypeRef);
            if channels.is_null() {
                return None;
            }
            let mut subscribed: CFMutableDictionaryRef = std::ptr::null_mut();
            let sub = IOReportCreateSubscription(std::ptr::null(), channels, &mut subscribed, 0, std::ptr::null());
            if !subscribed.is_null() {
                CFRelease(subscribed as CFTypeRef);
            }
            if sub.is_null() {
                CFRelease(channels as CFTypeRef);
                return None;
            }
            Some(Subscription { sub, channels })
        }
    }

    /// 現在の値（累積）を全チャネルぶん読む。単純値（Simple 形式）のチャネルだけを返す。
    pub fn sample(&self) -> Option<Vec<Channel>> {
        let samples = unsafe { IOReportCreateSamples(self.sub, self.channels, std::ptr::null()) };
        if samples.is_null() {
            return None;
        }
        // 所有権を CFType に渡して、抜けるときに解放させる
        let _owner = unsafe { CFType::wrap_under_create_rule(samples as CFTypeRef) };
        let key = CFString::from_static_string("IOReportChannels");
        let arr = unsafe { CFDictionaryGetValue(samples, key.as_concrete_TypeRef() as *const c_void) } as CFArrayRef;
        if arr.is_null() {
            return None;
        }
        let n = unsafe { CFArrayGetCount(arr) };
        let mut out = Vec::with_capacity(n.max(0) as usize);
        for i in 0..n {
            let item = unsafe { CFArrayGetValueAtIndex(arr, i) } as CFDictionaryRef;
            if item.is_null() || unsafe { IOReportChannelGetFormat(item) } != FORMAT_SIMPLE {
                continue;
            }
            unsafe {
                out.push(Channel {
                    group: cfstr(IOReportChannelGetGroup(item)),
                    subgroup: cfstr(IOReportChannelGetSubGroup(item)),
                    name: cfstr(IOReportChannelGetChannelName(item)),
                    unit: cfstr(IOReportChannelGetUnitLabel(item)),
                    value: IOReportSimpleGetIntegerValue(item, 0),
                });
            }
        }
        Some(out)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.sub);
            CFRelease(self.channels as CFTypeRef);
        }
    }
}
