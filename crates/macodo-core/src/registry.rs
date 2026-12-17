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
    /// config.json に書かれていないときにオンか。false は任意の機能（ユーザーがオンにしたときだけ記録する）。
    pub default_enabled: bool,
}

pub const COLLECTORS: &[CollectorDef] = &[
    CollectorDef {
        id: "system",
        title: "稼働状態",
        description: "起動・スリープ・アクティブ/アイドル・画面ロックの時間",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "thermal",
        title: "サーマルプレッシャー",
        description: "熱圧迫レベルごとの滞在時間",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "temps",
        title: "温度センサー",
        description: "SMC の温度センサー（約 170 個）を 15 秒ごとに読み、部品ごとの最高温度と、センサーごとの最高・最低を記録",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "power",
        title: "消費電力",
        description: "マシン全体の消費電力（W）と電力量（J）、ACアダプタからの入力電力量（SMC の PSTR / PDTR）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "soc_energy",
        title: "SoC 部品別の電力量",
        description: "IOReport の Energy Model（macOS 27 では GPU のみ取得可能）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "fans",
        title: "ファン",
        description: "総回転数・稼働時間・回転数（ファンの無い機種では非対応）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "battery",
        title: "バッテリー・電源",
        description: "劣化推移、AC/バッテリー駆動時間、充電時間、ケーブル抜き差し、アダプタW数",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "lid",
        title: "フタの開閉",
        description: "開閉回数、フタを閉じたまま稼働した時間",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "lid_angle",
        title: "フタの角度",
        description: "ヒンジの角度センサーで、フタを何度に開いて使っているか（5 秒ごと）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "network",
        title: "ネットワーク",
        description: "送受信バイト数・パケット数・エラー数（インターフェース別）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "wifi",
        title: "Wi‑Fi ネットワーク別",
        description: "接続していた Wi‑Fi ネットワーク（SSID）ごとの通信量と接続時間（任意。位置情報サービスの許可が必要だが、位置そのものは読まない。内訳は 1 時間単位）",
        permission: Some("location"),
        toggleable: true,
        default_enabled: false,
    },
    CollectorDef {
        id: "memory",
        title: "メモリ・スワップ",
        description: "ページイン/アウト、スワップ、圧縮",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "disk",
        title: "SSD 読み書き",
        description: "ディスク別の読み書きバイト数と回数",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "ssd_health",
        title: "SSD の寿命",
        description: "NVMe SMART: 寿命消費率・出荷時からの総書き込み量・通電時間など（1 時間ごと）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "storage",
        title: "ストレージ空き容量",
        description: "起動ボリュームの空き容量の推移",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "keyboard",
        title: "キーボード",
        description: "総打鍵数・キー別の回数・アプリ別の打鍵数（文字や順序は記録しない。内訳は 1 時間単位）",
        permission: Some("input_monitoring"),
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "shortcuts",
        title: "ショートカット",
        description: "Cmd / Ctrl / Option を含むキー操作の回数、コピー・カット・ペースト（Cmd+C/X/V）の回数",
        permission: Some("input_monitoring"),
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "mouse",
        title: "マウス・トラックパッド",
        description: "カーソル移動距離（実寸 m）、スクロール距離、クリック数",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "clipboard",
        title: "クリップボード",
        description: "クリップボードの更新回数（中身は読まない）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "apps",
        title: "アプリ",
        description: "アプリ別の前面時間と、アプリの切り替え回数",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "spaces",
        title: "デスクトップ（Spaces）",
        description: "デスクトップ（操作スペース）を切り替えた回数",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "displays",
        title: "外部ディスプレイ",
        description: "外部ディスプレイ別の接続時間と接続回数",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "usb",
        title: "USB 機器",
        description: "USB 機器の抜き差しの回数と、機器ごとの接続時間（ハブは除く）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "audio",
        title: "オーディオ出力",
        description: "出力デバイス別の再生時間と音量の分布（音声には触れない）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "mic",
        title: "マイク",
        description: "マイクが使われていた時間（音声には触れない）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "camera",
        title: "カメラ",
        description: "カメラが使われていた時間（映像には触れない）",
        permission: None,
        toggleable: true,
        default_enabled: true,
    },
    CollectorDef {
        id: "daemon",
        title: "Macodo 自身",
        description: "デーモン自身の CPU 時間・ウェイクアップ・書き込み量・DB サイズ",
        permission: None,
        toggleable: false,
        default_enabled: true,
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
    // --- temps（センサーごとの値は sensor 表。ここは部品ごとの最高温度）
    gauge("temp.max_c", "temps", "degC"),
    gauge("temp.cpu_c", "temps", "degC"),
    gauge("temp.gpu_c", "temps", "degC"),
    gauge("temp.battery_c", "temps", "degC"),
    gauge("temp.ssd_c", "temps", "degC"),
    gauge("temp.palm_c", "temps", "degC"),
    gauge("temp.display_c", "temps", "degC"),
    gauge("temp.power_c", "temps", "degC"),
    // --- power: SMC の瞬間値 W を起きていた区間で台形積分した J
    counter("energy.system_j", "power", "J"),
    counter("energy.adapter_j", "power", "J"),
    gauge("energy.system_w", "power", "W"),
    // --- soc_energy: IOReport（macOS 27 では GPU だけが更新される）
    counter("energy.gpu_j", "soc_energy", "J"),
    // --- fans
    counter("fan.revolutions", "fans", "rev"),
    counter("fan.running_s", "fans", "s"),
    gauge("fan.rpm", "fans", "rpm"),
    dim_counter("fan.dev.revolutions", "fans", "rev", "fan"),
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
    // --- lid_angle
    gauge("lid.angle_deg", "lid_angle", "deg"),
    dim_counter("lid.angle_s", "lid_angle", "s", "lid_angle"),
    // --- network: 合計は物理インターフェース(en*)のみ。lo0 は除外、utun 等はディメンションにだけ残す
    counter("net.rx_bytes", "network", "bytes"),
    counter("net.tx_bytes", "network", "bytes"),
    counter("net.rx_packets", "network", "count"),
    counter("net.tx_packets", "network", "count"),
    counter("net.rx_errors", "network", "count"),
    counter("net.tx_errors", "network", "count"),
    dim_counter("net.if.rx_bytes", "network", "bytes", "netif"),
    dim_counter("net.if.tx_bytes", "network", "bytes", "netif"),
    // --- wifi: Wi-Fi インターフェースの通信量を、そのときつながっていた SSID に割り振る（内訳は 1 時間単位のみ）
    dim_counter("wifi.ssid.rx_bytes", "wifi", "bytes", "ssid"),
    dim_counter("wifi.ssid.tx_bytes", "wifi", "bytes", "ssid"),
    dim_counter("wifi.ssid.connected_s", "wifi", "s", "ssid"),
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
    // --- ssd_health（NVMe SMART。出荷時からの累積値をゲージとして記録）
    gauge("ssd.percentage_used", "ssd_health", "%"),
    gauge("ssd.available_spare", "ssd_health", "%"),
    gauge("ssd.lifetime_written_bytes", "ssd_health", "bytes"),
    gauge("ssd.lifetime_read_bytes", "ssd_health", "bytes"),
    gauge("ssd.power_on_hours", "ssd_health", "h"),
    gauge("ssd.power_cycles", "ssd_health", "count"),
    gauge("ssd.unsafe_shutdowns", "ssd_health", "count"),
    gauge("ssd.media_errors", "ssd_health", "count"),
    gauge("ssd.temperature_c", "ssd_health", "degC"),
    // --- storage
    gauge("storage.free_bytes", "storage", "bytes"),
    gauge("storage.total_bytes", "storage", "bytes"),
    // --- keyboard（内訳はディメンション = 1 時間単位のみ）
    counter("input.keystrokes", "keyboard", "count"),
    counter("input.modifier_presses", "keyboard", "count"),
    dim_counter("input.key.presses", "keyboard", "count", "keycode"),
    // Fn なしで押した明るさ・音量・再生などのキー（keyDown ではなく NX_SYSDEFINED で届く）
    dim_counter("input.media_key.presses", "keyboard", "count", "media_key"),
    dim_counter("input.app.keystrokes", "keyboard", "count", "app"),
    // --- shortcuts
    counter("input.shortcuts", "shortcuts", "count"),
    counter("input.copy_count", "shortcuts", "count"),
    counter("input.cut_count", "shortcuts", "count"),
    counter("input.paste_count", "shortcuts", "count"),
    dim_counter("input.shortcut.presses", "shortcuts", "count", "shortcut"),
    // --- mouse
    counter("input.cursor_m", "mouse", "m"),
    counter("input.scroll_m", "mouse", "m"),
    counter("input.scroll_momentum_m", "mouse", "m"),
    counter("input.clicks_left", "mouse", "count"),
    counter("input.clicks_right", "mouse", "count"),
    counter("input.clicks_other", "mouse", "count"),
    counter("input.double_clicks", "mouse", "count"),
    counter("input.triple_clicks", "mouse", "count"),
    // --- clipboard
    counter("clipboard.changes", "clipboard", "count"),
    // --- apps
    counter("apps.switches", "apps", "count"),
    counter("apps.launches", "apps", "count"),
    dim_counter("apps.app.active_s", "apps", "s", "app"),
    dim_counter("apps.app.launches", "apps", "count", "app"),
    // --- spaces
    counter("spaces.switches", "spaces", "count"),
    // --- usb
    counter("usb.connect_count", "usb", "count"),
    dim_counter("usb.dev.connects", "usb", "count", "usb"),
    dim_counter("usb.dev.connected_s", "usb", "s", "usb"),
    // --- displays
    counter("display.external_s", "displays", "s"),
    counter("display.connect_count", "displays", "count"),
    dim_counter("display.dev.connected_s", "displays", "s", "display"),
    // --- audio / mic / camera
    counter("audio.playing_s", "audio", "s"),
    dim_counter("audio.dev.playing_s", "audio", "s", "audio_out"),
    dim_counter("audio.volume_s", "audio", "s", "volume"),
    counter("mic.active_s", "mic", "s"),
    dim_counter("mic.dev.active_s", "mic", "s", "audio_in"),
    counter("camera.active_s", "camera", "s"),
    dim_counter("camera.dev.active_s", "camera", "s", "camera"),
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
    fn opt_in_collectors_can_be_turned_off() {
        for c in COLLECTORS.iter().filter(|c| !c.default_enabled) {
            assert!(c.toggleable, "{} は既定でオフなのにオンにできない", c.id);
        }
        assert!(!collector("wifi").unwrap().default_enabled);
    }

    #[test]
    fn dimensional_metrics_are_counters() {
        for m in METRICS.iter().filter(|m| m.dim.is_some()) {
            assert_eq!(m.kind, Kind::Counter, "{} must be a counter", m.key);
        }
    }
}
