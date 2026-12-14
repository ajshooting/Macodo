import AppKit
import SwiftUI

@main
struct MacodoApp: App {
    @State private var store = DataStore()

    init() {
        // 画面を出さずに読み出しだけを確かめる（エージェント・CI 用）: Macodo --selftest
        if CommandLine.arguments.contains("--selftest") {
            MainActor.assumeIsolated { SelfTest.run() }
        }
    }

    var body: some Scene {
        MenuBarExtra {
            MenuBarView().environment(store)
        } label: {
            Image(systemName: "gauge.with.dots.needle.67percent")
        }
        .menuBarExtraStyle(.window)

        Window("Macodo", id: "dashboard") {
            DashboardView()
                .environment(store)
                .frame(minWidth: 900, minHeight: 600)
        }
        .defaultSize(width: 1120, height: 780)
    }
}
