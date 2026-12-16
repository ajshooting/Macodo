//! CGEventTap（ListenOnly）とディスプレイ情報、入力監視の権限。
//!
//! タップは 1 つにつき専用スレッドを 1 本立て、そのスレッドの CFRunLoop で回す。
//! コールバック（ホットパス）ではロック待ち・I/O・メモリ確保をしないこと。
//! `kCGEventTapDisabledByTimeout` / `ByUserInput` を受けたら即座に再有効化する。

use core_foundation_sys::base::{CFRelease, CFRetain, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::mach_port::{CFMachPortCreateRunLoopSource, CFMachPortInvalidate, CFMachPortRef};
use core_foundation_sys::runloop::{
    CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRef, CFRunLoopRemoveSource, CFRunLoopRun, CFRunLoopStop,
    kCFRunLoopCommonModes,
};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;

pub type CGEventRef = *mut c_void;
type CGEventTapProxy = *mut c_void;
type TapCallback = extern "C" fn(CGEventTapProxy, u32, CGEventRef, *mut c_void) -> CGEventRef;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: TapCallback,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGGetOnlineDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGDisplayScreenSize(display: u32) -> CGSize;
    fn CGDisplayIsBuiltin(display: u32) -> u32;
    fn CGDisplayVendorNumber(display: u32) -> u32;
    fn CGDisplayModelNumber(display: u32) -> u32;
    fn CGDisplaySerialNumber(display: u32) -> u32;
    fn CGDisplayPixelsWide(display: u32) -> usize;
    fn CGDisplayPixelsHigh(display: u32) -> usize;
}

// ---- イベント種別とフィールド（CGEventTypes.h）
pub const EV_LEFT_DOWN: u32 = 1;
pub const EV_RIGHT_DOWN: u32 = 3;
pub const EV_MOUSE_MOVED: u32 = 5;
pub const EV_LEFT_DRAGGED: u32 = 6;
pub const EV_RIGHT_DRAGGED: u32 = 7;
pub const EV_KEY_DOWN: u32 = 10;
pub const EV_KEY_UP: u32 = 11;
pub const EV_FLAGS_CHANGED: u32 = 12;
/// NX_SYSDEFINED。Fn なしで押した明るさ・音量・再生などのキーは keyDown ではなくこれで届く。
pub const EV_SYSTEM_DEFINED: u32 = 14;
pub const EV_SCROLL: u32 = 22;
pub const EV_OTHER_DOWN: u32 = 25;
pub const EV_OTHER_DRAGGED: u32 = 27;
const EV_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const EV_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

pub const FIELD_MOUSE_CLICK_STATE: u32 = 1;
pub const FIELD_KEY_AUTOREPEAT: u32 = 8;
pub const FIELD_KEYCODE: u32 = 9;
/// kCGEventSourceUnixProcessID（イベントを作ったプロセス）
pub const FIELD_SOURCE_PID: u32 = 41;
/// kCGEventSourceStateID（1 = HID システム、0 = 合成されたセッション、それ以外 = 独自のソース）
pub const FIELD_SOURCE_STATE_ID: u32 = 45;
/// kCGEventSourceStateHIDSystemState（物理的な入力装置から来たイベント）
pub const SOURCE_STATE_HID: i64 = 1;
pub const FIELD_SCROLL_POINT_DELTA_Y: u32 = 96;
pub const FIELD_SCROLL_POINT_DELTA_X: u32 = 97;
pub const FIELD_SCROLL_MOMENTUM_PHASE: u32 = 123;
// NX_SYSDEFINED の subtype と data1（NSEvent の subtype / data1）。CGEventField には無い非公開の番号。
// NSEvent から作った CGEvent で確かめた（docs/PLATFORM-NOTES.md）。
pub const FIELD_SYSDEF_SUBTYPE: u32 = 99;
pub const FIELD_SYSDEF_DATA1: u32 = 149;

