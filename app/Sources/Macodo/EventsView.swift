import SwiftUI

struct EventsView: View {
    @Environment(DataStore.self) private var store

    private static let names: [String: String] = [
        "boot": "起動", "daemon_start": "記録開始", "daemon_stop": "記録停止", "sleep": "スリープ", "wake": "復帰",
        "lock": "ロック", "unlock": "ロック解除", "ac_connect": "電源接続", "ac_disconnect": "電源切断",
        "lid_open": "フタを開けた", "lid_close": "フタを閉じた", "thermal": "熱の状態", "collector_on": "機能オン",
        "collector_off": "機能オフ", "keyboard_layout": "キーボード配列", "display_connect": "ディスプレイ接続",
        "display_disconnect": "ディスプレイ切断", "mic_on": "マイク使用開始", "mic_off": "マイク使用終了",
        "camera_on": "カメラ使用開始", "camera_off": "カメラ使用終了", "ssd_warning": "SSD の警告",
        "usb_connect": "USB 接続", "usb_disconnect": "USB 切断",
    ]

    var body: some View {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd HH:mm:ss"
        return VStack(alignment: .leading, spacing: 6) {
            Text("最近の出来事（新しい順に 50 件）").foregroundStyle(.secondary)
            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 6) {
                ForEach(store.events) { e in
                    GridRow {
                        Text(f.string(from: e.date)).monospacedDigit().foregroundStyle(.secondary)
                        Text(Self.names[e.kind] ?? e.kind)
                        Text(e.detail ?? "").foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            }
        }
    }
}
