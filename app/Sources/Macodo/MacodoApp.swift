import AppKit
import SwiftUI

extension Notification.Name {
    /// ダッシュボードを開く（起動時・アプリを再度開いたとき）
    static let macodoOpenDashboard = Notification.Name("macodo.openDashboard")
}

/// 起動と「もう一度開く」（Finder でダブルクリック、`open` の再実行）を受けて、ダッシュボードを出す。
final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        // シーンの準備が終わってから開く
        DispatchQueue.main.async {
            NotificationCenter.default.post(name: .macodoOpenDashboard, object: nil)
        }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        NotificationCenter.default.post(name: .macodoOpenDashboard, object: nil)
        return true
    }

    /// ウィンドウを閉じてもメニューバーに常駐し続ける
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}

@main
struct MacodoApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @State private var store = DataStore()

    init() {
        // 画面を出さずに読み出しだけを確かめる（エージェント・CI 用）: Macodo --selftest
        if CommandLine.arguments.contains("--selftest") {
            MainActor.assumeIsolated { SelfTest.run() }
        }
        if let i = CommandLine.arguments.firstIndex(of: "--snapshot"), i + 1 < CommandLine.arguments.count {
            let dir = CommandLine.arguments[i + 1]
            MainActor.assumeIsolated { Snapshot.run(dir: dir) }
        }
        Agent.handleCommandLine()
    }

    var body: some Scene {
        // 最初のシーンが起動時に開く。ダッシュボードを先に置く。
        Window("Macodo", id: "dashboard") {
            DashboardView()
                .environment(store)
                .frame(minWidth: 900, minHeight: 600)
        }
        .defaultSize(width: 1120, height: 780)

        MenuBarExtra {
            MenuBarView().environment(store)
        } label: {
            MenuBarLabel()
        }
        .menuBarExtraStyle(.window)
    }
}

/// メニューバーのアイコン。アプリが動いている間ずっと存在するので、ダッシュボードを開く通知もここで受ける。
struct MenuBarLabel: View {
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Image(systemName: "gauge.with.dots.needle.67percent")
            .onReceive(NotificationCenter.default.publisher(for: .macodoOpenDashboard)) { _ in
                openWindow(id: "dashboard")
                NSApp.activate()
            }
    }
}