pub const FLAG_SHIFT: u64 = 0x0002_0000;
pub const FLAG_CONTROL: u64 = 0x0004_0000;
pub const FLAG_OPTION: u64 = 0x0008_0000;
pub const FLAG_COMMAND: u64 = 0x0010_0000;
pub const FLAG_FN: u64 = 0x0080_0000;

pub const fn mask(types: &[u32]) -> u64 {
    let mut m = 0u64;
    let mut i = 0;
    while i < types.len() {
        m |= 1 << types[i];
        i += 1;
    }
    m
}

pub fn integer_field(ev: CGEventRef, field: u32) -> i64 {
    unsafe { CGEventGetIntegerValueField(ev, field) }
}

pub fn flags(ev: CGEventRef) -> u64 {
    unsafe { CGEventGetFlags(ev) }
}

pub fn location(ev: CGEventRef) -> CGPoint {
    unsafe { CGEventGetLocation(ev) }
}

/// 入力監視（キーボードの読み取り）が許可されているか。
pub fn listen_access() -> bool {
    unsafe { CGPreflightListenEventAccess() }
}

/// 入力監視の許可を求めるダイアログを出す（責任プロセスに対して）。
pub fn request_listen_access() -> bool {
    unsafe { CGRequestListenEventAccess() }
}

// ---------------------------------------------------------------- タップ

struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}

/// ホットパスの処理。`(event type, event)` を受け取る。
pub type Handler = Box<dyn FnMut(u32, CGEventRef) + Send>;

struct TapState {
    port: CFMachPortRef,
    handler: Handler,
    reenabled: &'static AtomicU64,
}

/// タイムアウト等で無効化されて再有効化した回数（全タップ合計）。
pub static TAP_REENABLED: AtomicU64 = AtomicU64::new(0);

extern "C" fn tap_callback(_proxy: CGEventTapProxy, etype: u32, event: CGEventRef, user: *mut c_void) -> CGEventRef {
    let state = unsafe { &mut *(user as *mut TapState) };
    if etype == EV_TAP_DISABLED_BY_TIMEOUT || etype == EV_TAP_DISABLED_BY_USER_INPUT {
        unsafe { CGEventTapEnable(state.port, true) };
        state.reenabled.fetch_add(1, Ordering::Relaxed);
        return event;
    }
    // panic を C 側に伝播させない（伝播するとプロセスごと落ちる）
    let _ = catch_unwind(AssertUnwindSafe(|| (state.handler)(etype, event)));
    event
}

/// 専用スレッドで動くイベントタップ。Drop で止まる。
pub struct EventTap {
    run_loop: SendPtr,
    thread: Option<JoinHandle<()>>,
}

impl EventTap {
    pub fn start(name: &str, event_mask: u64, handler: Handler) -> Result<EventTap, String> {
        let (tx, rx) = sync_channel::<Result<SendPtr, String>>(1);
        let thread = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || unsafe {
                let mut state =
                    Box::new(TapState { port: std::ptr::null_mut(), handler, reenabled: &TAP_REENABLED });
                // kCGSessionEventTap = 1, kCGHeadInsertEventTap = 0, kCGEventTapOptionListenOnly = 1
                let port = CGEventTapCreate(1, 0, 1, event_mask, tap_callback, &mut *state as *mut TapState as *mut c_void);
                if port.is_null() {
                    let _ = tx.send(Err("CGEventTapCreate が失敗しました（入力監視の許可が無い可能性）".into()));
                    return;
                }
                state.port = port;
                let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0);
                let rl = CFRunLoopGetCurrent();
                CFRetain(rl as CFTypeRef);
                CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
                CGEventTapEnable(port, true);
                let _ = tx.send(Ok(SendPtr(rl as *mut c_void)));
                CFRunLoopRun();
                CGEventTapEnable(port, false);
                CFRunLoopRemoveSource(rl, source, kCFRunLoopCommonModes);
                CFMachPortInvalidate(port);
                CFRelease(source as CFTypeRef);
                CFRelease(port as CFTypeRef);
                drop(state);
            })
            .map_err(|e| e.to_string())?;
        match rx.recv() {
            Ok(Ok(rl)) => Ok(EventTap { run_loop: rl, thread: Some(thread) }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err("event tap thread died".into())
            }
        }
    }
}

