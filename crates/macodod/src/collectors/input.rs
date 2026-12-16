//! 入力系（キーボード・ショートカット・マウス）。
//!
//! - 3 つのコレクター（＝設定の 3 トグル）が 1 つの `InputHub` を共有する。
//! - キーボード用とマウス用でタップを分ける。キーボードのタップには入力監視の許可が要るが、
//!   マウス側は許可が無くても動く見込みなので、許可が無くてもマウスの記録は続けられる。
//! - タップのコールバック（ホットパス）では Atomic の加算だけを行う。ロック待ち・I/O・確保はしない。
//! - **キーの順序や文字は持たない。** 持つのはキーコード別の回数だけ。DB にはディメンション
//!   （1 時間単位）としてしか書かない。オートリピートは数えない。
//! - Fn なしで押した上段キーのうち、明るさ・音量・再生などは keyDown ではなく NX_SYSDEFINED で届くので、
//!   キーの種類（NX_KEYTYPE）別に別のディメンションで数える。Mission Control や Spotlight などは
//!   128 以上のキーコードの keyDown で届くので、キーコードは 0x7f で切らずにそのまま数える。
//! - オフにした機能のイベントはコールバック内でも数えない（フラグで捨てる）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, MinuteCtx};
use crate::sys::cgevent::{self, CGPoint, Display, EventTap};

pub const MAX_APPS: usize = 512;
/// キーコードの数（CGKeyCode は 16 bit だが、実際に届くのは 0〜255）。
const KEY_SLOTS: usize = 256;
const SHORTCUT_SLOTS: usize = 16 * KEY_SLOTS;

/// NX_SUBTYPE_AUX_CONTROL_BUTTONS（IOLLEvent.h）
const NX_SUBTYPE_AUX_CONTROL_BUTTONS: i64 = 8;

/// 数えるメディアキー（添字 = NX_KEYTYPE_*、ev_keymap.h）。名前は DB のディメンションの key なので変えない。
/// Caps Lock（4）は flagsChanged で数えているので除く。電源（6）や矢印（8, 9）など、
/// キーを押したことにならないもの・ほかのイベントと重なるものも除く。
const MEDIA_KEYS: [Option<&str>; 24] = [
    Some("volume_up"),          // 0 NX_KEYTYPE_SOUND_UP
    Some("volume_down"),        // 1 NX_KEYTYPE_SOUND_DOWN
    Some("brightness_up"),      // 2 NX_KEYTYPE_BRIGHTNESS_UP
    Some("brightness_down"),    // 3 NX_KEYTYPE_BRIGHTNESS_DOWN
    None,                       // 4 NX_KEYTYPE_CAPS_LOCK
    None,                       // 5 NX_KEYTYPE_HELP
    None,                       // 6 NX_POWER_KEY
    Some("mute"),               // 7 NX_KEYTYPE_MUTE
    None,                       // 8 NX_UP_ARROW_KEY
    None,                       // 9 NX_DOWN_ARROW_KEY
    None,                       // 10 NX_KEYTYPE_NUM_LOCK
    Some("contrast_up"),        // 11 NX_KEYTYPE_CONTRAST_UP
    Some("contrast_down"),      // 12 NX_KEYTYPE_CONTRAST_DOWN
    Some("launch_panel"),       // 13 NX_KEYTYPE_LAUNCH_PANEL
    Some("eject"),              // 14 NX_KEYTYPE_EJECT
    Some("video_mirror"),       // 15 NX_KEYTYPE_VIDMIRROR
    Some("play"),               // 16 NX_KEYTYPE_PLAY
    Some("next"),               // 17 NX_KEYTYPE_NEXT
    Some("previous"),           // 18 NX_KEYTYPE_PREVIOUS
    Some("fast_forward"),       // 19 NX_KEYTYPE_FAST
    Some("rewind"),             // 20 NX_KEYTYPE_REWIND
    Some("illumination_up"),    // 21 NX_KEYTYPE_ILLUMINATION_UP
    Some("illumination_down"),  // 22 NX_KEYTYPE_ILLUMINATION_DOWN
    Some("illumination_toggle"), // 23 NX_KEYTYPE_ILLUMINATION_TOGGLE
];

