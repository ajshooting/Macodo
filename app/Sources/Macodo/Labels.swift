import Foundation

/// メトリクスの日本語名（無いものは key をそのまま出す）。
enum Labels {
    static let metric: [String: String] = [
        "system.awake_s": "起きていた時間", "system.active_s": "使っていた時間", "system.idle_s": "放置時間",
        "system.locked_s": "ロック中", "system.sleep_s": "スリープ時間", "system.sleep_count": "スリープ回数",
        "thermal.nominal_s": "熱: 正常", "thermal.moderate_s": "熱: やや高い", "thermal.heavy_s": "熱: 高い",
        "thermal.trapping_s": "熱: 非常に高い", "thermal.sleeping_s": "熱: 危険",
        "energy.system_j": "消費電力量", "energy.adapter_j": "ACアダプタ入力電力量", "energy.system_w": "消費電力",
        "energy.gpu_j": "GPU の電力量",
        "fan.revolutions": "ファン総回転数", "fan.running_s": "ファン稼働時間", "fan.rpm": "ファン回転数",
        "power.ac_s": "AC 駆動時間", "power.battery_s": "バッテリー駆動時間", "power.charging_s": "充電時間",
        "power.plug_in_count": "ケーブルを挿した回数", "power.unplug_count": "ケーブルを抜いた回数",
        "battery.percent": "バッテリー残量", "battery.raw_max_mah": "実容量", "battery.nominal_mah": "公称容量",
        "battery.design_mah": "設計容量", "battery.cycle_count": "充放電サイクル", "battery.temperature_c": "バッテリー温度",
        "lid.open_count": "フタを開けた回数", "lid.close_count": "フタを閉じた回数", "lid.closed_awake_s": "フタを閉じたまま稼働",
        "net.rx_bytes": "受信量", "net.tx_bytes": "送信量", "net.rx_packets": "受信パケット", "net.tx_packets": "送信パケット",
        "net.rx_errors": "受信エラー", "net.tx_errors": "送信エラー",
        "mem.pagein_bytes": "ページイン", "mem.pageout_bytes": "ページアウト", "mem.swapin_bytes": "スワップイン",
        "mem.swapout_bytes": "スワップアウト", "mem.compressions": "メモリ圧縮", "mem.decompressions": "メモリ展開",
        "mem.swap_used_bytes": "スワップ使用量", "mem.compressor_bytes": "圧縮メモリ",
        "disk.read_bytes": "SSD 読み込み", "disk.write_bytes": "SSD 書き込み", "disk.read_ops": "SSD 読み込み回数",
        "disk.write_ops": "SSD 書き込み回数",
        "ssd.percentage_used": "SSD 寿命消費", "ssd.available_spare": "SSD 予備領域", "ssd.lifetime_written_bytes": "SSD 総書き込み（出荷時から）",
        "ssd.lifetime_read_bytes": "SSD 総読み込み（出荷時から）", "ssd.power_on_hours": "SSD 通電時間",
        "ssd.power_cycles": "SSD 電源投入回数", "ssd.unsafe_shutdowns": "不意の電源断", "ssd.media_errors": "SSD メディアエラー",
        "ssd.temperature_c": "SSD 温度",
        "storage.free_bytes": "空き容量", "storage.total_bytes": "容量",
        "input.keystrokes": "打鍵数", "input.modifier_presses": "修飾キー", "input.shortcuts": "ショートカット",
        "input.copy_count": "コピー", "input.cut_count": "カット", "input.paste_count": "ペースト",
        "input.cursor_m": "カーソル移動距離", "input.scroll_m": "スクロール距離", "input.scroll_momentum_m": "慣性スクロール",
        "input.clicks_left": "左クリック", "input.clicks_right": "右クリック", "input.clicks_other": "その他のクリック",
        "clipboard.changes": "クリップボード更新", "apps.switches": "アプリ切り替え",
        "display.external_s": "外部ディスプレイ接続時間", "display.connect_count": "外部ディスプレイ接続回数",
        "audio.playing_s": "音声出力時間", "mic.active_s": "マイク使用時間", "camera.active_s": "カメラ使用時間",
        "temp.max_c": "最高温度", "temp.cpu_c": "CPU 温度", "temp.gpu_c": "GPU 温度", "temp.battery_c": "バッテリー温度",
        "temp.ssd_c": "SSD 温度", "temp.palm_c": "パームレスト温度", "temp.display_c": "ディスプレイ温度", "temp.power_c": "電源回路温度",
        "lid.angle_deg": "フタの角度", "spaces.switches": "デスクトップの切り替え", "apps.launches": "アプリの起動",
        "usb.connect_count": "USB の接続", "input.double_clicks": "ダブルクリック", "input.triple_clicks": "トリプルクリック",
        "macodo.cpu_us": "Macodo の CPU 時間", "macodo.wakeups": "Macodo のウェイクアップ",
        "macodo.disk_write_bytes": "Macodo の書き込み", "macodo.footprint_bytes": "Macodo のメモリ", "macodo.db_bytes": "DB サイズ",
    ]

