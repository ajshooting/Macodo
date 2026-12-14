//! メトリクスとコレクターの定義（唯一の正）。
//!
//! - メトリクスを追加するときはここに 1 行足すだけでよい。DB の `metric` 表は
//!   デーモン起動時にこの定義から同期されるので、マイグレーションは不要。
//! - `key` は一度記録を始めたら変更しないこと（生涯データの連続性が切れる）。
//!   意味を変えたい場合は新しい key を追加する。
//! - `kind` がロールアップ規則を決める（`docs/SPEC.md` の「集計ルール」参照）。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 区間内の量。ロールアップは合計。状態の滞在秒数もこれで表す。
    Counter,
    /// 瞬間値。ロールアップは時間加重平均・最小・最大。
    Gauge,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Counter => "counter",
            Kind::Gauge => "gauge",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "counter" => Some(Kind::Counter),
            "gauge" => Some(Kind::Gauge),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct MetricDef {
    pub key: &'static str,
    pub collector: &'static str,
    pub kind: Kind,
    pub unit: &'static str,
    /// Some の場合はディメンション別メトリクス（`dim_1h` / `dim_1d` に入る）。
    /// 値はディメンションの種類（例: "netif"）。ディメンション別は Counter のみ。
    pub dim: Option<&'static str>,
}

#[derive(Debug)]
pub struct CollectorDef {
    pub id: &'static str,
    /// 設定画面・CLI に出す名前。
    pub title: &'static str,
    pub description: &'static str,
    /// 必要な TCC 権限（例: "input_monitoring"）。不要なら None。
    pub permission: Option<&'static str>,
    /// false のものは設定でオフにできない（Macodo 自身の負荷計測など）。
    pub toggleable: bool,
}

pub const COLLECTORS: &[CollectorDef] = &[
    CollectorDef {
        id: "system",
        title: "稼働状態",
        description: "起動・スリープ・アクティブ/アイドル・画面ロックの時間",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "thermal",
        title: "サーマルプレッシャー",
        description: "熱圧迫レベルごとの滞在時間",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "battery",
        title: "バッテリー・電源",
        description: "劣化推移、AC/バッテリー駆動時間、充電時間、ケーブル抜き差し、アダプタW数",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "lid",
        title: "フタの開閉",
        description: "開閉回数、フタを閉じたまま稼働した時間",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "network",
        title: "ネットワーク",
        description: "送受信バイト数・パケット数・エラー数（インターフェース別）",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "memory",
        title: "メモリ・スワップ",
        description: "ページイン/アウト、スワップ、圧縮",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "disk",
        title: "SSD 読み書き",
        description: "ディスク別の読み書きバイト数と回数",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "storage",
        title: "ストレージ空き容量",
        description: "起動ボリュームの空き容量の推移",
        permission: None,
        toggleable: true,
    },
    CollectorDef {
        id: "daemon",
        title: "Macodo 自身",
        description: "デーモン自身の CPU 時間・ウェイクアップ・書き込み量・DB サイズ",
        permission: None,
        toggleable: false,
    },
];

const fn counter(key: &'static str, collector: &'static str, unit: &'static str) -> MetricDef {
    MetricDef { key, collector, kind: Kind::Counter, unit, dim: None }
}

const fn gauge(key: &'static str, collector: &'static str, unit: &'static str) -> MetricDef {
    MetricDef { key, collector, kind: Kind::Gauge, unit, dim: None }
}

const fn dim_counter(
    key: &'static str,
    collector: &'static str,
    unit: &'static str,
    dim: &'static str,
) -> MetricDef {
    MetricDef { key, collector, kind: Kind::Counter, unit, dim: Some(dim) }
}