/// メディアキーの名前（数えない種類なら None）。
pub fn media_key_name(keytype: usize) -> Option<&'static str> {
    MEDIA_KEYS.get(keytype).copied().flatten()
}

/// NX_SYSDEFINED の subtype と data1 を読み解く。`(キーの種類, 押した, リピート)`。
/// data1 = (種類 << 16) | (状態 << 8) | リピート。状態は 0xA = 押した、0xB = 離した。
pub fn decode_aux_key(subtype: i64, data1: i64) -> Option<(usize, bool, bool)> {
    if subtype != NX_SUBTYPE_AUX_CONTROL_BUTTONS {
        return None;
    }
    let keytype = ((data1 >> 16) & 0xffff) as usize;
    let down = (data1 >> 8) & 0xff == 0xA;
    let repeat = data1 & 1 != 0;
    Some((keytype, down, repeat))
}

/// 数えるメディアキーを押した（リピートでない）ときだけ、その種類を返す。
fn media_key_down(subtype: i64, data1: i64) -> Option<usize> {
    let (t, down, repeat) = decode_aux_key(subtype, data1)?;
    (down && !repeat && media_key_name(t).is_some()).then_some(t)
}

const MOD_CMD: u32 = 1;
const MOD_CTRL: u32 = 2;
const MOD_OPT: u32 = 4;
const MOD_SHIFT: u32 = 8;

/// アプリの番号付け（0 = 不明）。キーボードのタップはこの番号で前面アプリ別に数える。
#[derive(Default)]
pub struct AppTable {
    pub ids: Vec<(String, String)>,
    index: HashMap<String, u32>,
}

impl AppTable {
    pub fn intern(&mut self, bundle_id: &str, name: &str) -> u32 {
        if self.ids.is_empty() {
            self.ids.push(("(unknown)".into(), String::new()));
        }
        if let Some(&i) = self.index.get(bundle_id) {
            return i;
        }
        if self.ids.len() >= MAX_APPS {
            return 0;
        }
        let i = self.ids.len() as u32;
        self.ids.push((bundle_id.to_string(), name.to_string()));
        self.index.insert(bundle_id.to_string(), i);
        i
    }
}

/// タップのスレッドとサンプリングのスレッドが共有するカウンタ。
pub struct Shared {
    pub keyboard_on: AtomicBool,
    pub shortcuts_on: AtomicBool,
    pub mouse_on: AtomicBool,
    pub keys: Vec<AtomicU32>,
    /// 添字 = NX_KEYTYPE_*
    pub media_keys: Vec<AtomicU32>,
    pub keystrokes: AtomicU64,
    pub modifier_presses: AtomicU64,
    pub shortcuts: Vec<AtomicU32>,
    pub copy: AtomicU64,
    pub cut: AtomicU64,
    pub paste: AtomicU64,
    pub clicks: [AtomicU64; 3],
    /// [ダブル, トリプル]
    pub multi_clicks: [AtomicU64; 2],
    pub cursor_um: AtomicU64,
    pub scroll_um: AtomicU64,
    pub scroll_momentum_um: AtomicU64,
    pub geom_gen: AtomicU64,
    pub geom: Mutex<Vec<Display>>,
    pub current_app: AtomicU32,
    pub app_keys: Vec<AtomicU32>,
    pub apps: Mutex<AppTable>,
}

fn atomics32(n: usize) -> Vec<AtomicU32> {
    (0..n).map(|_| AtomicU32::new(0)).collect()
}

