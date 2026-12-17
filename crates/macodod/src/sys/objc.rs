//! Objective-C ランタイムを直接呼ぶ最小限のラッパー（AppKit の数メソッドだけのために
//! objc2 系のクレートを入れないため）。
//!
//! - NSPasteboard.general.changeCount（中身は読まない）
//! - NSWorkspace の前面アプリ、`NSWorkspaceDidActivateApplicationNotification` の購読
//! - CoreWLAN（`sys::wifi`）もここの小道具を使う
//!
//! `objc_msgSend` は呼ぶたびに正しい関数型へ transmute して使う（arm64 では可変長引数として呼べない）。
//! 通知はメインスレッドの CFRunLoop で届く（main.rs がメインスレッドで run loop を回す）。

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) type Id = *mut c_void;
type Sel = *mut c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSWorkspaceDidActivateApplicationNotification: Id;
    static NSWorkspaceDidLaunchApplicationNotification: Id;
    static NSWorkspaceActiveSpaceDidChangeNotification: Id;
    static NSWorkspaceApplicationKey: Id;
}

#[link(name = "System")]
unsafe extern "C" {
    static _NSConcreteGlobalBlock: c_void;
}

pub(super) fn sel(name: &str) -> Sel {
    let c = CString::new(name).expect("selector");
    unsafe { sel_registerName(c.as_ptr()) }
}

pub(super) fn class(name: &str) -> Id {
    let c = CString::new(name).expect("class");
    unsafe { objc_getClass(c.as_ptr()) }
}

pub(super) unsafe fn send0(obj: Id, s: &str) -> Id {
    if obj.is_null() {
        return std::ptr::null_mut();
    }
    let f: extern "C" fn(Id, Sel) -> Id = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    f(obj, sel(s))
}

pub(super) unsafe fn send0_isize(obj: Id, s: &str) -> isize {
    let f: extern "C" fn(Id, Sel) -> isize = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    f(obj, sel(s))
}

unsafe fn send1(obj: Id, s: &str, a: Id) -> Id {
    if obj.is_null() {
        return std::ptr::null_mut();
    }
    let f: extern "C" fn(Id, Sel, Id) -> Id = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    f(obj, sel(s), a)
}

/// NSString → String
pub(super) unsafe fn nsstring(s: Id) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let f: extern "C" fn(Id, Sel) -> *const c_char = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    let p = f(s, sel("UTF8String"));
    if p.is_null() { None } else { Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()) }
}

pub(super) struct Pool(*mut c_void);
impl Pool {
    pub(super) fn new() -> Pool {
        Pool(unsafe { objc_autoreleasePoolPush() })
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) };
    }
}

// ---------------------------------------------------------------- クリップボード

/// `NSPasteboard.generalPasteboard.changeCount`。中身には一切触れない。
pub fn pasteboard_change_count() -> Option<i64> {
    let _pool = Pool::new();
    unsafe {
        let pb = send0(class("NSPasteboard"), "generalPasteboard");
        if pb.is_null() {
            return None;
        }
        Some(send0_isize(pb, "changeCount") as i64)
    }
}

// ---------------------------------------------------------------- 前面アプリ

#[derive(Clone, Debug, PartialEq)]
pub struct AppInfo {
    pub bundle_id: String,
    pub name: String,
}

unsafe fn app_info(app: Id) -> Option<AppInfo> {
    if app.is_null() {
        return None;
    }
    let bundle_id = unsafe { nsstring(send0(app, "bundleIdentifier")) }.unwrap_or_else(|| "(unknown)".into());
    let name = unsafe { nsstring(send0(app, "localizedName")) }.unwrap_or_default();
    Some(AppInfo { bundle_id, name })
}

pub fn frontmost_app() -> Option<AppInfo> {
    let _pool = Pool::new();
    unsafe {
        let ws = send0(class("NSWorkspace"), "sharedWorkspace");
        app_info(send0(ws, "frontmostApplication"))
    }
}

/// 通知で届いた前面アプリの切り替え・アプリの起動（時刻, アプリ）。サンプリング側が取り出す。
pub static APP_SWITCHES: Mutex<Vec<(f64, AppInfo)>> = Mutex::new(Vec::new());
pub static APP_LAUNCHES: Mutex<Vec<(f64, AppInfo)>> = Mutex::new(Vec::new());
/// デスクトップ（Spaces）を切り替えた回数
pub static SPACE_CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static OBSERVING_APPS: AtomicBool = AtomicBool::new(false);
static OBSERVING_SPACES: AtomicBool = AtomicBool::new(false);
static REGISTERED_APPS: AtomicBool = AtomicBool::new(false);
static REGISTERED_SPACES: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct BlockDescriptor {
    reserved: usize,
    size: usize,
}

