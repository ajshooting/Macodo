import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// 設定: 機能ごとのオン/オフ（config.json に書く。デーモンは数秒以内に反映）、保存の設定、エクスポート。
struct SettingsView: View {
    @Environment(DataStore.self) private var store
    @State private var exportMessage: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 24) {
            VStack(alignment: .leading, spacing: 4) {
                Text("記録する機能").font(.title3.bold())
                Text("オフにすると、その間は記録しません（「0」ではなく「記録なし」として扱います）。変更は数秒でデーモンに反映されます。")
                    .font(.callout).foregroundStyle(.secondary)
            }
            if store.collectors.contains(where: { $0.state == "permission" && store.isEnabled($0.id) }) {
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: "lock.shield").foregroundStyle(.orange).font(.title2)
                    VStack(alignment: .leading, spacing: 6) {
                        Text("キーボードとショートカットの記録には「入力監視」の許可が必要です").font(.headline)
                        Text("システム設定 > プライバシーとセキュリティ > 入力監視 で macodod を許可してください。許可すると 1 分以内に記録が始まります。他の機能は許可が無くても記録を続けています。")
                            .font(.callout).fixedSize(horizontal: false, vertical: true)
                        Button("入力監視の設定を開く") {
                            if let u = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") {
                                NSWorkspace.shared.open(u)
                            }
                        }
                    }
                }
                .padding(12)
                .background(RoundedRectangle(cornerRadius: 10).fill(Color.orange.opacity(0.1)))
            }
            VStack(spacing: 0) {
                ForEach(store.collectors) { c in
                    CollectorRowView(c: c)
                    Divider()
                }
            }
            VStack(alignment: .leading, spacing: 10) {
                Text("保存").font(.title3.bold())
                numberRow("値を読む間隔（秒）", ["sample_interval_secs"], 5, 1...60,
                          "ファン回転数や状態を読む間隔。累積値（通信量など）は間隔に関係なく正確です。")
                numberRow("まとめて書き込む間隔（分）", ["flush_every_minutes"], 1, 1...60,
                          "大きくすると SSD への書き込みが減ります（異常終了時に失う範囲は広がります）。")
                numberRow("1 分ごとのデータを残す日数", ["retention", "minute_days"], 30, 2...3650, nil)
                numberRow("1 時間ごとのデータを残す日数", ["retention", "hour_days"], 365, 7...36500, "1 日ごとのデータは無期限に残ります。")
            }
            VStack(alignment: .leading, spacing: 10) {
                Text("データ").font(.title3.bold())
                HStack {
                    Text(Paths.dataDir.path).font(.callout.monospaced()).textSelection(.enabled)
                    Spacer()
                    Button("Finder で表示") { NSWorkspace.shared.activateFileViewerSelecting([Paths.db]) }
                }
                Text("DB サイズ \(Fmt.bytes(Double(store.dbBytes)))・データはこの Mac の外に送信されません。")
                    .font(.callout).foregroundStyle(.secondary)
                HStack {
                    Button("CSV で書き出す…") { export(format: "csv") }
                    Button("JSON で書き出す…") { export(format: "json") }
                    if let m = exportMessage { Text(m).font(.callout).foregroundStyle(.secondary) }
                }
                .disabled(Paths.daemonBinary == nil)
                if Paths.daemonBinary == nil {
                    Text("書き出しには同梱の macodod が必要です（scripts/build-app.sh で作った Macodo.app から起動してください）。")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }

    @ViewBuilder
    private func numberRow(_ title: String, _ path: [String], _ def: Int, _ range: ClosedRange<Int>, _ note: String?) -> some View {
        let binding = Binding<Int>(
            get: { store.configInt(path, default: def) },
            set: { store.setConfigInt(path, min(max($0, range.lowerBound), range.upperBound)) }
        )
        VStack(alignment: .leading, spacing: 2) {
            Stepper(value: binding, in: range) {
                HStack {
                    Text(title)
                    Spacer()
                    Text("\(binding.wrappedValue)").monospacedDigit()
                }
            }
            .frame(maxWidth: 520)
            if let note { Text(note).font(.caption).foregroundStyle(.secondary) }
        }
    }

    /// 1 日ごとの全データを書き出す（`macodod export --res 1d`）。
    private func export(format: String) {
        guard let bin = Paths.daemonBinary else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "macodo-daily.\(format)"
        panel.allowedContentTypes = [format == "csv" ? .commaSeparatedText : .json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let p = Process()
        p.executableURL = bin
        p.arguments = ["export", "--res", "1d", "--format", format, "--out", url.path]
        do {
            try p.run()
            p.waitUntilExit()
            exportMessage = p.terminationStatus == 0 ? "書き出しました: \(url.lastPathComponent)" : "書き出しに失敗しました（\(p.terminationStatus)）"
        } catch {
            exportMessage = "書き出しに失敗しました: \(error.localizedDescription)"
        }
    }
}

struct CollectorRowView: View {
    let c: CollectorRow
    @Environment(DataStore.self) private var store

    private var badge: (String, Color) {
        guard store.isEnabled(c.id) else { return ("オフ", .secondary) }
        switch c.state {
        case "ok": return ("記録中", .green)
        case "permission": return ("権限なし", .orange)
        case "unavailable": return ("この Mac には無い", .secondary)
        case "error": return ("エラー", .red)
        case "crashed": return ("停止（異常）", .red)
        case "disabled": return ("オフ", .secondary)
        default: return ("—", .secondary)
        }
    }

    var body: some View {
        let on = Binding<Bool>(get: { store.isEnabled(c.id) }, set: { store.setEnabled(c.id, $0) })
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Text(c.title).font(.headline)
                    Text(badge.0).font(.caption).padding(.horizontal, 6).padding(.vertical, 2)
                        .background(Capsule().fill(badge.1.opacity(0.15))).foregroundStyle(badge.1)
                    if c.permission != nil { Image(systemName: "lock").font(.caption).foregroundStyle(.secondary).help("入力監視の許可が必要") }
                }
                Text(c.description).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                if let d = c.detail, store.isEnabled(c.id), c.state != "ok" {
                    Text(d).font(.caption).foregroundStyle(.secondary)
                }
                if c.errorCount > 0, let e = c.lastError {
                    Text("エラー \(c.errorCount) 回（最後: \(e)）").font(.caption).foregroundStyle(.red)
                }
            }
            Spacer()
            Toggle("", isOn: on).toggleStyle(.switch).labelsHidden().disabled(!c.toggleable)
                .help(c.toggleable ? "" : "Macodo 自身の負荷の記録はオフにできません")
        }
        .padding(.vertical, 10)
    }
}
