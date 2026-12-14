//! メモリ上の集計バケット。コレクターは `Recorder` にだけ書き、DB には触らない。
//!
//! - 通常メトリクス: 1分バケット（`MinuteBucket`）
//! - ディメンション別メトリクス: 1時間バケット（`DimBucket`）。キーコード別など細かい内訳は、
//!   プライバシーのため 1 時間より細かい粒度では DB に書かない。
//! - 過去の分に属する量（スリープ時間など）は `Backfill` として後から加算する。

use std::collections::{BTreeMap, BTreeSet};

use crate::registry::{self, Kind};
use crate::timeutil::minute_floor;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaugeAgg {
    pub sum_weighted: f64,
    pub weight: f64,
    pub min: f64,
    pub max: f64,
}

impl GaugeAgg {
    pub fn new(v: f64, w: f64) -> Self {
        GaugeAgg { sum_weighted: v * w, weight: w, min: v, max: v }
    }

    pub fn add(&mut self, v: f64, w: f64) {
        self.sum_weighted += v * w;
        self.weight += w;
        self.min = self.min.min(v);
        self.max = self.max.max(v);
    }

    pub fn mean(&self) -> f64 {
        if self.weight > 0.0 { self.sum_weighted / self.weight } else { self.max }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MinuteBucket {
    pub ts: i64,
    pub counters: BTreeMap<&'static str, f64>,
    pub gauges: BTreeMap<&'static str, GaugeAgg>,
    /// この分を観測できていたコレクター → 直前の分から途切れず観測していたか（スリープをまたいだ場合も true）。
    pub covered: BTreeMap<&'static str, bool>,
}

impl MinuteBucket {
    pub fn new(ts: i64) -> Self {
        MinuteBucket { ts: minute_floor(ts), ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.counters.is_empty() && self.gauges.is_empty() && self.covered.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct DimBucket {
    pub hour_ts: i64,
    /// (metric key, dim key) -> value
    pub values: BTreeMap<(&'static str, String), f64>,
    /// (dim kind, dim key) -> label
    pub labels: BTreeMap<(&'static str, String), String>,
}

impl DimBucket {
    pub fn new(hour_ts: i64) -> Self {
        DimBucket { hour_ts, ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Backfill {
    pub ts: i64,
    pub metric: &'static str,
    pub value: f64,
}

/// センサー 1 個の、1 分間の最新・最高・最低。
#[derive(Clone, Debug, PartialEq)]
pub struct SensorAgg {
    pub group: &'static str,
    pub last: f64,
    pub min: f64,
    pub max: f64,
    pub ts: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub ts: f64,
    pub kind: String,
    pub detail: Option<String>,
}

/// 有限で正の値か（NaN・無限大・0・負は false）。
fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

/// コレクターに渡す書き込み口。
#[derive(Debug)]
pub struct Recorder {
    pub minute: MinuteBucket,
    pub dims: DimBucket,
    pub backfill: Vec<Backfill>,
    pub events: Vec<Event>,
    /// (kind, key) -> この 1 分間の値
    pub sensors: BTreeMap<(&'static str, String), SensorAgg>,
    /// 未登録キーや種類違いで捨てた件数（デバッグ用）。
    pub rejected: BTreeSet<String>,
}

impl Recorder {
    pub fn new(now: i64) -> Self {
        Recorder {
            minute: MinuteBucket::new(now),
            dims: DimBucket::new(crate::timeutil::hour_floor(now)),
            backfill: Vec::new(),
            events: Vec::new(),
            sensors: BTreeMap::new(),
            rejected: BTreeSet::new(),
        }
    }

    fn check(&mut self, key: &'static str, kind: Kind, dim: bool) -> bool {
        match registry::metric(key) {
            Some(m) if m.kind == kind && m.dim.is_some() == dim => true,
            _ => {
                debug_assert!(false, "metric {key} is not registered as {kind:?} (dim={dim})");
                self.rejected.insert(key.to_string());
                false
            }
        }
    }

    /// カウンタに加算（0 や負・非有限は無視）。
    pub fn add(&mut self, key: &'static str, v: f64) {
        if !positive(v) || !self.check(key, Kind::Counter, false) {
            return;
        }
        *self.minute.counters.entry(key).or_insert(0.0) += v;
    }

    /// 瞬間値を記録。`weight` はその値が代表する秒数。
    pub fn gauge(&mut self, key: &'static str, v: f64, weight: f64) {
        if !v.is_finite() || !positive(weight) || !self.check(key, Kind::Gauge, false) {
            return;
        }
        self.minute
            .gauges
            .entry(key)
            .and_modify(|g| g.add(v, weight))
            .or_insert_with(|| GaugeAgg::new(v, weight));
    }

    /// ディメンション別カウンタに加算（1時間バケット）。
    pub fn dim(&mut self, key: &'static str, dim_key: &str, v: f64) {
        if !positive(v) || !self.check(key, Kind::Counter, true) {
            return;
        }
        *self.dims.values.entry((key, dim_key.to_string())).or_insert(0.0) += v;
    }

    pub fn dim_label(&mut self, dim_kind: &'static str, dim_key: &str, label: &str) {
        self.dims.labels.insert((dim_kind, dim_key.to_string()), label.to_string());
    }

    /// [start, end) の区間に `total` を均等に割り振ってカウンタに加算する。
    /// 現在のバケットより前の分は `backfill` に積まれ、次の書き込みで過去の行に足される。
    pub fn spread(&mut self, key: &'static str, start: f64, end: f64, total: f64) {
        if !positive(total) || !self.check(key, Kind::Counter, false) {
            return;
        }
        if !positive(end - start) {
            *self.minute.counters.entry(key).or_insert(0.0) += total;
            return;
        }
        let span = end - start;
        let mut t = start;
        while t < end {
            let m = minute_floor(t.floor() as i64);
            let seg_end = ((m + 60) as f64).min(end);
            let part = total * (seg_end - t) / span;
            if m >= self.minute.ts {
                *self.minute.counters.entry(key).or_insert(0.0) += part;
            } else {
                self.backfill.push(Backfill { ts: m, metric: key, value: part });
            }
            t = seg_end;
        }
    }

    /// センサーの値（kind = "temp" など）。1 分間の最新・最高・最低を保つ。
    pub fn sensor(&mut self, kind: &'static str, key: &str, group: &'static str, v: f64, ts: i64) {
        if !v.is_finite() {
            return;
        }
        self.sensors
            .entry((kind, key.to_string()))
            .and_modify(|s| {
                s.last = v;
                s.ts = ts;
                s.min = s.min.min(v);
                s.max = s.max.max(v);
            })
            .or_insert(SensorAgg { group, last: v, min: v, max: v, ts });
    }

    pub fn event(&mut self, ts: f64, kind: &str, detail: Option<String>) {
        self.events.push(Event { ts, kind: kind.to_string(), detail });
    }

    /// 現在の 1 分バケットを取り出し、新しいバケットに差し替える。
    pub fn take_minute(&mut self, next_ts: i64) -> MinuteBucket {
        std::mem::replace(&mut self.minute, MinuteBucket::new(next_ts))
    }

    /// 現在の 1 時間ディメンションバケットを取り出し、新しいバケットに差し替える。
    pub fn take_dims(&mut self, next_hour_ts: i64) -> DimBucket {
        std::mem::replace(&mut self.dims, DimBucket::new(next_hour_ts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_mean_is_time_weighted() {
        let mut r = Recorder::new(600);
        r.gauge("storage.free_bytes", 10.0, 10.0);
        r.gauge("storage.free_bytes", 40.0, 30.0);
        let g = r.minute.gauges["storage.free_bytes"];
        assert_eq!(g.mean(), (10.0 * 10.0 + 40.0 * 30.0) / 40.0);
        assert_eq!((g.min, g.max), (10.0, 40.0));
    }

    #[test]
    fn spread_splits_across_minutes() {
        let mut r = Recorder::new(600); // current bucket = 600
        // 450..630: 450-480 (30s), 480-540 (60), 540-600 (60), 600-630 (30)
        r.spread("system.sleep_s", 450.0, 630.0, 180.0);
        let bf: Vec<(i64, f64)> = r.backfill.iter().map(|b| (b.ts, b.value)).collect();
        assert_eq!(bf, vec![(420, 30.0), (480, 60.0), (540, 60.0)]);
        assert_eq!(r.minute.counters["system.sleep_s"], 30.0);
    }

    #[test]
    fn rejects_wrong_kind_in_release() {
        if cfg!(debug_assertions) {
            return; // debug ではアサートで落ちるのが正しい挙動
        }
        let mut r = Recorder::new(0);
        r.add("storage.free_bytes", 1.0);
        assert!(r.minute.counters.is_empty());
    }

    #[test]
    fn ignores_zero_counters() {
        let mut r = Recorder::new(0);
        r.add("net.rx_bytes", 0.0);
        r.dim("net.if.rx_bytes", "en0", 0.0);
        assert!(r.minute.counters.is_empty());
        assert!(r.dims.values.is_empty());
    }
}
