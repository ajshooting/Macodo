import Charts
import SwiftUI

/// バッテリーの劣化カーブ（実容量と公称容量）と SSD の健康状態。
struct HealthView: View {
    @Environment(DataStore.self) private var store

    private struct Line: Identifiable {
        let id = UUID()
        let name: String
        let date: Date
        let value: Double
    }

    var body: some View {
        let l = store.latest
        let lines: [Line] = [("実容量（AppleRawMaxCapacity）", "battery.raw_max_mah"), ("公称容量（NominalChargeCapacity）", "battery.nominal_mah"),
                             ("設計容量", "battery.design_mah")]
            .flatMap { name, key in store.series(key, .all).map { Line(name: name, date: $0.date, value: $0.value) } }
        let cols = [GridItem(.adaptive(minimum: 220), spacing: 14)]

        return VStack(alignment: .leading, spacing: 22) {
            Text("バッテリー").font(.title3.bold())
            LazyVGrid(columns: cols, spacing: 14) {
                let health = (l["battery.raw_max_mah"] ?? 0) / max(l["battery.design_mah"] ?? 1, 1) * 100
                StatCard(title: "最大容量（設計比）", value: l["battery.design_mah"] != nil ? String(format: "%.1f %%", health) : "—",
                         icon: "battery.100percent")
                StatCard(title: "充放電サイクル", value: l["battery.cycle_count"].map(Fmt.count) ?? "—", icon: "arrow.triangle.2.circlepath")
                StatCard(title: "AC 駆動 / バッテリー駆動", value: "\(Fmt.duration(store.lifetime["power.ac_s"] ?? 0)) / \(Fmt.duration(store.lifetime["power.battery_s"] ?? 0))",
                         icon: "powerplug")
            }
            VStack(alignment: .leading, spacing: 6) {
                Text("劣化カーブ（1 日ごと）").font(.headline)
                if lines.isEmpty {
                    Text("まだデータがありません（容量は 1 時間ごとに記録されます）").font(.caption).foregroundStyle(.secondary)
                } else {
                    Chart(lines) { p in
                        LineMark(x: .value("日付", p.date), y: .value("mAh", p.value))
                            .foregroundStyle(by: .value("系列", p.name))
                    }
                    .chartYScale(domain: .automatic(includesZero: false))
                    .frame(height: 220)
                }
            }
            Text("SSD（NVMe SMART）").font(.title3.bold())
            LazyVGrid(columns: cols, spacing: 14) {
                StatCard(title: "寿命消費", value: l["ssd.percentage_used"].map { "\(Int($0)) %" } ?? "—", icon: "internaldrive",
                         note: l["ssd.available_spare"].map { "予備領域 \(Int($0)) %" })
                StatCard(title: "総書き込み（出荷時から）", value: l["ssd.lifetime_written_bytes"].map(Fmt.bytes) ?? "—", icon: "square.and.arrow.down")
                StatCard(title: "総読み込み（出荷時から）", value: l["ssd.lifetime_read_bytes"].map(Fmt.bytes) ?? "—", icon: "square.and.arrow.up")
                StatCard(title: "通電時間", value: l["ssd.power_on_hours"].map { Fmt.count($0) + " 時間" } ?? "—", icon: "clock")
                StatCard(title: "不意の電源断", value: l["ssd.unsafe_shutdowns"].map { Fmt.count($0) + " 回" } ?? "—", icon: "bolt.slash")
                StatCard(title: "温度", value: l["ssd.temperature_c"].map { String(format: "%.1f ℃", $0) } ?? "—", icon: "thermometer")
            }
            MetricChart(key: "storage.free_bytes", period: .month)
        }
    }
}
