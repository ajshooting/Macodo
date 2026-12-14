import AppKit
import SwiftUI

/// メニューバーのポップオーバー: 稼働状態と今日の簡単な統計。
struct MenuBarView: View {
    @Environment(DataStore.self) private var store
    @Environment(\.openWindow) private var openWindow

    private func t(_ k: String) -> Double { store.today[k] ?? 0 }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Circle().fill(store.daemonAlive ? Color.green : Color.red).frame(width: 9, height: 9)
                Text(store.daemonAlive ? "記録中" : (store.recordingStalled ? "記録が止まっています" : "デーモン停止中")).font(.headline)
                Spacer()
                if let f = store.lastFlush {
                    Text("最終書き込み \(Fmt.ago(f))").font(.caption).foregroundStyle(.secondary)
                }
            }
            if let e = store.error {
                Text(e).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
            if Agent.state != .enabled {
                Text("自動起動が有効になっていません。ダッシュボードの「準備」から設定できます。")
                    .font(.caption).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
            Divider()
            Text("今日").font(.subheadline).foregroundStyle(.secondary)
            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 6) {
                row("起きていた時間", Fmt.duration(t("system.awake_s")))
                row("打鍵", Fmt.count(t("input.keystrokes")))
                row("クリック", Fmt.count(t("input.clicks_left") + t("input.clicks_right") + t("input.clicks_other")))
                row("カーソル移動", Fmt.distance(t("input.cursor_m")))
                row("消費電力量", Fmt.energy(t("energy.system_j")))
                row("通信量", Fmt.bytes(t("net.rx_bytes") + t("net.tx_bytes")))
                row("SSD 書き込み", Fmt.bytes(t("disk.write_bytes")))
            }
            Divider()
            HStack {
                Text("Macodo の CPU（今日）\(Fmt.value(t("macodo.cpu_us"), unit: "us"))")
                Spacer()
                Text("DB \(Fmt.bytes(Double(store.dbBytes)))")
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            HStack {
                Button("ダッシュボードを開く") {
                    openWindow(id: "dashboard")
                    NSApp.activate()
                }
                .keyboardShortcut(.defaultAction)
                Spacer()
                Button("終了") { NSApp.terminate(nil) }
            }
        }
        .padding(14)
        .frame(width: 330)
        .task { store.refresh() }
    }

    @ViewBuilder
    private func row(_ title: String, _ value: String) -> some View {
        GridRow {
            Text(title).foregroundStyle(.secondary)
            Text(value).monospacedDigit()
        }
    }
}