    static func name(_ key: String) -> String { metric[key] ?? key }

    // ---- キーボード

    /// 仮想キーコード → 表示（物理位置。JIS では一部の記号が ANSI と違う）
    static func key(_ code: Int, layout: String) -> String {
        if layout == "JIS", let s = jisOverrides[code] { return s }
        return keyNames[code] ?? "#\(code)"
    }

    private static let jisOverrides: [Int: String] = [24: "^", 30: "[", 33: "@", 39: ":", 42: "]", 93: "¥", 94: "_", 102: "英数", 104: "かな"]

    private static let keyNames: [Int: String] = [
        0: "A", 1: "S", 2: "D", 3: "F", 4: "H", 5: "G", 6: "Z", 7: "X", 8: "C", 9: "V", 10: "§", 11: "B", 12: "Q", 13: "W",
        14: "E", 15: "R", 16: "Y", 17: "T", 18: "1", 19: "2", 20: "3", 21: "4", 22: "6", 23: "5", 24: "=", 25: "9", 26: "7",
        27: "-", 28: "8", 29: "0", 30: "]", 31: "O", 32: "U", 33: "[", 34: "I", 35: "P", 36: "⏎", 37: "L", 38: "J", 39: "'",
        40: "K", 41: ";", 42: "\\", 43: ",", 44: "/", 45: "N", 46: "M", 47: ".", 48: "⇥", 49: "Space", 50: "`", 51: "⌫",
        53: "esc", 54: "⌘", 55: "⌘", 56: "⇧", 57: "⇪", 58: "⌥", 59: "⌃", 60: "⇧", 61: "⌥", 62: "⌃", 63: "fn",
        96: "F5", 97: "F6", 98: "F7", 99: "F3", 100: "F8", 101: "F9", 103: "F11", 109: "F10", 111: "F12", 117: "⌦",
        115: "Home", 116: "PgUp", 118: "F4", 119: "End", 120: "F2", 121: "PgDn", 122: "F1",
        123: "←", 124: "→", 125: "↓", 126: "↑", 93: "¥", 94: "_", 102: "英数", 104: "かな",
        131: "Launchpad", 160: "Mission Control", 176: "音声入力", 177: "Spotlight", 178: "おやすみモード",
    ]

    /// 上段キーを Fn なしで押したときの機能（Apple のキーボード）。F キーとしてではなく、
    /// 128 以上のキーコード（codes）や NX_SYSDEFINED のメディアキー（media）として届くので、
    /// ヒートマップでは同じ物理キーとして F キーに足す。古い機種の F4（Launchpad）・F5/F6（キーボードの明るさ）も含める。
    struct FKeyFunction {
        let name: String
        let symbol: String
        let codes: [Int]
        let media: [String]
    }

