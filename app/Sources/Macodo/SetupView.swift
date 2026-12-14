import CoreGraphics
import SwiftUI

/// 初回起動時の案内（置き場所 → 自動起動 → 入力監視）。設定画面からも開ける。
struct SetupView: View {
    @Environment(DataStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @AppStorage("setup.completed") private var completed = false
    @State private var agentState = Agent.state
    @State private var message: String?
    @State private var lastAutoRestart = Date.distantPast
    var showsDoneButton = true

    private var keyboardState: String? { store.collectors.first { $0.id == "keyboard" }?.state }
    private var inputWanted: Bool { store.isEnabled("keyboard") || store.isEnabled("shortcuts") }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if showsDoneButton {
                Text("Macodo へようこそ").font(.largeTitle.bold())
                Text("記録を始めるために、3 つだけ準備します。データはこの Mac の外には送られません。")
                    .foregroundStyle(.secondary)
            }

            step(1, "アプリを「アプリケーション」フォルダに置く", done: Agent.isInApplications) {
                Text("記録を担当するデーモンは、デスクトップなどの保護されたフォルダにあると自動起動できません。")
                if !Agent.isInApplications {
                    Text("今の場所: \(Agent.bundleURL.path)").font(.caption.monospaced()).foregroundStyle(.secondary)
                    Button("アプリケーションフォルダに移動して開き直す") {
                        do { try Agent.moveToApplicationsAndRelaunch() } catch { message = "移動できませんでした: \(error.localizedDescription)" }
                    }
                }
            }

            step(2, "記録をログイン時に自動で始める", done: agentState == .enabled) {
                Text("ログイン項目に登録すると、Mac を再起動しても記録が続き、万一止まっても自動で起き直します。アプリを閉じても記録は続きます。")
                Text(agentState.text).font(.caption).foregroundStyle(.secondary)
                switch agentState {
                case .enabled:
                    EmptyView()
                case .requiresApproval:
                    Button("システム設定の「ログイン項目」を開く") { Agent.openLoginItemsSettings() }
                    Text("「Macodo」をオンにしてください。").font(.caption)
                case .notRegistered, .notFound:
                    Button("自動起動を有効にする") {
                        do {
                            try Agent.register()
                        } catch {
                            message = "登録できませんでした: \(error.localizedDescription)"
                        }
                        agentState = Agent.state
                        if agentState == .requiresApproval { Agent.openLoginItemsSettings() }
                    }
                    .disabled(!Agent.isInApplications)
                }
            }

            step(3, "キーボードの記録を許可する（入力監視）", done: !inputWanted || keyboardState == "ok") {
                Text("打鍵数とショートカットの記録に必要です。記録するのはキーごとの回数だけで、文字や順序は記録しません。許可しなくても、他の記録は続きます。")
                if inputWanted && keyboardState != "ok" {
                    Text("システム設定の「入力監視」で「Macodo」をオンにしてください（記録しているデーモンは Macodo アプリの許可で動きます）。許可したことを検知すると、記録を自動で起動し直します。うまくいかないときは「記録を再起動」を押してください。")
                        .font(.caption).foregroundStyle(.secondary)
                    HStack {
                        Button("入力監視の設定を開く") { Agent.openInputMonitoringSettings() }
                        Button("記録を再起動") {
                            message = Agent.restartDaemon() ? "再起動しました。数秒で反映されます。" : "再起動できませんでした（自動起動が有効か確認してください）"
                        }
                        .disabled(agentState != .enabled)
                    }
                } else if !inputWanted {
                    Text("キーボードとショートカットの記録はオフになっています（設定で変えられます）。").font(.caption).foregroundStyle(.secondary)
                }
            }

            if let message { Text(message).font(.callout).foregroundStyle(.orange) }

            if showsDoneButton {
                HStack {
                    Spacer()
                    Button(completed ? "閉じる" : "はじめる") {
                        completed = true
                        dismiss()
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding(showsDoneButton ? 28 : 0)
        .frame(width: showsDoneButton ? 620 : nil, alignment: .leading)
        .task {
            // 外（システム設定）で変わった状態を拾う
            while !Task.isCancelled {
                agentState = Agent.state
                store.refresh()
                autoRestartIfPermissionGranted()
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    /// デーモンとアプリは同じ「Macodo」の入力監視の許可を使う。アプリ側で許可が見えたのに
    /// デーモンがまだ「権限なし」なら、起動し直して許可を読み直させる（多くても 1 分に 1 回）。
    private func autoRestartIfPermissionGranted() {
        guard inputWanted, keyboardState == "permission", agentState == .enabled,
              Date().timeIntervalSince(lastAutoRestart) > 60, CGPreflightListenEventAccess()
        else { return }
        lastAutoRestart = Date()
        if Agent.restartDaemon() { message = "入力監視の許可を確認したので、記録を起動し直しました。" }
    }

    @ViewBuilder
    private func step(_ n: Int, _ title: String, done: Bool, @ViewBuilder content: () -> some View) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: done ? "checkmark.circle.fill" : "\(n).circle")
                .font(.title)
                .foregroundStyle(done ? Color.green : Color.accentColor)
            VStack(alignment: .leading, spacing: 6) {
                Text(title).font(.headline)
                content().font(.callout).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}
