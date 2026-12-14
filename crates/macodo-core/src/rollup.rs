//! ロールアップ（1m → 1h, 1m → 1d, dim_1h → dim_1d）と保持期間。
//!
//! 集計ルール（`registry::Kind`）:
//! - counter: 合計
//! - gauge:   value = Σ(value·cov)/Σcov（時間加重平均）, min = 最小, max = 最大, cov = Σcov
//!
//! 冪等: 対象範囲を一度消してから作り直す。`dirty_from` を渡すと、その時刻を含む
//! 時間・日も作り直す（スリープ時間の後付け加算などで過去の 1 分行が変わったとき用）。

use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::config::Retention;
use crate::timeutil::{hour_floor, local_day_start, next_local_day_start};

#[derive(Debug, Default, PartialEq)]
pub struct RollupReport {
    pub hours_rolled_until: Option<i64>,
    pub days_rolled: usize,
}

const AGG_COLUMNS: &str = "
    CASE WHEN m.kind = 'gauge' THEN SUM(s.value * s.cov) / SUM(s.cov) ELSE SUM(s.value) END,
    MIN(s.min), MAX(s.max), SUM(s.cov)";

pub fn get_state(conn: &Connection, level: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT done_until FROM rollup_state WHERE level = ?1", [level], |r| r.get(0))
        .optional()?)
}

fn set_state(conn: &Connection, level: &str, until: i64) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO rollup_state (level, done_until) VALUES (?1, ?2)", params![level, until])?;
    Ok(())
}

fn min_ts(conn: &Connection, table: &str) -> Result<Option<i64>> {
    Ok(conn.query_row(&format!("SELECT MIN(ts) FROM {table}"), [], |r| r.get(0))?)
}

/// `complete_before` より前の 1 分データは全部書き込み済み、という前提で集約する。
pub fn rollup(conn: &Connection, complete_before: i64, dirty_from: Option<i64>) -> Result<RollupReport> {
    let tx = conn.unchecked_transaction()?;
    let mut report = RollupReport::default();
    // 1 分データが既に消えている範囲は作り直さない（作り直すと上位の集計を失う）
    let dirty_from = match (dirty_from, min_ts(&tx, "sample_1m")?) {
        (Some(df), Some(lo)) => Some(df.max(lo)),
        (Some(_), None) => None,
        (None, _) => None,
    };

    // ---- 1 時間
    let end_h = hour_floor(complete_before);
    let done_h = get_state(&tx, "1h")?;
    let mut start_h = match done_h {
        Some(d) => d,
        None => min_ts(&tx, "sample_1m")?.map(hour_floor).unwrap_or(end_h),
    };
    if let Some(df) = dirty_from {
        start_h = start_h.min(hour_floor(df));
    }
    if end_h > start_h {
        tx.execute("DELETE FROM sample_1h WHERE ts >= ?1 AND ts < ?2", params![start_h, end_h])?;
        tx.execute(
            &format!(
                "INSERT INTO sample_1h (ts, device_id, metric_id, value, min, max, cov)
                 SELECT (s.ts / 3600) * 3600 AS h, s.device_id, s.metric_id, {AGG_COLUMNS}
                 FROM sample_1m s JOIN metric m ON m.id = s.metric_id
                 WHERE s.ts >= ?1 AND s.ts < ?2
                 GROUP BY h, s.device_id, s.metric_id"
            ),
            params![start_h, end_h],
        )?;
        if done_h.is_none_or(|d| end_h > d) {
            set_state(&tx, "1h", end_h)?;
        }
        report.hours_rolled_until = Some(end_h);
    }

    // ---- 1 日（ローカル日）
    let done_d = get_state(&tx, "1d")?;
    let first = match done_d {
        Some(d) => Some(d),
        None => min_ts(&tx, "sample_1m")?.map(local_day_start),
    };
    if let Some(mut day) = first {
        if let Some(df) = dirty_from {
            day = day.min(local_day_start(df));
        }
        loop {
            let next = next_local_day_start(day);
            if next > complete_before {
                break;
            }
            tx.execute("DELETE FROM sample_1d WHERE ts = ?1", [day])?;
            tx.execute(
                &format!(
                    "INSERT INTO sample_1d (ts, device_id, metric_id, value, min, max, cov)
                     SELECT ?1, s.device_id, s.metric_id, {AGG_COLUMNS}
                     FROM sample_1m s JOIN metric m ON m.id = s.metric_id
                     WHERE s.ts >= ?1 AND s.ts < ?2
                     GROUP BY s.device_id, s.metric_id"
                ),
                params![day, next],
            )?;
            tx.execute("DELETE FROM dim_1d WHERE ts = ?1", [day])?;
            tx.execute(
                "INSERT INTO dim_1d (ts, device_id, metric_id, dim_id, value)
                 SELECT ?1, device_id, metric_id, dim_id, SUM(value)
                 FROM dim_1h WHERE ts >= ?1 AND ts < ?2
                 GROUP BY device_id, metric_id, dim_id",
                params![day, next],
            )?;
            if done_d.is_none_or(|d| next > d) {
                set_state(&tx, "1d", next)?;
            }
            report.days_rolled += 1;
            day = next;
        }
    }

    tx.commit()?;
    Ok(report)
}