    static let fKeyFunctions: [Int: FKeyFunction] = [
        122: FKeyFunction(name: "画面を暗く", symbol: "sun.min", codes: [], media: ["brightness_down"]),
        120: FKeyFunction(name: "画面を明るく", symbol: "sun.max", codes: [], media: ["brightness_up"]),
        99: FKeyFunction(name: "Mission Control", symbol: "rectangle.3.group", codes: [160], media: []),
        118: FKeyFunction(name: "Spotlight", symbol: "magnifyingglass", codes: [177, 131], media: ["launch_panel"]),
        96: FKeyFunction(name: "音声入力", symbol: "mic", codes: [176], media: ["illumination_down"]),
        97: FKeyFunction(name: "おやすみモード", symbol: "moon", codes: [178], media: ["illumination_up"]),
        98: FKeyFunction(name: "前へ", symbol: "backward", codes: [], media: ["rewind", "previous"]),
        100: FKeyFunction(name: "再生・一時停止", symbol: "playpause", codes: [], media: ["play"]),
        101: FKeyFunction(name: "次へ", symbol: "forward", codes: [], media: ["fast_forward", "next"]),
        109: FKeyFunction(name: "消音", symbol: "speaker.slash", codes: [], media: ["mute"]),
        103: FKeyFunction(name: "音量を下げる", symbol: "speaker.wave.1", codes: [], media: ["volume_down"]),
        111: FKeyFunction(name: "音量を上げる", symbol: "speaker.wave.3", codes: [], media: ["volume_up"]),
    ]

    /// (キーコード, 幅) の行。ヒートマップの描画用。
    static func rows(layout: String) -> [[(Int, CGFloat)]] {
        let fRow: [(Int, CGFloat)] = [(53, 1.2), (122, 1), (120, 1), (99, 1), (118, 1), (96, 1), (97, 1), (98, 1), (100, 1), (101, 1), (109, 1), (103, 1), (111, 1)]
        if layout == "JIS" {
            return [
                fRow,
                [(18, 1), (19, 1), (20, 1), (21, 1), (23, 1), (22, 1), (26, 1), (28, 1), (25, 1), (29, 1), (27, 1), (24, 1), (93, 1), (51, 1.2)],
                [(48, 1.4), (12, 1), (13, 1), (14, 1), (15, 1), (17, 1), (16, 1), (32, 1), (34, 1), (31, 1), (35, 1), (33, 1), (30, 1), (36, 1.2)],
                [(59, 1.7), (0, 1), (1, 1), (2, 1), (3, 1), (5, 1), (4, 1), (38, 1), (40, 1), (37, 1), (41, 1), (39, 1), (42, 1)],
                [(56, 2.2), (6, 1), (7, 1), (8, 1), (9, 1), (11, 1), (45, 1), (46, 1), (43, 1), (47, 1), (44, 1), (94, 1), (60, 1.6)],
                [(57, 1), (58, 1), (55, 1.3), (102, 1.2), (49, 4), (104, 1.2), (54, 1.3), (63, 1), (123, 1), (125, 1), (126, 1), (124, 1)],
            ]
        }
        return [
            fRow,
            [(50, 1), (18, 1), (19, 1), (20, 1), (21, 1), (23, 1), (22, 1), (26, 1), (28, 1), (25, 1), (29, 1), (27, 1), (24, 1), (51, 1.6)],
            [(48, 1.6), (12, 1), (13, 1), (14, 1), (15, 1), (17, 1), (16, 1), (32, 1), (34, 1), (31, 1), (35, 1), (33, 1), (30, 1), (42, 1)],
            [(57, 1.9), (0, 1), (1, 1), (2, 1), (3, 1), (5, 1), (4, 1), (38, 1), (40, 1), (37, 1), (41, 1), (39, 1), (36, 1.8)],
            [(56, 2.4), (6, 1), (7, 1), (8, 1), (9, 1), (11, 1), (45, 1), (46, 1), (43, 1), (47, 1), (44, 1), (60, 2.4)],
            [(63, 1), (59, 1), (58, 1), (55, 1.3), (49, 5), (54, 1.3), (61, 1), (123, 1), (125, 1), (126, 1), (124, 1)],
        ]
    }

    /// "shift+cmd:8" → "⇧⌘C"
    static func shortcut(_ dimKey: String, layout: String) -> String {
        let parts = dimKey.split(separator: ":")
        guard parts.count == 2, let code = Int(parts[1]) else { return dimKey }
        let mods = Set(parts[0].split(separator: "+").map(String.init))
        var s = ""
        if mods.contains("ctrl") { s += "⌃" }
        if mods.contains("opt") { s += "⌥" }
        if mods.contains("shift") { s += "⇧" }
        if mods.contains("cmd") { s += "⌘" }
        return s + key(code, layout: layout)
    }
}