impl Shared {
    fn new() -> Shared {
        Shared {
            keyboard_on: AtomicBool::new(false),
            shortcuts_on: AtomicBool::new(false),
            mouse_on: AtomicBool::new(false),
            keys: atomics32(KEY_SLOTS),
            media_keys: atomics32(MEDIA_KEYS.len()),
            keystrokes: AtomicU64::new(0),
            modifier_presses: AtomicU64::new(0),
            shortcuts: atomics32(SHORTCUT_SLOTS),
            copy: AtomicU64::new(0),
            cut: AtomicU64::new(0),
            paste: AtomicU64::new(0),
            clicks: [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
            multi_clicks: [AtomicU64::new(0), AtomicU64::new(0)],
            cursor_um: AtomicU64::new(0),
            scroll_um: AtomicU64::new(0),
            scroll_momentum_um: AtomicU64::new(0),
            geom_gen: AtomicU64::new(0),
            geom: Mutex::new(Vec::new()),
            current_app: AtomicU32::new(0),
            app_keys: atomics32(MAX_APPS),
            apps: Mutex::new(AppTable::default()),
        }
    }

    /// ディスプレイ構成を更新する（変わったときだけ世代を進める）。
    pub fn refresh_geometry(&self) {
        let now = cgevent::active_displays();
        if let Ok(mut g) = self.geom.lock()
            && *g != now {
                *g = now;
                self.geom_gen.fetch_add(1, Relaxed);
            }
    }
}

#[derive(Default)]
struct Taps {
    keys: Option<EventTap>,
    mouse: Option<EventTap>,
}

pub struct InputHub {
    pub shared: Arc<Shared>,
    taps: Mutex<Taps>,
}

#[derive(Clone, Copy)]
enum Feature {
    Keyboard,
    Shortcuts,
    Mouse,
}

impl InputHub {
    pub fn new() -> Arc<InputHub> {
        Arc::new(InputHub { shared: Arc::new(Shared::new()), taps: Mutex::new(Taps::default()) })
    }

    fn flag(&self, f: Feature) -> &AtomicBool {
        match f {
            Feature::Keyboard => &self.shared.keyboard_on,
            Feature::Shortcuts => &self.shared.shortcuts_on,
            Feature::Mouse => &self.shared.mouse_on,
        }
    }

    fn set(&self, f: Feature, on: bool) -> CResult {
        self.flag(f).store(on, Relaxed);
        let r = self.sync();
        if r.is_err() {
            self.flag(f).store(false, Relaxed);
            let _ = self.sync();
        }
        r
    }

