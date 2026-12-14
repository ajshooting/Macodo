//! 単調時計。
//!
//! - `awake()`  = mach_absolute_time:   スリープ中は**止まる**
//! - `total()`  = mach_continuous_time: スリープ中も進む
//!
//! 2 回の観測の間で `Δtotal - Δawake` がそのままスリープしていた秒数になる。
//! 「経過時間が間隔の 3 倍を超えたら捨てる」のような推測に頼らずに、スリープ区間を正確に除ける。

#[repr(C)]
#[derive(Default)]
struct TimebaseInfo {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    fn mach_continuous_time() -> u64;
    fn mach_timebase_info(info: *mut TimebaseInfo) -> i32;
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    ns_per_tick: f64,
}

impl Clock {
    pub fn new() -> Clock {
        let mut tb = TimebaseInfo::default();
        unsafe {
            mach_timebase_info(&mut tb);
        }
        let ns_per_tick = if tb.denom == 0 { 1.0 } else { tb.numer as f64 / tb.denom as f64 };
        Clock { ns_per_tick }
    }

    /// 起動からの起きていた秒数。
    pub fn awake(&self) -> f64 {
        unsafe { mach_absolute_time() as f64 * self.ns_per_tick / 1e9 }
    }

    /// 起動からの経過秒数（スリープ込み）。
    pub fn total(&self) -> f64 {
        unsafe { mach_continuous_time() as f64 * self.ns_per_tick / 1e9 }
    }
}