/// キャプチャを持たないグローバルブロック（Block ABI）。
#[repr(C)]
struct GlobalBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: extern "C" fn(*mut GlobalBlock, Id),
    descriptor: *const BlockDescriptor,
}
unsafe impl Sync for GlobalBlock {}

static DESCRIPTOR: BlockDescriptor = BlockDescriptor { reserved: 0, size: std::mem::size_of::<GlobalBlock>() };
const BLOCK_IS_GLOBAL: i32 = 1 << 28;

fn push_app(list: &Mutex<Vec<(f64, AppInfo)>>, notification: Id) {
    let _ = std::panic::catch_unwind(|| {
        let _pool = Pool::new();
        let info = unsafe {
            let user_info = send0(notification, "userInfo");
            app_info(send1(user_info, "objectForKey:", NSWorkspaceApplicationKey))
        };
        if let Some(info) = info {
            let now = macodo_core::timeutil::now_f64();
            if let Ok(mut v) = list.lock()
                && v.len() < 10_000 {
                    v.push((now, info));
                }
        }
    });
}

extern "C" fn on_activate(_block: *mut GlobalBlock, notification: Id) {
    if OBSERVING_APPS.load(Ordering::Relaxed) {
        push_app(&APP_SWITCHES, notification);
    }
}

extern "C" fn on_launch(_block: *mut GlobalBlock, notification: Id) {
    if OBSERVING_APPS.load(Ordering::Relaxed) {
        push_app(&APP_LAUNCHES, notification);
    }
}

extern "C" fn on_space(_block: *mut GlobalBlock, _notification: Id) {
    if OBSERVING_SPACES.load(Ordering::Relaxed) {
        SPACE_CHANGES.fetch_add(1, Ordering::Relaxed);
    }
}

/// NSWorkspace の通知センターに、グローバルブロックで購読を登録する（解除はしない。フラグで止める）。
fn register(name: Id, invoke: extern "C" fn(*mut GlobalBlock, Id)) -> bool {
    // 'static なブロック。Block_copy されてもグローバルブロックはそのまま使われる。
    let block: &'static mut GlobalBlock = Box::leak(Box::new(GlobalBlock {
        isa: unsafe { &_NSConcreteGlobalBlock as *const c_void },
        flags: BLOCK_IS_GLOBAL,
        reserved: 0,
        invoke,
        descriptor: &DESCRIPTOR,
    }));
    let _pool = Pool::new();
    unsafe {
        let ws = send0(class("NSWorkspace"), "sharedWorkspace");
        let center = send0(ws, "notificationCenter");
        if center.is_null() {
            return false;
        }
        let f: extern "C" fn(Id, Sel, Id, Id, Id, *mut GlobalBlock) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let token = f(
            center,
            sel("addObserverForName:object:queue:usingBlock:"),
            name,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            block,
        );
        // 返り値の observer トークンは自動解放されるので保持しておく
        if !token.is_null() {
            send0(token, "retain");
        }
        !token.is_null()
    }
}

/// 前面アプリの切り替えとアプリの起動を購読する。
pub fn observe_apps(on: bool) -> bool {
    OBSERVING_APPS.store(on, Ordering::Relaxed);
    if !on || REGISTERED_APPS.swap(true, Ordering::SeqCst) {
        return true;
    }
    let ok = unsafe {
        register(NSWorkspaceDidActivateApplicationNotification, on_activate)
            && register(NSWorkspaceDidLaunchApplicationNotification, on_launch)
    };
    if !ok {
        REGISTERED_APPS.store(false, Ordering::SeqCst);
    }
    ok
}

/// デスクトップ（Spaces）の切り替えを購読する。
pub fn observe_spaces(on: bool) -> bool {
    OBSERVING_SPACES.store(on, Ordering::Relaxed);
    if !on || REGISTERED_SPACES.swap(true, Ordering::SeqCst) {
        return true;
    }
    let ok = unsafe { register(NSWorkspaceActiveSpaceDidChangeNotification, on_space) };
    if !ok {
        REGISTERED_SPACES.store(false, Ordering::SeqCst);
    }
    ok
}