    /// フラグに合わせてタップを作る・止める。
    fn sync(&self) -> CResult {
        let sh = &self.shared;
        let mut taps = self.taps.lock().map_err(|_| CollectError::Failed("taps lock poisoned".into()))?;
        let want_keys = sh.keyboard_on.load(Relaxed) || sh.shortcuts_on.load(Relaxed);
        if want_keys && taps.keys.is_none() {
            if !cgevent::listen_access() {
                // 許可を求めるダイアログを、このプロセスで 1 回だけ出す（システム設定の一覧にも載る）
                static REQUESTED: AtomicBool = AtomicBool::new(false);
                if !REQUESTED.swap(true, Relaxed) {
                    log::info!("入力監視の許可を求めます");
                    cgevent::request_listen_access();
                }
                return Err(CollectError::Permission(
                    "入力監視の許可がありません（システム設定 > プライバシーとセキュリティ > 入力監視 で「Macodo」をオン。ターミナルから起動した場合はそのターミナル）".into(),
                ));
            }
            let tap = EventTap::start("input-keys", key_mask(), key_handler(sh.clone()))
                .map_err(CollectError::Permission)?;
            taps.keys = Some(tap);
        } else if !want_keys {
            taps.keys = None;
        }
        let want_mouse = sh.mouse_on.load(Relaxed);
        if want_mouse && taps.mouse.is_none() {
            sh.refresh_geometry();
            let tap = EventTap::start("input-mouse", mouse_mask(), mouse_handler(sh.clone()))
                .map_err(CollectError::Unavailable)?;
            taps.mouse = Some(tap);
        } else if !want_mouse {
            taps.mouse = None;
        }
        Ok(())
    }
}

fn key_mask() -> u64 {
    cgevent::mask(&[cgevent::EV_KEY_DOWN, cgevent::EV_FLAGS_CHANGED, cgevent::EV_SYSTEM_DEFINED])
}

fn mouse_mask() -> u64 {
    cgevent::mask(&[
        cgevent::EV_LEFT_DOWN,
        cgevent::EV_RIGHT_DOWN,
        cgevent::EV_OTHER_DOWN,
        cgevent::EV_MOUSE_MOVED,
        cgevent::EV_LEFT_DRAGGED,
        cgevent::EV_RIGHT_DRAGGED,
        cgevent::EV_OTHER_DRAGGED,
        cgevent::EV_SCROLL,
    ])
}

fn mods(flags: u64) -> u32 {
    let mut m = 0;
    if flags & cgevent::FLAG_COMMAND != 0 {
        m |= MOD_CMD;
    }
    if flags & cgevent::FLAG_CONTROL != 0 {
        m |= MOD_CTRL;
    }
    if flags & cgevent::FLAG_OPTION != 0 {
        m |= MOD_OPT;
    }
    if flags & cgevent::FLAG_SHIFT != 0 {
        m |= MOD_SHIFT;
    }
    m
}

/// flagsChanged が「押した」側か（左右の修飾キーを区別するデバイス依存ビットで判定）。
fn modifier_pressed(keycode: i64, flags: u64) -> bool {
    let bit: u64 = match keycode {
        55 => 0x08,   // 左 Command
        54 => 0x10,   // 右 Command
        56 => 0x02,   // 左 Shift
        60 => 0x04,   // 右 Shift
        59 => 0x01,   // 左 Control
        62 => 0x2000, // 右 Control
        58 => 0x20,   // 左 Option
        61 => 0x40,   // 右 Option
        63 => cgevent::FLAG_FN,
        57 => return true, // Caps Lock は押すたびに 1 回だけ届く
        _ => return false,
    };
    flags & bit != 0
}

/// keyDown を数えるか。128 以上のキーコード（上段キーの特殊機能）は、システムが同じ入力を
/// 合成して出し直すことがあるので、物理キーから来たものだけを数える
/// （音声入力のキー 176 は、Siri.app が src=0 の keyDown をもう 1 回出す。docs/PLATFORM-NOTES.md）。
fn counts_key_down(keycode: usize, source_state: i64) -> bool {
    keycode < 128 || source_state == cgevent::SOURCE_STATE_HID
}

/// 総打鍵数と、前面アプリ別の打鍵数を 1 つ進める。
fn count_stroke(sh: &Shared) {
    sh.keystrokes.fetch_add(1, Relaxed);
    let slot = sh.current_app.load(Relaxed) as usize;
    if slot < MAX_APPS {
        sh.app_keys[slot].fetch_add(1, Relaxed);
    }
}

fn key_handler(sh: Arc<Shared>) -> cgevent::Handler {
    Box::new(move |etype, ev| match etype {
        cgevent::EV_KEY_DOWN => {
            if cgevent::integer_field(ev, cgevent::FIELD_KEY_AUTOREPEAT) != 0 {
                return;
            }
            let kc = cgevent::integer_field(ev, cgevent::FIELD_KEYCODE) as usize;
            if !counts_key_down(kc, cgevent::integer_field(ev, cgevent::FIELD_SOURCE_STATE_ID)) {
                return;
            }
            let fl = cgevent::flags(ev);
            if sh.keyboard_on.load(Relaxed) {
                if let Some(a) = sh.keys.get(kc) {
                    a.fetch_add(1, Relaxed);
                }
                count_stroke(&sh);
            }
            if sh.shortcuts_on.load(Relaxed) && kc < KEY_SLOTS {
                let m = mods(fl);
                if m & (MOD_CMD | MOD_CTRL | MOD_OPT) != 0 {
                    sh.shortcuts[((m as usize) << 8) | kc].fetch_add(1, Relaxed);
                }
                // Cmd+C / X / V（Control 併用は別の意味なので除く）。キーコードは物理位置（ANSI の C/X/V）
                if m & MOD_CMD != 0 && m & MOD_CTRL == 0 {
                    match kc {
                        8 => sh.copy.fetch_add(1, Relaxed),
                        7 => sh.cut.fetch_add(1, Relaxed),
                        9 => sh.paste.fetch_add(1, Relaxed),
                        _ => 0,
                    };
                }
            }
        }
        cgevent::EV_FLAGS_CHANGED => {
            if sh.keyboard_on.load(Relaxed) {
                let kc = cgevent::integer_field(ev, cgevent::FIELD_KEYCODE);
                if modifier_pressed(kc, cgevent::flags(ev)) {
                    sh.keys[(kc as usize) & 0x7f].fetch_add(1, Relaxed);
                    sh.modifier_presses.fetch_add(1, Relaxed);
                }
            }
        }
        cgevent::EV_SYSTEM_DEFINED => {
            if !sh.keyboard_on.load(Relaxed) {
                return;
            }
            // マウスのボタン（subtype 7）などもここに来るので、subtype を先に見る
            let st = cgevent::integer_field(ev, cgevent::FIELD_SYSDEF_SUBTYPE);
            if st != NX_SUBTYPE_AUX_CONTROL_BUTTONS {
                return;
            }
            if let Some(t) = media_key_down(st, cgevent::integer_field(ev, cgevent::FIELD_SYSDEF_DATA1)) {
                sh.media_keys[t].fetch_add(1, Relaxed);
                count_stroke(&sh);
            }
        }
        _ => {}
    })
}

/// µm を整数で積算する（端数は呼び出し側で持ち越す）。
fn add_um(a: &AtomicU64, frac: &mut f64, um: f64) {
    *frac += um;
    let whole = frac.floor();
    if whole >= 1.0 {
        a.fetch_add(whole as u64, Relaxed);
        *frac -= whole;
    }
}

fn mm_per_pt(displays: &[Display], p: CGPoint) -> f64 {
    displays
        .iter()
        .find(|d| d.contains(p))
        .or_else(|| displays.first())
        .map(|d| d.mm_per_pt)
        .unwrap_or(cgevent::FALLBACK_MM_PER_PT)
}

fn mouse_handler(sh: Arc<Shared>) -> cgevent::Handler {
    let mut prev: Option<CGPoint> = None;
    let mut seen_gen = u64::MAX;
    let mut displays: Vec<Display> = Vec::new();
    let (mut f_cursor, mut f_scroll, mut f_momentum) = (0.0, 0.0, 0.0);
    Box::new(move |etype, ev| {
        if !sh.mouse_on.load(Relaxed) {
            return;
        }
        let g = sh.geom_gen.load(Relaxed);
        if g != seen_gen {
            // 構成が変わったときだけ（try_lock なので待たない）
            if let Ok(d) = sh.geom.try_lock() {
                displays = d.clone();
                seen_gen = g;
            }
        }
        match etype {
            cgevent::EV_MOUSE_MOVED | cgevent::EV_LEFT_DRAGGED | cgevent::EV_RIGHT_DRAGGED | cgevent::EV_OTHER_DRAGGED => {
                let p = cgevent::location(ev);
                if let Some(q) = prev {
                    let d = ((p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sqrt();
                    // 画面端に張り付いたままなら 0、ワープ（大きな瞬間移動）は数えない
                    if d > 0.0 && d < 3000.0 {
                        add_um(&sh.cursor_um, &mut f_cursor, d * mm_per_pt(&displays, p) * 1000.0);
                    }
                }
                prev = Some(p);
            }
            cgevent::EV_LEFT_DOWN => {
                sh.clicks[0].fetch_add(1, Relaxed);
                // kCGMouseEventClickState: 1 = シングル、2 = ダブル、3 = トリプル
                match cgevent::integer_field(ev, cgevent::FIELD_MOUSE_CLICK_STATE) {
                    2 => sh.multi_clicks[0].fetch_add(1, Relaxed),
                    3 => sh.multi_clicks[1].fetch_add(1, Relaxed),
                    _ => 0,
                };
            }
            cgevent::EV_RIGHT_DOWN => {
                sh.clicks[1].fetch_add(1, Relaxed);
            }
            cgevent::EV_OTHER_DOWN => {
                sh.clicks[2].fetch_add(1, Relaxed);
            }
            cgevent::EV_SCROLL => {
                let dy = cgevent::integer_field(ev, cgevent::FIELD_SCROLL_POINT_DELTA_Y) as f64;
                let dx = cgevent::integer_field(ev, cgevent::FIELD_SCROLL_POINT_DELTA_X) as f64;
                let pt = (dx * dx + dy * dy).sqrt();
                if pt > 0.0 {
                    let um = pt * mm_per_pt(&displays, cgevent::location(ev)) * 1000.0;
                    if cgevent::integer_field(ev, cgevent::FIELD_SCROLL_MOMENTUM_PHASE) != 0 {
                        add_um(&sh.scroll_momentum_um, &mut f_momentum, um);
                    } else {
                        add_um(&sh.scroll_um, &mut f_scroll, um);
                    }
                }
            }
            _ => {}
        }
    })
}

fn take(a: &AtomicU64) -> f64 {
    a.swap(0, Relaxed) as f64
}

fn mod_label(m: u32) -> String {
    let mut parts = Vec::new();
    for (bit, name) in [(MOD_CTRL, "ctrl"), (MOD_OPT, "opt"), (MOD_SHIFT, "shift"), (MOD_CMD, "cmd")] {
        if m & bit != 0 {
            parts.push(name);
        }
    }
    parts.join("+")
}

// ---------------------------------------------------------------- keyboard

pub struct Keyboard {
    hub: Arc<InputHub>,
    layout: Option<String>,
}

impl Keyboard {
    pub fn new(hub: Arc<InputHub>) -> Self {
        Keyboard { hub, layout: None }
    }
}

impl Collector for Keyboard {
    fn id(&self) -> &'static str {
        "keyboard"
    }

    fn start(&mut self) -> CResult {
        let sh = &self.hub.shared;
        for k in sh.keys.iter().chain(sh.media_keys.iter()) {
            k.store(0, Relaxed);
        }
        for k in &sh.app_keys {
            k.store(0, Relaxed);
        }
        sh.keystrokes.store(0, Relaxed);
        sh.modifier_presses.store(0, Relaxed);
        self.hub.set(Feature::Keyboard, true)
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let sh = &self.hub.shared;
        rec.add("input.keystrokes", take(&sh.keystrokes));
        rec.add("input.modifier_presses", take(&sh.modifier_presses));
        for (kc, a) in sh.keys.iter().enumerate() {
            let n = a.swap(0, Relaxed);
            if n > 0 {
                rec.dim("input.key.presses", &kc.to_string(), n as f64);
            }
        }
        for (t, a) in sh.media_keys.iter().enumerate() {
            let n = a.swap(0, Relaxed);
            if n > 0
                && let Some(name) = media_key_name(t) {
                    rec.dim("input.media_key.presses", name, n as f64);
                }
        }
        let table = sh.apps.lock().map_err(|_| CollectError::Failed("apps lock".into()))?;
        for (slot, a) in sh.app_keys.iter().enumerate() {
            let n = a.swap(0, Relaxed);
            if n > 0 && slot > 0
                && let Some((id, name)) = table.ids.get(slot) {
                    rec.dim("input.app.keystrokes", id, n as f64);
                    rec.dim_label("app", id, name);
                }
        }
        drop(table);
        let layout = cgevent::keyboard_layout();
        if layout.is_some() && layout != self.layout {
            rec.event(ctx.now, "keyboard_layout", layout.clone());
            self.layout = layout;
        }
        Ok(())
    }

    fn stop(&mut self) {
        let _ = self.hub.set(Feature::Keyboard, false);
        self.layout = None;
    }
}

// ---------------------------------------------------------------- shortcuts

pub struct Shortcuts {
    hub: Arc<InputHub>,
}

impl Shortcuts {
    pub fn new(hub: Arc<InputHub>) -> Self {
        Shortcuts { hub }
    }
}

impl Collector for Shortcuts {
    fn id(&self) -> &'static str {
        "shortcuts"
    }

    fn start(&mut self) -> CResult {
        let sh = &self.hub.shared;
        for k in &sh.shortcuts {
            k.store(0, Relaxed);
        }
        for a in [&sh.copy, &sh.cut, &sh.paste] {
            a.store(0, Relaxed);
        }
        self.hub.set(Feature::Shortcuts, true)
    }

    fn minute(&mut self, _ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let sh = &self.hub.shared;
        let mut total = 0u64;
        for (i, a) in sh.shortcuts.iter().enumerate() {
            let n = a.swap(0, Relaxed);
            if n > 0 {
                total += n as u64;
                let key = format!("{}:{}", mod_label((i >> 8) as u32), i & 0xff);
                rec.dim("input.shortcut.presses", &key, n as f64);
            }
        }
        rec.add("input.shortcuts", total as f64);
        rec.add("input.copy_count", take(&sh.copy));
        rec.add("input.cut_count", take(&sh.cut));
        rec.add("input.paste_count", take(&sh.paste));
        Ok(())
    }

    fn stop(&mut self) {
        let _ = self.hub.set(Feature::Shortcuts, false);
    }
}

// ---------------------------------------------------------------- mouse

pub struct Mouse {
    hub: Arc<InputHub>,
}

impl Mouse {
    pub fn new(hub: Arc<InputHub>) -> Self {
        Mouse { hub }
    }
}

impl Collector for Mouse {
    fn id(&self) -> &'static str {
        "mouse"
    }

