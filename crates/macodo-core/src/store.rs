//! 書き込み側（デーモン専用）。1 回の `flush` = 1 トランザクション。

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::collections::HashMap;
use std::path::Path;

use crate::counter::Baseline;
use crate::record::{Backfill, DimBucket, Event, MinuteBucket, SensorAgg};
use crate::registry::{self, Kind};
use crate::{Error, Result, db, rollup};

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub hw_uuid: String,
    pub model: String,
}

#[derive(Clone, Debug)]
pub struct BootInfo {
    pub uuid: String,
    pub boot_ts: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollectorStatus {
    pub collector: String,
    pub enabled: bool,
    /// ok | disabled | unavailable | permission | error | crashed
    pub state: String,
    pub detail: Option<String>,
    pub last_error_ts: Option<i64>,
    pub last_error: Option<String>,
    pub error_count: i64,
}

#[derive(Default)]
pub struct FlushBatch<'a> {
    pub now: i64,
    pub minutes: &'a [MinuteBucket],
    pub backfill: &'a [Backfill],
    pub dims: &'a [DimBucket],
    pub events: &'a [Event],
    pub sensors: &'a [((&'static str, String), SensorAgg)],
    pub baselines: &'a [(String, Baseline)],
    pub baselines_removed: &'a [String],
    pub statuses: &'a [CollectorStatus],
    pub boot: Option<&'a BootInfo>,
    pub kv: &'a [(&'a str, String)],
}

impl FlushBatch<'_> {
    /// このバッチで書く時系列データのうち最も古い ts（ロールアップの再計算範囲に使う）。
    pub fn earliest_ts(&self) -> Option<i64> {
        // センサー表は時系列ではないのでロールアップに関係しない
        let a = self.minutes.iter().map(|m| m.ts);
        let b = self.backfill.iter().map(|b| b.ts);
        let c = self.dims.iter().filter(|d| !d.is_empty()).map(|d| d.hour_ts);
        a.chain(b).chain(c).min()
    }
}

pub struct Store {
    conn: Connection,
    device_id: i64,
    metric_ids: HashMap<&'static str, i64>,
    /// (dim kind, dim key) -> (id, label)
    dim_ids: HashMap<(String, String), (i64, Option<String>)>,
    /// collector -> (coverage row id, end_ts)
    coverage_open: HashMap<String, (i64, i64)>,
}

impl Store {
    pub fn open(path: &Path, device: &DeviceInfo, now: i64) -> Result<Store> {
        Store::with_connection(db::open_rw(path)?, device, now)
    }

    pub fn with_connection(conn: Connection, device: &DeviceInfo, now: i64) -> Result<Store> {
        sync_registry(&conn)?;
        let device_id = ensure_device(&conn, device, now)?;
        let mut metric_ids = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT id FROM metric WHERE key = ?1")?;
            for m in registry::METRICS {
                let id: i64 = stmt.query_row([m.key], |r| r.get(0))?;
                metric_ids.insert(m.key, id);
            }
        }
        let mut store = Store {
            conn,
            device_id,
            metric_ids,
            dim_ids: HashMap::new(),
            coverage_open: HashMap::new(),
        };
        store.reload_coverage()?;
        Ok(store)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn device_id(&self) -> i64 {
        self.device_id
    }

