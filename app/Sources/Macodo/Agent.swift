import AppKit
import Foundation
import ServiceManagement

/// 記録デーモンの常駐（SMAppService のログイン項目）と、アプリの置き場所。
///
/// - デーモンは Macodo.app/Contents/MacOS/macodod。plist は Contents/Library/LaunchAgents/app.macodo.agent.plist
/// - launchd から起動するデーモンは ~/Desktop などの保護フォルダにあると動かない（docs/PLATFORM-NOTES.md）。
///   なので登録は /Applications に置いてから行う。
enum Agent {
    static let label = "app.macodo.agent"
    static let plistName = "app.macodo.agent.plist"

    static var service: SMAppService { SMAppService.agent(plistName: plistName) }

    enum State: Equatable {
        case enabled, requiresApproval, notRegistered, notFound

        var text: String {
            switch self {
            case .enabled: return "自動起動: 有効"
            case .requiresApproval: return "自動起動: システム設定での許可待ち"
            case .notRegistered: return "自動起動: 未登録"
            case .notFound: return "自動起動: 設定ファイルが見つかりません（scripts/build-app.sh で作ったアプリか確認）"
            }
        }
    }

    static var state: State {
        switch service.status {
        case .enabled: return .enabled
        case .requiresApproval: return .requiresApproval
        case .notFound: return .notFound
        default: return .notRegistered
        }
    }

    static func register() throws { try service.register() }

    static func unregister() throws { try service.unregister() }

    /// 登録し直す（署名が変わって起動制約に合わなくなったデーモンを、新しい署名で起動できるようにする）。
    static func reregister() throws {
        try? service.unregister()
        // launchd からジョブが消えるのを待ってから登録する（残っていると古い起動制約が引き継がれることがある）
        for _ in 0..<20 where jobExists() {
            Thread.sleep(forTimeInterval: 0.5)
        }
        try service.register()
    }

    /// launchd にジョブがあるか（`launchctl print gui/<uid>/app.macodo.agent`）
    static func jobExists() -> Bool {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        p.arguments = ["print", "gui/\(getuid())/\(label)"]
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        do {
            try p.run()
            p.waitUntilExit()
            return p.terminationStatus == 0
        } catch {
            return false
        }
    }

    static func openLoginItemsSettings() { SMAppService.openSystemSettingsLoginItems() }

    static func openInputMonitoringSettings() {
        if let u = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") {
            NSWorkspace.shared.open(u)
        }
    }

    /// デーモンを再起動する（入力監視を許可したあとに反映させる）。最後の分まで書いてから入れ替わる。
    @discardableResult
    static func restartDaemon() -> Bool {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        p.arguments = ["kickstart", "-k", "gui/\(getuid())/\(label)"]
        do {
            try p.run()
            p.waitUntilExit()
            return p.terminationStatus == 0
        } catch {
            return false
        }
    }

    // MARK: - 置き場所

    static var bundleURL: URL { Bundle.main.bundleURL }

    static var isInApplications: Bool {
        let p = bundleURL.path
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return p.hasPrefix("/Applications/") || p.hasPrefix(home + "/Applications/")
    }

    static let destination = URL(fileURLWithPath: "/Applications/Macodo.app")

    /// /Applications にコピーして開き直す（古いものがあればゴミ箱へ）。
    static func moveToApplicationsAndRelaunch() throws {
        let fm = FileManager.default
        if fm.fileExists(atPath: destination.path) {
            try fm.trashItem(at: destination, resultingItemURL: nil)
        }
        try fm.copyItem(at: bundleURL, to: destination)
        let cfg = NSWorkspace.OpenConfiguration()
        cfg.createsNewApplicationInstance = true
        NSWorkspace.shared.openApplication(at: destination, configuration: cfg) { _, _ in
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }

    /// コマンドラインからの操作（エージェント・スクリプト用）。処理したら終了する。
    /// `Macodo --agent-status | --register-agent | --unregister-agent`
    static func handleCommandLine() {
        let args = CommandLine.arguments
        func done(_ s: String, _ code: Int32 = 0) -> Never {
            print(s)
            exit(code)
        }
        if args.contains("--agent-status") {
            done("\(state)  app=\(bundleURL.path)")
        }
        if args.contains("--register-agent") {
            guard isInApplications else { done("ERROR: /Applications に置いてから登録してください（今: \(bundleURL.path)）", 1) }
            do {
                try register()
                done("registered: \(state)")
            } catch {
                done("ERROR: \(error.localizedDescription) (\(state))", 1)
            }
        }
        if args.contains("--unregister-agent") {
            do {
                try unregister()
                done("unregistered: \(state)")
            } catch {
                done("ERROR: \(error.localizedDescription)", 1)
            }
        }
    }
}
