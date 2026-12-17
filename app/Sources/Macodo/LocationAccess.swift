import AppKit
import CoreLocation
import Observation

/// 位置情報サービスの許可。Wi‑Fi のネットワーク名（SSID）を読むためだけに使い、位置そのものは読まない。
/// macOS は SSID を位置情報として扱うので、許可が無いと SSID が読めない。
/// 記録しているデーモン（同じ Macodo.app の中の macodod）が読めるかも、この「Macodo」の許可で決まる。
@Observable
@MainActor
final class LocationAccess: NSObject, CLLocationManagerDelegate {
    static let shared = LocationAccess()

    private(set) var status: CLAuthorizationStatus
    @ObservationIgnored private let manager: CLLocationManager

    private override init() {
        let m = CLLocationManager()
        manager = m
        status = m.authorizationStatus
        super.init()
        m.delegate = self
    }

    var granted: Bool { status == .authorizedAlways }
    var undecided: Bool { status == .notDetermined }

    var text: String {
        switch status {
        case .authorizedAlways: return "位置情報サービス: 許可されています"
        case .notDetermined: return "位置情報サービス: まだ許可を求めていません"
        case .denied: return "位置情報サービス: 許可されていません"
        case .restricted: return "位置情報サービス: 制限されています（管理者の設定など）"
        @unknown default: return "位置情報サービス: 不明な状態"
        }
    }

    /// 許可を求めるダイアログを出す（まだ決めていないときだけ出る）。
    func request() {
        manager.requestWhenInUseAuthorization()
    }

    static func openSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices") {
            NSWorkspace.shared.open(url)
        }
    }

    // CLLocationManager を作ったスレッド（メイン）で呼ばれる
    nonisolated func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        let s = manager.authorizationStatus
        MainActor.assumeIsolated { self.status = s }
    }
}