    fn start(&mut self) -> CResult {
        let sh = &self.hub.shared;
        for a in [&sh.cursor_um, &sh.scroll_um, &sh.scroll_momentum_um] {
            a.store(0, Relaxed);
        }
        for c in sh.clicks.iter().chain(sh.multi_clicks.iter()) {
            c.store(0, Relaxed);
        }
        self.hub.set(Feature::Mouse, true)
    }

    fn minute(&mut self, _ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let sh = &self.hub.shared;
        sh.refresh_geometry();
        rec.add("input.cursor_m", take(&sh.cursor_um) / 1e6);
        rec.add("input.scroll_m", take(&sh.scroll_um) / 1e6);
        rec.add("input.scroll_momentum_m", take(&sh.scroll_momentum_um) / 1e6);
        rec.add("input.clicks_left", take(&sh.clicks[0]));
        rec.add("input.clicks_right", take(&sh.clicks[1]));
        rec.add("input.clicks_other", take(&sh.clicks[2]));
        rec.add("input.double_clicks", take(&sh.multi_clicks[0]));
        rec.add("input.triple_clicks", take(&sh.multi_clicks[1]));
        Ok(())
    }

    fn stop(&mut self) {
        let _ = self.hub.set(Feature::Mouse, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_bits() {
        assert!(modifier_pressed(55, 0x0010_0008)); // 左 Cmd 押下
        assert!(!modifier_pressed(55, 0x0000_0100)); // 離した
        assert!(modifier_pressed(57, 0)); // Caps Lock
        assert!(!modifier_pressed(0, 0xffff_ffff)); // 修飾キー以外
    }

    #[test]
    fn mod_labels_and_slots() {
        assert_eq!(mod_label(MOD_CMD | MOD_SHIFT), "shift+cmd");
        assert_eq!(((MOD_CMD | MOD_SHIFT | MOD_OPT | MOD_CTRL) as usize) << 8 | (KEY_SLOTS - 1), SHORTCUT_SLOTS - 1);
    }

    #[test]
    fn media_keys() {
        // 音量を上げる: 押した → 数える
        assert_eq!(media_key_down(8, 0x0000_0a00), Some(0));
        // 明るさを下げる
        assert_eq!(media_key_down(8, 0x0003_0a00), Some(3));
        assert_eq!(media_key_name(3), Some("brightness_down"));
        // 離した・リピートは数えない
        assert_eq!(media_key_down(8, 0x0000_0b00), None);
        assert_eq!(media_key_down(8, 0x0000_0a01), None);
        // Caps Lock は flagsChanged で数えているので数えない
        assert_eq!(media_key_down(8, 0x0004_0a00), None);
        // マウスのボタン（subtype 7）や範囲外の種類は数えない
        assert_eq!(media_key_down(7, 0x0000_0a00), None);
        assert_eq!(media_key_down(8, 0x0063_0a00), None);
        assert_eq!(decode_aux_key(8, 0x0010_0b01), Some((16, false, true)));
    }

    #[test]
    fn reposted_special_keys_are_not_counted() {
        // 物理キーからの音声入力キーは数え、Siri.app が出し直した分（src=0）は数えない
        assert!(counts_key_down(176, cgevent::SOURCE_STATE_HID));
        assert!(!counts_key_down(176, 0));
        // 通常のキーは今までどおり出どころを問わない
        assert!(counts_key_down(0, 0));
        assert!(counts_key_down(122, -1));
    }

    #[test]
    fn fractional_micrometers_carry_over() {
        let a = AtomicU64::new(0);
        let mut f = 0.0;
        for _ in 0..10 {
            add_um(&a, &mut f, 0.3);
        }
        assert_eq!(a.load(Relaxed), 2);
        assert!((f - 1.0).abs() < 1e-9);
    }

    #[test]
    fn app_table() {
        let mut t = AppTable::default();
        assert_eq!(t.intern("com.a", "A"), 1);
        assert_eq!(t.intern("com.b", "B"), 2);
        assert_eq!(t.intern("com.a", "A"), 1);
        assert_eq!(t.ids[0].0, "(unknown)");
    }
}