/// 保持期間を過ぎた細粒度データを消す。まだ上位に集約されていないデータは消さない。
/// 戻り値は削除した行数。空きページが多ければ incremental_vacuum する。
pub fn retain(conn: &Connection, now: i64, r: &Retention) -> Result<usize> {
    let done_h = get_state(conn, "1h")?.unwrap_or(i64::MIN);
    let done_d = get_state(conn, "1d")?.unwrap_or(i64::MIN);
    // 境界はローカル日の 0 時に揃える（途中の時間・日を半端に消さない）
    let cut_1m = local_day_start(now - r.minute_days as i64 * 86_400).min(done_h).min(done_d);
    let cut_1h = local_day_start(now - r.hour_days as i64 * 86_400).min(done_d);
    let tx = conn.unchecked_transaction()?;
    let mut n = tx.execute("DELETE FROM sample_1m WHERE ts < ?1", [cut_1m])?;
    n += tx.execute("DELETE FROM sample_1h WHERE ts < ?1", [cut_1h])?;
    n += tx.execute("DELETE FROM dim_1h WHERE ts < ?1", [cut_1h])?;
    tx.commit()?;
    let free: i64 = conn.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
    if free > 256 {
        conn.execute_batch(&format!("PRAGMA incremental_vacuum({free});"))?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{MinuteBucket, Recorder};
    use crate::store::{DeviceInfo, FlushBatch, Store};

    fn store() -> Store {
        Store::with_connection(
            crate::db::open_memory().unwrap(),
            &DeviceInfo { hw_uuid: "T".into(), model: "M".into() },
            0,
        )
        .unwrap()
    }

    /// day0 のローカル 0 時から `minutes` 分ぶん、毎分 rx=1, gauge=分番号 を書く
    fn fill(s: &mut Store, day0: i64, minutes: i64) {
        let mut buckets: Vec<MinuteBucket> = Vec::new();
        for i in 0..minutes {
            let mut r = Recorder::new(day0 + i * 60);
            r.add("net.rx_bytes", 1.0);
            r.gauge("storage.free_bytes", i as f64, 60.0);
            buckets.push(r.take_minute(0));
        }
        s.flush(&FlushBatch { now: day0, minutes: &buckets, ..Default::default() }).unwrap();
    }

    fn q(s: &Store, sql: &str) -> f64 {
        s.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn hourly_and_daily_rollups() {
        let mut s = store();
        let day0 = local_day_start(1_796_565_589);
        let day1 = next_local_day_start(day0);
        let mins = (day1 - day0) / 60;
        fill(&mut s, day0, mins + 90); // 1 日 + 90 分
        let rep = s.rollup(day1 + 90 * 60, None).unwrap();
        assert_eq!(rep.days_rolled, 1);

        // 1h: カウンタは 60、ゲージは平均
        let first_h = hour_floor(day0);
        assert_eq!(q(&s, &format!("SELECT value FROM v_sample_1h WHERE key='net.rx_bytes' AND ts={first_h}")), 60.0);
        // 1d: カウンタは 1 日の分数
        assert_eq!(q(&s, &format!("SELECT value FROM v_sample_1d WHERE key='net.rx_bytes' AND ts={day0}")), mins as f64);
        let avg = q(&s, &format!("SELECT value FROM v_sample_1d WHERE key='storage.free_bytes' AND ts={day0}"));
        assert_eq!(avg, (mins - 1) as f64 / 2.0);
        assert_eq!(q(&s, &format!("SELECT max FROM v_sample_1d WHERE key='storage.free_bytes' AND ts={day0}")), (mins - 1) as f64);

        // 生涯累計 = 1d(1 日分) + 1m(残り 90 分)
        assert_eq!(q(&s, "SELECT value FROM v_lifetime_counter WHERE key='net.rx_bytes'"), (mins + 90) as f64);

        // 冪等
        s.rollup(day1 + 90 * 60, None).unwrap();
        assert_eq!(q(&s, "SELECT value FROM v_lifetime_counter WHERE key='net.rx_bytes'"), (mins + 90) as f64);
        assert_eq!(q(&s, "SELECT COUNT(*) FROM sample_1d"), 2.0);
    }

    #[test]
    fn dirty_from_recomputes_past_hours() {
        let mut s = store();
        let t0 = hour_floor(1_796_565_589);
        fill(&mut s, t0, 180);
        s.rollup(t0 + 180 * 60, None).unwrap();
        // 過去の分にスリープ時間を後付け
        let mut r = Recorder::new(t0 + 180 * 60);
        r.spread("system.sleep_s", (t0 + 30 * 60) as f64, (t0 + 90 * 60) as f64, 3600.0);
        let bf = r.backfill.clone();
        let batch = FlushBatch { now: 0, backfill: &bf, ..Default::default() };
        let from = batch.earliest_ts();
        s.flush(&batch).unwrap();
        s.rollup(t0 + 180 * 60, from).unwrap();
        let total = q(&s, "SELECT SUM(value) FROM v_sample_1h WHERE key='system.sleep_s'");
        assert!((total - 3600.0).abs() < 1e-6, "total={total}");
    }

    #[test]
    fn retention_never_drops_unrolled_data() {
        let mut s = store();
        let t0 = hour_floor(1_700_000_000);
        fill(&mut s, t0, 10);
        // ロールアップ前に保持期間を大きく過ぎても、消してはいけない
        let n = s.retain(t0 + 400 * 86_400, &Retention::default()).unwrap();
        assert_eq!(n, 0);
        s.rollup(next_local_day_start(t0) + 3600, None).unwrap();
        let n = s.retain(t0 + 400 * 86_400, &Retention::default()).unwrap();
        assert!(n > 0);
        // 日次は残り、生涯累計は変わらない
        assert_eq!(q(&s, "SELECT value FROM v_lifetime_counter WHERE key='net.rx_bytes'"), 10.0);
    }
}
