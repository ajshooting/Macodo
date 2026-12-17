import Charts
import SwiftUI

/// アプリと周辺機器の「相棒ランキング」、音量の分布。
struct DevicesView: View {
    @Environment(DataStore.self) private var store

    var body: some View {
        let volume = store.dims("audio.volume_s", limit: 20).sorted { $0.key < $1.key }
        return VStack(alignment: .leading, spacing: 26) {
            HStack(alignment: .top, spacing: 30) {
                RankingList(title: "前面にいた時間（アプリ）", rows: store.dims("apps.app.active_s", limit: 15), unit: "s")
                RankingList(title: "打鍵数（アプリ別）", rows: store.dims("input.app.keystrokes", limit: 15), unit: "count")
            }
            HStack(alignment: .top, spacing: 30) {
                RankingList(title: "起動した回数（アプリ）", rows: store.dims("apps.app.launches", limit: 15), unit: "count")
                RankingList(title: "USB 機器（接続時間）", rows: store.dims("usb.dev.connected_s", limit: 15), unit: "s")
            }
            HStack(alignment: .top, spacing: 30) {
                RankingList(title: "外部ディスプレイ", rows: store.dims("display.dev.connected_s", limit: 10), unit: "s")
                RankingList(title: "音声出力デバイス", rows: store.dims("audio.dev.playing_s", limit: 10), unit: "s")
            }
            if store.isEnabled("wifi") || !wifiTime.isEmpty {
                HStack(alignment: .top, spacing: 30) {
                    RankingList(title: "Wi‑Fi ネットワーク（通信量）", rows: wifiBytes, unit: "bytes")
                    RankingList(title: "Wi‑Fi ネットワーク（接続時間）", rows: wifiTime, unit: "s")
                }
            }
            HStack(alignment: .top, spacing: 30) {
                RankingList(title: "マイク", rows: store.dims("mic.dev.active_s", limit: 10), unit: "s")
                RankingList(title: "カメラ", rows: store.dims("camera.dev.active_s", limit: 10), unit: "s")
            }
            VStack(alignment: .leading, spacing: 8) {
                Text("再生中の音量の分布").font(.headline)
                Chart(volume) { r in
                    BarMark(x: .value("音量", volumeLabel(r.key)), y: .value("時間", r.value / 3600))
                }
                .chartYAxisLabel("時間")
                .frame(height: 180)
            }
        }
    }

    private var wifiTime: [DimRow] { store.dims("wifi.ssid.connected_s", limit: 10) }

    /// SSID ごとの受信 + 送信
    private var wifiBytes: [DimRow] {
        var sum: [String: Double] = [:]
        for k in ["wifi.ssid.rx_bytes", "wifi.ssid.tx_bytes"] {
            for r in store.dims(k, limit: 100) { sum[r.key, default: 0] += r.value }
        }
        return sum.map { DimRow(key: $0.key, label: nil, value: $0.value) }.sorted { $0.value > $1.value }.prefix(10).map { $0 }
    }

    private func volumeLabel(_ k: String) -> String {
        switch k {
        case "muted": return "ミュート"
        case "fixed": return "固定"
        default: return (Int(k).map { "\($0)%〜" }) ?? k
        }
    }
}