    fn reload_coverage(&mut self) -> Result<()> {
        self.coverage_open.clear();
        let mut stmt = self.conn.prepare(
            "SELECT c.collector, c.id, c.end_ts FROM coverage c
             WHERE c.device_id = ?1
               AND c.id = (SELECT MAX(id) FROM coverage WHERE device_id = ?1 AND collector = c.collector)",
        )?;
        let rows = stmt.query_map([self.device_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        for row in rows {
            let (c, id, end) = row?;
            self.coverage_open.insert(c, (id, end));
        }
        Ok(())
    }

    pub fn load_baselines(&self) -> Result<Vec<(String, Baseline)>> {
        let mut stmt = self.conn.prepare("SELECT key, boot_uuid, raw, ts FROM counter_state")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Baseline { boot: r.get(1)?, raw: r.get::<_, i64>(2)?.max(0) as u64, ts: r.get(3)? },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn boot_known(&self, uuid: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM boot_session WHERE boot_uuid = ?1", [uuid], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn flush(&mut self, b: &FlushBatch) -> Result<()> {
        let result = self.flush_inner(b);
        if result.is_err() {
            // ロールバックされたので、メモリ上のキャッシュを DB に合わせ直す
            self.dim_ids.clear();
            let _ = self.reload_coverage();
        }
        result
    }

    fn flush_inner(&mut self, b: &FlushBatch) -> Result<()> {
        let Store { conn, device_id, metric_ids, dim_ids, coverage_open } = self;
        let dev = *device_id;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut ins_counter = tx.prepare_cached(
                "INSERT INTO sample_1m (ts, device_id, metric_id, value) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (ts, device_id, metric_id) DO UPDATE SET value = value + excluded.value",
            )?;
            let mut ins_gauge = tx.prepare_cached(
                "INSERT INTO sample_1m (ts, device_id, metric_id, value, min, max, cov)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (ts, device_id, metric_id) DO UPDATE SET
                    value = (value * cov + excluded.value * excluded.cov) / (cov + excluded.cov),
                    min = MIN(min, excluded.min),
                    max = MAX(max, excluded.max),
                    cov = cov + excluded.cov",
            )?;
            let mid = |key: &str| -> Result<i64> {
                metric_ids
                    .get(key)
                    .copied()
                    .ok_or_else(|| Error::Invalid(format!("unregistered metric {key}")))
            };

            for m in b.minutes {
                for (key, v) in &m.counters {
                    ins_counter.execute(params![m.ts, dev, mid(key)?, v])?;
                }
                for (key, g) in &m.gauges {
                    if g.weight > 0.0 {
                        ins_gauge.execute(params![m.ts, dev, mid(key)?, g.mean(), g.min, g.max, g.weight])?;
                    }
                }
                for (collector, bridge) in &m.covered {
                    let end = m.ts + 60;
                    match coverage_open.get(*collector).copied() {
                        Some((id, open_end)) if open_end >= m.ts || *bridge => {
                            if end > open_end {
                                tx.execute("UPDATE coverage SET end_ts = ?1 WHERE id = ?2", params![end, id])?;
                                coverage_open.insert(collector.to_string(), (id, end));
                            }
                        }
                        _ => {
                            tx.execute(
                                "INSERT INTO coverage (device_id, collector, start_ts, end_ts) VALUES (?1, ?2, ?3, ?4)",
                                params![dev, collector, m.ts, end],
                            )?;
                            coverage_open.insert(collector.to_string(), (tx.last_insert_rowid(), end));
                        }
                    }
                }
            }

            for bf in b.backfill {
                ins_counter.execute(params![bf.ts, dev, mid(bf.metric)?, bf.value])?;
            }

            let mut ins_dim = tx.prepare_cached(
                "INSERT INTO dim_1h (ts, device_id, metric_id, dim_id, value) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (ts, device_id, metric_id, dim_id) DO UPDATE SET value = value + excluded.value",
            )?;
            for d in b.dims {
                for ((kind, key), label) in &d.labels {
                    dim_id(&tx, dim_ids, kind, key, Some(label))?;
                }
                for ((metric, key), v) in &d.values {
                    let kind = registry::metric(metric)
                        .and_then(|m| m.dim)
                        .ok_or_else(|| Error::Invalid(format!("{metric} is not a dimensional metric")))?;
                    let id = dim_id(&tx, dim_ids, kind, key, None)?;
                    ins_dim.execute(params![d.hour_ts, dev, mid(metric)?, id, v])?;
                }
            }

            let mut ins_event =
                tx.prepare_cached("INSERT INTO event (ts, device_id, kind, detail) VALUES (?1, ?2, ?3, ?4)")?;
            for e in b.events {
                ins_event.execute(params![e.ts, dev, e.kind, e.detail])?;
            }

            let mut up_sensor = tx.prepare_cached(
                "INSERT INTO sensor (device_id, kind, key, grp, last, last_ts, max, max_ts, min, min_ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?8, ?6)
                 ON CONFLICT (device_id, kind, key) DO UPDATE SET
                    grp = excluded.grp, last = excluded.last, last_ts = excluded.last_ts,
                    max_ts = CASE WHEN excluded.max > max THEN excluded.max_ts ELSE max_ts END,
                    max = MAX(max, excluded.max),
                    min_ts = CASE WHEN excluded.min < min THEN excluded.min_ts ELSE min_ts END,
                    min = MIN(min, excluded.min)",
            )?;
            for ((kind, key), s) in b.sensors {
                up_sensor.execute(params![dev, kind, key, s.group, s.last, s.ts, s.max, s.min])?;
            }

            let mut up_base = tx.prepare_cached(
                "INSERT INTO counter_state (key, boot_uuid, raw, ts) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (key) DO UPDATE SET boot_uuid = excluded.boot_uuid, raw = excluded.raw, ts = excluded.ts",
            )?;
            for (key, base) in b.baselines {
                up_base.execute(params![key, base.boot, base.raw.min(i64::MAX as u64) as i64, base.ts])?;
            }
            for key in b.baselines_removed {
                tx.execute("DELETE FROM counter_state WHERE key = ?1", [key])?;
            }

            for s in b.statuses {
                tx.execute(
                    "INSERT OR REPLACE INTO collector_status
                     (collector, enabled, state, detail, last_error_ts, last_error, error_count, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        s.collector,
                        s.enabled,
                        s.state,
                        s.detail,
                        s.last_error_ts,
                        s.last_error,
                        s.error_count,
                        b.now
                    ],
                )?;
            }

            if let Some(boot) = b.boot {
                tx.execute(
                    "INSERT INTO boot_session (boot_uuid, device_id, boot_ts, last_seen) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (boot_uuid) DO UPDATE SET last_seen = MAX(last_seen, excluded.last_seen)",
                    params![boot.uuid, dev, boot.boot_ts, b.now],
                )?;
            }

            for (k, v) in b.kv {
                tx.execute("INSERT OR REPLACE INTO kv (key, value) VALUES (?1, ?2)", params![k, v])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// ロールアップ（必要なら保持期間の削除も）。
    pub fn rollup(&self, complete_before: i64, dirty_from: Option<i64>) -> Result<rollup::RollupReport> {
        rollup::rollup(&self.conn, complete_before, dirty_from)
    }

    pub fn retain(&self, now: i64, retention: &crate::config::Retention) -> Result<usize> {
        rollup::retain(&self.conn, now, retention)
    }
}

fn dim_id(
    tx: &Connection,
    cache: &mut HashMap<(String, String), (i64, Option<String>)>,
    kind: &str,
    key: &str,
    label: Option<&String>,
) -> Result<i64> {
    let ck = (kind.to_string(), key.to_string());
    if let Some((id, cached_label)) = cache.get(&ck)
        && (label.is_none() || label == cached_label.as_ref()) {
            return Ok(*id);
        }
    tx.execute(
        "INSERT INTO dim (kind, key, label) VALUES (?1, ?2, ?3)
         ON CONFLICT (kind, key) DO UPDATE SET label = COALESCE(excluded.label, dim.label)",
        params![kind, key, label],
    )?;
    let (id, stored): (i64, Option<String>) =
        tx.query_row("SELECT id, label FROM dim WHERE kind = ?1 AND key = ?2", params![kind, key], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    cache.insert(ck, (id, stored));
    Ok(id)
}

fn sync_registry(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for (i, c) in registry::COLLECTORS.iter().enumerate() {
        tx.execute(
            "INSERT INTO collector (id, title, description, permission, toggleable, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET title = excluded.title, description = excluded.description,
                permission = excluded.permission, toggleable = excluded.toggleable, sort_order = excluded.sort_order",
            params![c.id, c.title, c.description, c.permission, c.toggleable, i as i64],
        )?;
    }
    for m in registry::METRICS {
        let existing: Option<String> = tx
            .query_row("SELECT kind FROM metric WHERE key = ?1", [m.key], |r| r.get(0))
            .optional()?;
        if let Some(k) = existing
            && Kind::parse(&k) != Some(m.kind) {
                return Err(Error::Invalid(format!(
                    "metric {} は既に {k} として記録されています。種類を変えるなら新しい key を追加してください",
                    m.key
                )));
            }
        tx.execute(
            "INSERT INTO metric (key, collector, kind, unit, dim_kind) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (key) DO UPDATE SET collector = excluded.collector, unit = excluded.unit,
                dim_kind = excluded.dim_kind",
            params![m.key, m.collector, m.kind.as_str(), m.unit, m.dim],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn ensure_device(conn: &Connection, d: &DeviceInfo, now: i64) -> Result<i64> {
    conn.execute(
        "INSERT INTO device (hw_uuid, model, first_seen) VALUES (?1, ?2, ?3)
         ON CONFLICT (hw_uuid) DO UPDATE SET model = excluded.model",
        params![d.hw_uuid, d.model, now],
    )?;
    Ok(conn.query_row("SELECT id FROM device WHERE hw_uuid = ?1", [&d.hw_uuid], |r| r.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Recorder;

    pub(crate) fn test_store() -> Store {
        let conn = db::open_memory().unwrap();
        Store::with_connection(conn, &DeviceInfo { hw_uuid: "TEST-UUID".into(), model: "Test1,1".into() }, 0)
            .unwrap()
    }

    #[test]
    fn counters_merge_on_same_minute() {
        let mut s = test_store();
        let mut r = Recorder::new(120);
        r.add("net.rx_bytes", 100.0);
        let m1 = r.take_minute(120);
        r.add("net.rx_bytes", 50.0);
        let m2 = r.take_minute(180);
        s.flush(&FlushBatch { now: 130, minutes: &[m1], ..Default::default() }).unwrap();
        s.flush(&FlushBatch { now: 170, minutes: &[m2], ..Default::default() }).unwrap();
        let v: f64 = s
            .conn()
            .query_row("SELECT value FROM v_sample_1m WHERE key = 'net.rx_bytes' AND ts = 120", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 150.0);
    }

    #[test]
    fn gauges_merge_time_weighted() {
        let mut s = test_store();
        let mut r = Recorder::new(60);
        r.gauge("storage.free_bytes", 10.0, 20.0);
        let a = r.take_minute(60);
        r.gauge("storage.free_bytes", 40.0, 40.0);
        let b = r.take_minute(120);
        s.flush(&FlushBatch { now: 70, minutes: &[a], ..Default::default() }).unwrap();
        s.flush(&FlushBatch { now: 110, minutes: &[b], ..Default::default() }).unwrap();
        let (v, mn, mx, cov): (f64, f64, f64, f64) = s
            .conn()
            .query_row(
                "SELECT value, min, max, cov FROM v_sample_1m WHERE key = 'storage.free_bytes' AND ts = 60",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!((v, mn, mx, cov), (30.0, 10.0, 40.0, 60.0));
    }

    #[test]
    fn coverage_extends_and_bridges() {
        let mut s = test_store();
        let mk = |ts: i64, bridge: bool| {
            let mut m = MinuteBucket::new(ts);
            m.covered.insert("network", bridge);
            m
        };
        s.flush(&FlushBatch { now: 0, minutes: &[mk(0, false), mk(60, true)], ..Default::default() }).unwrap();
        // スリープで 10 分飛んだが、プロセスは生きていた → bridge
        s.flush(&FlushBatch { now: 0, minutes: &[mk(720, true)], ..Default::default() }).unwrap();
        // デーモンが止まっていた → 新しい区間
        s.flush(&FlushBatch { now: 0, minutes: &[mk(3600, false)], ..Default::default() }).unwrap();
        let mut stmt = s.conn().prepare("SELECT start_ts, end_ts FROM coverage ORDER BY id").unwrap();
        let rows: Vec<(i64, i64)> =
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(rows, vec![(0, 780), (3600, 3660)]);
    }

    #[test]
    fn baselines_persist_atomically() {
        let mut s = test_store();
        let base = vec![("network:en0:rx".to_string(), Baseline { boot: "A".into(), raw: 42, ts: 1 })];
        s.flush(&FlushBatch { now: 1, baselines: &base, ..Default::default() }).unwrap();
        assert_eq!(s.load_baselines().unwrap(), base);
        s.flush(&FlushBatch { now: 2, baselines_removed: &["network:en0:rx".to_string()], ..Default::default() })
            .unwrap();
        assert!(s.load_baselines().unwrap().is_empty());
    }

    #[test]
    fn dims_and_labels() {
        let mut s = test_store();
        let mut r = Recorder::new(3600);
        r.dim("net.if.rx_bytes", "en0", 10.0);
        r.dim("net.if.rx_bytes", "en0", 5.0);
        r.dim_label("netif", "en0", "Wi-Fi");
        let d = r.take_dims(7200);
        s.flush(&FlushBatch { now: 0, dims: std::slice::from_ref(&d), ..Default::default() }).unwrap();
        s.flush(&FlushBatch { now: 0, dims: &[d], ..Default::default() }).unwrap();
        let (v, label): (f64, String) = s
            .conn()
            .query_row("SELECT value, dim_label FROM v_dim_1h WHERE dim_key = 'en0'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((v, label.as_str()), (30.0, "Wi-Fi"));
    }

    #[test]
    fn sensors_keep_lifetime_extremes() {
        let mut s = test_store();
        let mut r = Recorder::new(0);
        r.sensor("temp", "Tp0Q", "cpu_p", 70.0, 10);
        r.sensor("temp", "Tp0Q", "cpu_p", 90.0, 20);
        let a: Vec<_> = std::mem::take(&mut r.sensors).into_iter().collect();
        s.flush(&FlushBatch { now: 20, sensors: &a, ..Default::default() }).unwrap();
        r.sensor("temp", "Tp0Q", "cpu_p", 60.0, 80);
        let b: Vec<_> = std::mem::take(&mut r.sensors).into_iter().collect();
        s.flush(&FlushBatch { now: 80, sensors: &b, ..Default::default() }).unwrap();
        let row: (f64, f64, i64, f64, i64) = s
            .conn()
            .query_row("SELECT last, max, max_ts, min, min_ts FROM sensor WHERE key = 'Tp0Q'", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap();
        assert_eq!(row, (60.0, 90.0, 20, 60.0, 80));
    }

    #[test]
    fn refuses_kind_change() {
        let conn = db::open_memory().unwrap();
        conn.execute(
            "INSERT INTO metric (key, collector, kind, unit) VALUES ('net.rx_bytes', 'network', 'gauge', 'bytes')",
            [],
        )
        .unwrap();
        let r = Store::with_connection(conn, &DeviceInfo { hw_uuid: "X".into(), model: "M".into() }, 0);
        assert!(r.is_err());
    }
}
