//! 時刻ユーティリティ。
//!
//! - DB の `ts` はすべて UNIX 秒（UTC）。1分・1時間バケットは UTC で切る。
//! - 日次バケットの境界は「ロールアップ実行時のシステムのタイムゾーン」でのローカル深夜 0 時。
//!   日次ロールアップはその日が終わった直後に走るので、実質的には記録時のタイムゾーンになる。

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn minute_floor(ts: i64) -> i64 {
    ts.div_euclid(60) * 60
}

pub fn hour_floor(ts: i64) -> i64 {
    ts.div_euclid(3600) * 3600
}

fn local_tm(ts: i64) -> libc::tm {
    let t: libc::time_t = ts as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&t, &mut tm);
    }
    tm
}

/// `ts` を含むローカル日の 0:00 の UNIX 秒。
pub fn local_day_start(ts: i64) -> i64 {
    let mut tm = local_tm(ts);
    tm.tm_hour = 0;
    tm.tm_min = 0;
    tm.tm_sec = 0;
    tm.tm_isdst = -1;
    unsafe { libc::mktime(&mut tm) as i64 }
}

/// `ts` を含むローカル日の翌日 0:00 の UNIX 秒（DST があっても正しく 23/25 時間になる）。
pub fn next_local_day_start(ts: i64) -> i64 {
    let mut tm = local_tm(ts);
    tm.tm_mday += 1;
    tm.tm_hour = 0;
    tm.tm_min = 0;
    tm.tm_sec = 0;
    tm.tm_isdst = -1;
    unsafe { libc::mktime(&mut tm) as i64 }
}

/// "YYYY-MM-DD" をローカル日の 0:00 として解釈する。
pub fn parse_local_date(s: &str) -> Option<i64> {
    let mut it = s.trim().split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: i32 = it.next()?.parse().ok()?;
    let d: i32 = it.next()?.parse().ok()?;
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = y - 1900;
    tm.tm_mon = m - 1;
    tm.tm_mday = d;
    tm.tm_isdst = -1;
    let t = unsafe { libc::mktime(&mut tm) };
    if t == -1 { None } else { Some(t as i64) }
}

/// ローカル時刻の "YYYY-MM-DD HH:MM:SS"。
pub fn format_local(ts: i64) -> String {
    let tm = local_tm(ts);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floors() {
        assert_eq!(minute_floor(125), 120);
        assert_eq!(minute_floor(-1), -60);
        assert_eq!(hour_floor(7199), 3600);
    }

    #[test]
    fn local_day_bounds_contain_ts() {
        for ts in [0_i64, 1_700_000_000, 1_796_565_589, 1_811_000_000] {
            let a = local_day_start(ts);
            let b = next_local_day_start(ts);
            assert!(a <= ts && ts < b, "ts={ts} a={a} b={b}");
            let len = b - a;
            assert!([82_800, 86_400, 90_000].contains(&len), "day length {len}");
            assert_eq!(local_day_start(b), b);
        }
    }

    #[test]
    fn parse_date_roundtrip() {
        let t = parse_local_date("2026-12-14").unwrap();
        assert_eq!(local_day_start(t), t);
        assert!(format_local(t).starts_with("2026-12-14 00:00:00"));
        assert!(parse_local_date("2026-13-01").is_none());
        assert!(parse_local_date("nope").is_none());
    }
}