pub const METRICS: &[MetricDef] = &[
    // --- system: awake = active + idle + locked
    counter("system.awake_s", "system", "s"),
    counter("system.active_s", "system", "s"),
    counter("system.idle_s", "system", "s"),
    counter("system.locked_s", "system", "s"),
    counter("system.sleep_s", "system", "s"),
    counter("system.sleep_count", "system", "count"),
    // --- thermal: OSThermalPressureLevel ごとの滞在秒数
    counter("thermal.nominal_s", "thermal", "s"),
    counter("thermal.moderate_s", "thermal", "s"),
    counter("thermal.heavy_s", "thermal", "s"),
    counter("thermal.trapping_s", "thermal", "s"),
    counter("thermal.sleeping_s", "thermal", "s"),
    // --- battery / power
    counter("power.ac_s", "battery", "s"),
    counter("power.battery_s", "battery", "s"),
    counter("power.charging_s", "battery", "s"),
    counter("power.plug_in_count", "battery", "count"),
    counter("power.unplug_count", "battery", "count"),
    dim_counter("power.ac_by_watts_s", "battery", "s", "adapter_watts"),
    gauge("battery.percent", "battery", "%"),
    gauge("battery.temperature_c", "battery", "degC"),
    gauge("battery.raw_max_mah", "battery", "mAh"),
    gauge("battery.nominal_mah", "battery", "mAh"),
    gauge("battery.design_mah", "battery", "mAh"),
    gauge("battery.cycle_count", "battery", "count"),
    // --- lid
    counter("lid.open_count", "lid", "count"),
    counter("lid.close_count", "lid", "count"),
    counter("lid.closed_awake_s", "lid", "s"),
    // --- network: 合計は物理インターフェース(en*)のみ。lo0 は除外、utun 等はディメンションにだけ残す
    counter("net.rx_bytes", "network", "bytes"),
    counter("net.tx_bytes", "network", "bytes"),
    counter("net.rx_packets", "network", "count"),
    counter("net.tx_packets", "network", "count"),
    counter("net.rx_errors", "network", "count"),
    counter("net.tx_errors", "network", "count"),
    dim_counter("net.if.rx_bytes", "network", "bytes", "netif"),
    dim_counter("net.if.tx_bytes", "network", "bytes", "netif"),
    // --- memory
    counter("mem.pagein_bytes", "memory", "bytes"),
    counter("mem.pageout_bytes", "memory", "bytes"),
    counter("mem.swapin_bytes", "memory", "bytes"),
    counter("mem.swapout_bytes", "memory", "bytes"),
    counter("mem.compressions", "memory", "pages"),
    counter("mem.decompressions", "memory", "pages"),
    gauge("mem.swap_used_bytes", "memory", "bytes"),
    gauge("mem.compressor_bytes", "memory", "bytes"),
    // --- disk: 合計は内蔵ディスクのみ
    counter("disk.read_bytes", "disk", "bytes"),
    counter("disk.write_bytes", "disk", "bytes"),
    counter("disk.read_ops", "disk", "count"),
    counter("disk.write_ops", "disk", "count"),
    dim_counter("disk.dev.read_bytes", "disk", "bytes", "disk"),
    dim_counter("disk.dev.write_bytes", "disk", "bytes", "disk"),
    // --- storage
    gauge("storage.free_bytes", "storage", "bytes"),
    gauge("storage.total_bytes", "storage", "bytes"),
    // --- daemon (self)
    counter("macodo.cpu_us", "daemon", "us"),
    counter("macodo.wakeups", "daemon", "count"),
    counter("macodo.disk_write_bytes", "daemon", "bytes"),
    gauge("macodo.footprint_bytes", "daemon", "bytes"),
    gauge("macodo.db_bytes", "daemon", "bytes"),
];

pub fn metric(key: &str) -> Option<&'static MetricDef> {
    METRICS.iter().find(|m| m.key == key)
}

pub fn collector(id: &str) -> Option<&'static CollectorDef> {
    COLLECTORS.iter().find(|c| c.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_are_unique() {
        let mut seen = HashSet::new();
        for m in METRICS {
            assert!(seen.insert(m.key), "duplicate metric key {}", m.key);
        }
        let mut seen = HashSet::new();
        for c in COLLECTORS {
            assert!(seen.insert(c.id), "duplicate collector id {}", c.id);
        }
    }

    #[test]
    fn every_metric_has_a_collector() {
        for m in METRICS {
            assert!(collector(m.collector).is_some(), "{} -> unknown collector {}", m.key, m.collector);
        }
    }

    #[test]
    fn dimensional_metrics_are_counters() {
        for m in METRICS.iter().filter(|m| m.dim.is_some()) {
            assert_eq!(m.kind, Kind::Counter, "{} must be a counter", m.key);
        }
    }
}