impl Drop for EventTap {
    fn drop(&mut self) {
        unsafe { CFRunLoopStop(self.run_loop.0 as CFRunLoopRef) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe { CFRelease(self.run_loop.0 as CFTypeRef) };
    }
}

// ---------------------------------------------------------------- ディスプレイ

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub id: u32,
    pub builtin: bool,
    pub bounds: CGRect,
    /// 実寸の mm / 論理ポイント。EDID が無い・おかしい場合は 110 ppi とみなす。
    pub mm_per_pt: f64,
    pub vendor: u32,
    pub model: u32,
    pub serial: u32,
    pub pixels: (usize, usize),
}

impl Display {
    /// 個体を区別するキー（同じ機種を 2 台つないだ場合もシリアルで区別できることが多い）。
    pub fn key(&self) -> String {
        format!("{:04x}:{:04x}:{:08x}", self.vendor, self.model, self.serial)
    }

    pub fn contains(&self, p: CGPoint) -> bool {
        let b = self.bounds;
        p.x >= b.origin.x && p.x < b.origin.x + b.size.width && p.y >= b.origin.y && p.y < b.origin.y + b.size.height
    }
}

pub const FALLBACK_MM_PER_PT: f64 = 25.4 / 110.0;

fn list(online: bool) -> Vec<u32> {
    let mut ids = [0u32; 32];
    let mut n = 0u32;
    let r = unsafe {
        if online {
            CGGetOnlineDisplayList(32, ids.as_mut_ptr(), &mut n)
        } else {
            CGGetActiveDisplayList(32, ids.as_mut_ptr(), &mut n)
        }
    };
    if r != 0 {
        return Vec::new();
    }
    ids[..n as usize].to_vec()
}

fn describe(id: u32) -> Display {
    unsafe {
        let bounds = CGDisplayBounds(id);
        let size = CGDisplayScreenSize(id);
        let ratio = if bounds.size.width > 0.0 { size.width / bounds.size.width } else { 0.0 };
        let mm_per_pt = if (0.05..1.5).contains(&ratio) { ratio } else { FALLBACK_MM_PER_PT };
        Display {
            id,
            builtin: CGDisplayIsBuiltin(id) != 0,
            bounds,
            mm_per_pt,
            vendor: CGDisplayVendorNumber(id),
            model: CGDisplayModelNumber(id),
            serial: CGDisplaySerialNumber(id),
            pixels: (CGDisplayPixelsWide(id), CGDisplayPixelsHigh(id)),
        }
    }
}

/// 接続されているディスプレイ（ミラーリング・スリープ中も含む）。
pub fn online_displays() -> Vec<Display> {
    list(true).into_iter().map(describe).collect()
}

/// 描画中のディスプレイ（カーソル距離の換算用）。
pub fn active_displays() -> Vec<Display> {
    list(false).into_iter().map(describe).collect()
}

// ---------------------------------------------------------------- キーボード配列

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn LMGetKbdType() -> u8;
    fn KBGetLayoutType(keyboard_type: i16) -> u32;
}

/// 物理キーボードの配列（"ANSI" / "ISO" / "JIS"）。ヒートマップの描き分けに使う。
pub fn keyboard_layout() -> Option<String> {
    let t = unsafe { KBGetLayoutType(LMGetKbdType() as i16) };
    let s: String = t.to_be_bytes().iter().map(|&c| c as char).collect();
    let s = s.trim().to_string();
    if s.is_empty() || s.contains('?') { None } else { Some(s) }
}
