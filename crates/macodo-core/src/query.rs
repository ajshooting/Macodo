//! 読み取りクエリ（CLI・アプリ共通の参照実装）。
//! アプリ（Swift）は同じ SQL / ビューを直接使う。ここのクエリを変えたら `docs/DATA.md` も更新すること。

use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;

#[derive(Clone, Debug, PartialEq)]
pub struct Total {
    pub key: String,
    pub collector: String,
    pub unit: String,
    pub value: f64,
}

/// 生涯累計（カウンタのみ）。
pub fn lifetime_counters(conn: &Connection) -> Result<Vec<Total>> {
    let mut stmt = conn.prepare("SELECT key, collector, unit, value FROM v_lifetime_counter ORDER BY key")?;
    let rows = stmt.query_map([], |r| {
        Ok(Total { key: r.get(0)?, collector: r.get(1)?, unit: r.get(2)?, value: r.get(3)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// [from, to) のカウンタ合計（1 分データから。今日の集計などに使う）。
pub fn counters_between(conn: &Connection, from: i64, to: i64) -> Result<Vec<Total>> {
    let mut stmt = conn.prepare(
        "SELECT key, collector, unit, SUM(value) FROM v_sample_1m
         WHERE kind = 'counter' AND ts >= ?1 AND ts < ?2 GROUP BY key ORDER BY key",
    )?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok(Total { key: r.get(0)?, collector: r.get(1)?, unit: r.get(2)?, value: r.get(3)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Latest {
    pub key: String,
    pub unit: String,
    pub value: f64,
    pub ts: i64,
}

/// 各ゲージの最新値（直近 2 時間の 1 分データから）。
pub fn latest_gauges(conn: &Connection) -> Result<Vec<Latest>> {
    let mut stmt = conn.prepare(
        "SELECT key, unit, value, ts FROM v_sample_1m
         WHERE kind = 'gauge' AND ts >= (SELECT MAX(ts) FROM sample_1m) - 7200
         ORDER BY key, ts",
    )?;
    let rows = stmt.query_map([], |r| Ok(Latest { key: r.get(0)?, unit: r.get(1)?, value: r.get(2)?, ts: r.get(3)? }))?;
    let mut out: Vec<Latest> = Vec::new();
    for row in rows {
        let row = row?;
        match out.last_mut() {
            Some(last) if last.key == row.key => *last = row,
            _ => out.push(row),
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct CollectorRow {
    pub id: String,
    pub title: String,
    pub toggleable: bool,
    pub permission: Option<String>,
    pub state: Option<String>,
    pub detail: Option<String>,
    pub last_error: Option<String>,
    pub error_count: i64,
    pub covered_since: Option<i64>,
    pub covered_until: Option<i64>,
}

pub fn collectors(conn: &Connection) -> Result<Vec<CollectorRow>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.title, c.toggleable, c.permission, s.state, s.detail, s.last_error,
                COALESCE(s.error_count, 0),
                (SELECT start_ts FROM coverage WHERE collector = c.id ORDER BY id DESC LIMIT 1),
                (SELECT end_ts FROM coverage WHERE collector = c.id ORDER BY id DESC LIMIT 1)
         FROM collector c LEFT JOIN collector_status s ON s.collector = c.id
         ORDER BY c.sort_order",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(CollectorRow {
            id: r.get(0)?,
            title: r.get(1)?,
            toggleable: r.get(2)?,
            permission: r.get(3)?,
            state: r.get(4)?,
            detail: r.get(5)?,
            last_error: r.get(6)?,
            error_count: r.get(7)?,
            covered_since: r.get(8)?,
            covered_until: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn kv(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0)).optional()?.flatten())
}

/// 最長無再起動記録: (boot_ts, 継続秒数)
pub fn longest_uptime(conn: &Connection) -> Result<Option<(i64, i64)>> {
    Ok(conn
        .query_row(
            "SELECT boot_ts, last_seen - boot_ts AS d FROM boot_session ORDER BY d DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

#[derive(Clone, Debug)]
pub struct EventRow {
    pub ts: f64,
    pub kind: String,
    pub detail: Option<String>,
}

pub fn recent_events(conn: &Connection, limit: i64) -> Result<Vec<EventRow>> {
    let mut stmt = conn.prepare("SELECT ts, kind, detail FROM event ORDER BY ts DESC LIMIT ?1")?;
    let rows = stmt.query_map([limit], |r| Ok(EventRow { ts: r.get(0)?, kind: r.get(1)?, detail: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 生涯のディメンション別上位（例: 通信量の多いインターフェース）。
pub fn top_dims(conn: &Connection, metric_key: &str, limit: i64) -> Result<Vec<(String, Option<String>, f64)>> {
    let mut stmt = conn.prepare(
        "SELECT dim_key, dim_label, value FROM v_lifetime_dim WHERE key = ?1 ORDER BY value DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![metric_key, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Recorder;
    use crate::registry;
    use crate::store::{BootInfo, CollectorStatus, DeviceInfo, FlushBatch, Store};

    /// 参照クエリがすべて実行でき（SQL が壊れていない）、期待どおりの形で返ること。
    #[test]
    fn all_queries_run() {
        let mut s = Store::with_connection(
            crate::db::open_memory().unwrap(),
            &DeviceInfo { hw_uuid: "T".into(), model: "M".into() },
            0,
        )
        .unwrap();
        let mut r = Recorder::new(1_800_000_000);
        r.add("net.rx_bytes", 10.0);
        r.gauge("battery.percent", 50.0, 60.0);
        r.dim("net.if.rx_bytes", "en0", 10.0);
        r.event(1_800_000_010.0, "lid_open", None);
        let mut m = r.take_minute(1_800_000_060);
        m.covered.insert("network", false);
        let d = r.take_dims(1_800_003_600);
        let ev = r.events.clone();
        let st = vec![CollectorStatus {
            collector: "network".into(),
            enabled: true,
            state: "ok".into(),
            detail: None,
            last_error_ts: None,
            last_error: None,
            error_count: 0,
        }];
        let boot = BootInfo { uuid: "B".into(), boot_ts: 1_799_990_000 };
        let kvs = [("daemon.last_flush", "1800000060".to_string())];
        s.flush(&FlushBatch {
            now: 1_800_000_060,
            minutes: &[m],
            dims: &[d],
            events: &ev,
            statuses: &st,
            boot: Some(&boot),
            kv: &kvs,
            ..Default::default()
        })
        .unwrap();
        let c = s.conn();

        let cols = collectors(c).unwrap();
        let ids: Vec<&str> = cols.iter().map(|x| x.id.as_str()).collect();
        let reg: Vec<&str> = registry::COLLECTORS.iter().map(|x| x.id).collect();
        assert_eq!(ids, reg, "registry の順で並ぶこと");
        let net = cols.iter().find(|x| x.id == "network").unwrap();
        assert_eq!(net.state.as_deref(), Some("ok"));
        assert_eq!(net.covered_since, Some(1_800_000_000));

        assert_eq!(lifetime_counters(c).unwrap()[0].value, 10.0);
        assert_eq!(counters_between(c, 1_800_000_000, 1_800_000_060).unwrap().len(), 1);
        assert_eq!(latest_gauges(c).unwrap()[0].value, 50.0);
        assert_eq!(top_dims(c, "net.if.rx_bytes", 5).unwrap()[0].0, "en0");
        assert_eq!(longest_uptime(c).unwrap(), Some((1_799_990_000, 10_060)));
        assert_eq!(recent_events(c, 5).unwrap()[0].kind, "lid_open");
        assert_eq!(kv(c, "daemon.last_flush").unwrap().as_deref(), Some("1800000060"));
    }
}
