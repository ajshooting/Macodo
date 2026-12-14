//! CSV / JSON エクスポート。行を 1 件ずつ書き出すので、大きな範囲でもメモリを食わない。

use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::io::Write;

use crate::timeutil::format_local;
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Samples1m,
    Samples1h,
    Samples1d,
    Dims1h,
    Dims1d,
    Events,
}

impl Table {
    pub fn parse(table: &str, res: &str) -> Option<Table> {
        match (table, res) {
            ("samples", "1m") => Some(Table::Samples1m),
            ("samples", "1h") => Some(Table::Samples1h),
            ("samples", "1d") => Some(Table::Samples1d),
            ("dims", "1h") => Some(Table::Dims1h),
            ("dims", "1d") => Some(Table::Dims1d),
            ("events", _) => Some(Table::Events),
            _ => None,
        }
    }

    fn query(self) -> (&'static str, &'static [&'static str]) {
        const SAMPLE_COLS: &[&str] =
            &["ts", "time_local", "device_id", "key", "collector", "kind", "unit", "value", "min", "max", "cov"];
        const DIM_COLS: &[&str] =
            &["ts", "time_local", "device_id", "key", "dim_kind", "dim_key", "dim_label", "unit", "value"];
        const EVENT_COLS: &[&str] = &["ts", "time_local", "device_id", "kind", "detail"];
        match self {
            Table::Samples1m => (
                "SELECT ts, device_id, key, collector, kind, unit, value, min, max, cov FROM v_sample_1m
                 WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, key",
                SAMPLE_COLS,
            ),
            Table::Samples1h => (
                "SELECT ts, device_id, key, collector, kind, unit, value, min, max, cov FROM v_sample_1h
                 WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, key",
                SAMPLE_COLS,
            ),
            Table::Samples1d => (
                "SELECT ts, device_id, key, collector, kind, unit, value, min, max, cov FROM v_sample_1d
                 WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, key",
                SAMPLE_COLS,
            ),
            Table::Dims1h => (
                "SELECT ts, device_id, key, dim_kind, dim_key, dim_label, unit, value FROM v_dim_1h
                 WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, key, dim_key",
                DIM_COLS,
            ),
            Table::Dims1d => (
                "SELECT ts, device_id, key, dim_kind, dim_key, dim_label, unit, value FROM v_dim_1d
                 WHERE ts >= ?1 AND ts < ?2 ORDER BY ts, key, dim_key",
                DIM_COLS,
            ),
            Table::Events => (
                "SELECT ts, device_id, kind, detail FROM event WHERE ts >= ?1 AND ts < ?2 ORDER BY ts",
                EVENT_COLS,
            ),
        }
    }
}

fn csv_field(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => {
            if s.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.clone()
            }
        }
        other => other.to_string(),
    }
}

fn sql_to_json(v: rusqlite::types::ValueRef<'_>) -> Value {
    use rusqlite::types::ValueRef::*;
    match v {
        Null => Value::Null,
        Integer(i) => json!(i),
        Real(f) => {
            if f.fract() == 0.0 && f.abs() < 9.0e15 {
                json!(f as i64)
            } else {
                json!(f)
            }
        }
        Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        Blob(_) => Value::Null,
    }
}

/// `[from, to)` の行を書き出し、件数を返す。
pub fn export(
    conn: &Connection,
    table: Table,
    from: Option<i64>,
    to: Option<i64>,
    format: Format,
    out: &mut dyn Write,
) -> Result<usize> {
    let (sql, cols) = table.query();
    let mut stmt = conn.prepare(sql)?;
    let ncols = stmt.column_count();
    let mut rows = stmt.query(params![from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX)])?;
    let mut n = 0usize;
    match format {
        Format::Csv => writeln!(out, "{}", cols.join(","))?,
        Format::Json => write!(out, "[")?,
    }
    while let Some(row) = rows.next()? {
        let mut vals: Vec<Value> = Vec::with_capacity(ncols + 1);
        for i in 0..ncols {
            vals.push(sql_to_json(row.get_ref(i)?));
        }
        // 2 列目に可読なローカル時刻を差し込む
        let ts = vals[0].as_f64().unwrap_or(0.0) as i64;
        vals.insert(1, Value::String(format_local(ts)));
        if vals.len() != cols.len() {
            return Err(Error::Invalid("export column mismatch".into()));
        }
        match format {
            Format::Csv => {
                let line: Vec<String> = vals.iter().map(csv_field).collect();
                writeln!(out, "{}", line.join(","))?;
            }
            Format::Json => {
                let obj: serde_json::Map<String, Value> =
                    cols.iter().map(|c| c.to_string()).zip(vals.into_iter()).collect();
                if n > 0 {
                    write!(out, ",")?;
                }
                write!(out, "\n  ")?;
                serde_json::to_writer(&mut *out, &obj)?;
            }
        }
        n += 1;
    }
    if format == Format::Json {
        writeln!(out, "{}]", if n > 0 { "\n" } else { "" })?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Recorder;
    use crate::store::{DeviceInfo, FlushBatch, Store};

    fn sample_store() -> Store {
        let mut s = Store::with_connection(
            crate::db::open_memory().unwrap(),
            &DeviceInfo { hw_uuid: "T".into(), model: "M".into() },
            0,
        )
        .unwrap();
        let mut r = Recorder::new(1_800_000_000);
        r.add("net.rx_bytes", 1234.0);
        r.gauge("battery.percent", 80.5, 60.0);
        r.event(1_800_000_001.5, "lid_open", Some("say \"hi\", ok".into()));
        let m = r.take_minute(0);
        let ev = r.events.clone();
        s.flush(&FlushBatch { now: 0, minutes: &[m], events: &ev, ..Default::default() }).unwrap();
        s
    }

    #[test]
    fn csv_samples() {
        let s = sample_store();
        let mut buf = Vec::new();
        let n = export(s.conn(), Table::Samples1m, None, None, Format::Csv, &mut buf).unwrap();
        assert_eq!(n, 2);
        let text = String::from_utf8(buf).unwrap();
        assert!(text.starts_with("ts,time_local,device_id,key"));
        assert!(text.contains(",net.rx_bytes,network,counter,bytes,1234,,,"), "{text}");
    }

    #[test]
    fn csv_quotes_and_json_parses() {
        let s = sample_store();
        let mut buf = Vec::new();
        export(s.conn(), Table::Events, None, None, Format::Csv, &mut buf).unwrap();
        let text = String::from_utf8(buf).unwrap();
        assert!(text.contains("\"say \"\"hi\"\", ok\""), "{text}");

        let mut buf = Vec::new();
        export(s.conn(), Table::Samples1m, None, None, Format::Json, &mut buf).unwrap();
        let v: Value = serde_json::from_slice(&buf).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2);

        let mut buf = Vec::new();
        export(s.conn(), Table::Dims1d, None, None, Format::Json, &mut buf).unwrap();
        let v: Value = serde_json::from_slice(&buf).unwrap();
        assert!(v.as_array().unwrap().is_empty());
    }
}
