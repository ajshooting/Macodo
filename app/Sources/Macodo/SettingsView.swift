import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// 設定: 機能ごとのオン/オフ（config.json に書く。デーモンは数秒以内に反映）、保存の設定、エクスポート。
struct SettingsView: View {
    @Environment(DataStore.self) private var store
    @State private var exportMessage: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 24) {
            VStack(alignment: .leading, spacing: 12) {
                Text("常駐と許可").font(.title3.bold())
                SetupView(showsDoneButton: false)
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("記録する機能").font(.title3.bold())
                Text("オフにすると、その間は記録しません（「0」ではなく「記録なし」として扱います）。変更は数秒でデーモンに反映されます。")
                    .font(.callout).foregroundStyle(.secondary)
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
        let on = Binding<Bool>(get: { store.isEnabled(c.id) }, set: { v in
            store.setEnabled(c.id, v)
            // 位置情報が要る機能をオンにしたら、まだ決めていなければその場で許可を求める
            if v, c.permission == "location", LocationAccess.shared.undecided { LocationAccess.shared.request() }
        })
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Text(c.title).font(.headline)
                    Text(badge.0).font(.caption).padding(.horizontal, 6).padding(.vertical, 2)
                        .background(Capsule().fill(badge.1.opacity(0.15))).foregroundStyle(badge.1)
                    if let p = c.permission { Image(systemName: p == "location" ? "location" : "lock").font(.caption).foregroundStyle(.secondary).help(permissionHelp(p)) }
                }
                Text(c.description).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                if let d = c.detail, store.isEnabled(c.id), c.state != "ok" {
                    Text(d).font(.caption).foregroundStyle(.secondary)
                }
                if c.errorCount > 0, let e = c.lastError {
                    Text("エラー \(c.errorCount) 回（最後: \(e)）").font(.caption).foregroundStyle(.red)
                }
                if c.permission == "location", store.isEnabled(c.id) {
                    LocationPermissionView(daemonState: c.state)
                }
            }
            Spacer()
            Toggle("", isOn: on).toggleStyle(.switch).labelsHidden().disabled(!c.toggleable)
                .help(c.toggleable ? "" : "Macodo 自身の負荷の記録はオフにできません")
        }
        .padding(.vertical, 10)
    }

    private func permissionHelp(_ p: String) -> String {
        switch p {
        case "location": return "位置情報サービスの許可が必要（Wi‑Fi のネットワーク名を読むためだけに使い、位置は読みません）"
        default: return "入力監視の許可が必要"
        }
    }
}

/// 位置情報サービスの許可の状態と、許可を求めるボタン（Wi‑Fi ネットワーク別の記録に必要）。
struct LocationPermissionView: View {
    let daemonState: String?
    private var access: LocationAccess { LocationAccess.shared }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(access.text).font(.caption).foregroundStyle(access.granted ? Color.secondary : Color.orange)
            if access.undecided {
                Button("位置情報の利用を許可…") { access.request() }.controlSize(.small)
            } else if !access.granted {
                Text("システム設定の「位置情報サービス」で「Macodo」をオンにしてください。").font(.caption).foregroundStyle(.secondary)
                Button("位置情報サービスの設定を開く") { LocationAccess.openSettings() }.controlSize(.small)
            } else if daemonState == "permission" {
                Text("記録側が許可を確かめ直すまで、最大 1 分かかります。").font(.caption).foregroundStyle(.secondary)
            }
            Text("Wi‑Fi のネットワーク名（SSID）を読むためだけに使います。位置そのものは読みません。")
                .font(.caption).foregroundStyle(.secondary)
        }
        .padding(.top, 2)
    }
}
