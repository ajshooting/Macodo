//! メインスレッドの CFRunLoop。
//!
//! NSWorkspace の通知はメインスレッドの run loop で届くので、`run` ではメインスレッドで
//! run loop を回し、サンプリングは別スレッドで行う。サンプリング側が終わったら `MainHandle::stop`。

use core_foundation_sys::base::kCFAllocatorDefault;
use core_foundation_sys::date::CFAbsoluteTimeGetCurrent;
use core_foundation_sys::runloop::{
    CFRunLoopAddTimer, CFRunLoopGetMain, CFRunLoopRef, CFRunLoopRunInMode, CFRunLoopStop, CFRunLoopTimerCreate,
    CFRunLoopTimerRef, kCFRunLoopCommonModes, kCFRunLoopDefaultMode,
};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static DONE: AtomicBool = AtomicBool::new(false);
static MAIN_EXITED: AtomicBool = AtomicBool::new(false);

pub struct MainHandle(*mut c_void);
unsafe impl Send for MainHandle {}

pub fn main_handle() -> MainHandle {
    MainHandle(unsafe { CFRunLoopGetMain() } as *mut c_void)
}

impl MainHandle {
    pub fn stop(&self) {
        DONE.store(true, Ordering::SeqCst);
        // メインがまだ run loop に入っていない瞬間に止めても効かないので、抜けるまで数回繰り返す
        for _ in 0..100 {
            if MAIN_EXITED.load(Ordering::SeqCst) {
                break;
            }
            unsafe { CFRunLoopStop(self.0 as CFRunLoopRef) };
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

extern "C" fn noop(_timer: CFRunLoopTimerRef, _info: *mut c_void) {}

/// メインスレッドで呼ぶ。`MainHandle::stop` されるまで戻らない。
pub fn run_main() {
    unsafe {
        // ソースが 1 つも無いと run loop はすぐ戻るので、ほぼ発火しないタイマーを置いておく
        let far = 1.0e9;
        let timer = CFRunLoopTimerCreate(
            kCFAllocatorDefault,
            CFAbsoluteTimeGetCurrent() + far,
            far,
            0,
            0,
            noop,
            std::ptr::null_mut(),
        );
        CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
        while !DONE.load(Ordering::SeqCst) {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 3600.0, 0);
        }
    }
    MAIN_EXITED.store(true, Ordering::SeqCst);
}
