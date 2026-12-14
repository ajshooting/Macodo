import Charts
import SwiftUI

/// 生活リズム: 曜日×時刻のヒートマップ（1 日あたりの平均）と、時刻ごと・曜日ごとの合計。
struct RhythmView: View {
    @Environment(DataStore.self) private var store
    @State private var metric = "system.active_s"
    @State private var range = 28

    private static let metrics: [(String, String)] = [
        ("system.active_s", "使っていた時間"),
        ("input.keystrokes", "打鍵数"),
        ("input.cursor_m", "カーソル移動距離"),
        ("energy.system_j", "消費電力量"),
        ("net.rx_bytes", "受信量"),
        ("apps.switches", "アプリ切り替え"),
    ]
    private static let ranges: [(Int, String)] = [(28, "直近 4 週"), (84, "直近 12 週"), (365, "直近 1 年"), (0, "全期間")]
    static let weekdays = ["月", "火", "水", "木", "金", "土", "日"]

    private struct Cell: Identifiable {
        var id: Int { day * 24 + hour }
        let day: Int
        let hour: Int
        let value: Double
    }

    var body: some View {
        let unit = store.metrics[metric]?.unit ?? ""
        let (grid, from) = store.weekHourGrid(metric, days: range == 0 ? nil : range)
        let cells = (0..<7).flatMap { d in (0..<24).map { h in Cell(day: d, hour: h, value: grid[d][h]) } }
        let byHour = (0..<24).map { h in (0..<7).reduce(0.0) { $0 + grid[$1][h] } }
        let byDay = (0..<7).map { d in grid[d].reduce(0, +) }
        let total = byHour.reduce(0, +)

        return VStack(alignment: .leading, spacing: 20) {
            HStack {
                Picker("指標", selection: $metric) {
                    ForEach(Self.metrics, id: \.0) { Text($0.1).tag($0.0) }
                }
                .frame(width: 260)
                Picker("期間", selection: $range) {
                    ForEach(Self.ranges, id: \.0) { Text($0.1).tag($0.0) }
                }
                .pickerStyle(.segmented)
                .frame(width: 380)
            }

            if total <= 0 {
                Text("まだデータがありません。1 時間ごとにまとめられるので、しばらく記録すると見えてきます。")
                    .foregroundStyle(.secondary)
            } else {
                Text(Self.summary(byHour: byHour, byDay: byDay))
                    .font(.title3)

                VStack(alignment: .leading, spacing: 6) {
                    Text("曜日 × 時刻（1 日あたりの平均）").font(.headline)
                    Chart(cells) { c in
                        RectangleMark(
                            xStart: .value("開始", Double(c.hour) - 0.46),
                            xEnd: .value("終了", Double(c.hour) + 0.46),
                            y: .value("曜日", Self.weekdays[c.day]),
                            height: .ratio(0.86)
                        )
                        .foregroundStyle(by: .value("量", c.value))
                        .cornerRadius(3)
                    }
                    .chartForegroundStyleScale(range: Gradient(colors: [
                        Color(red: 0.12, green: 0.14, blue: 0.22), Color(red: 0.16, green: 0.38, blue: 0.62),
                        Color(red: 0.2, green: 0.72, blue: 0.62), Color(red: 0.98, green: 0.82, blue: 0.3),
                        Color(red: 0.98, green: 0.4, blue: 0.25),
                    ]))
                    .chartXScale(domain: -0.5...23.5)
                    .chartXAxis {
                        AxisMarks(values: Array(stride(from: 0, through: 23, by: 3))) { v in
                            AxisValueLabel { if let h = v.as(Int.self) { Text("\(h)時") } }
                        }
                    }
                    .chartYScale(domain: Self.weekdays)
                    .chartLegend(.hidden)
                    .frame(height: 260)
                    if let from {
                        Text("\(from.formatted(date: .abbreviated, time: .omitted)) からの記録").font(.caption).foregroundStyle(.secondary)
                    }
                }

                HStack(alignment: .top, spacing: 30) {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("時刻ごと（1 週間あたり）").font(.headline)
                        Chart(Array(byHour.enumerated()), id: \.offset) { h, v in
                            BarMark(x: .value("時", h), y: .value("量", v))
                                .foregroundStyle(Color.accentColor.gradient)
                        }
                        .chartXAxis {
                            AxisMarks(values: Array(stride(from: 0, through: 23, by: 3))) { v in
                                AxisValueLabel { if let h = v.as(Int.self) { Text("\(h)") } }
                            }
                        }
                        .chartYAxis {
                            AxisMarks { v in
                                AxisGridLine()
                                AxisValueLabel { if let d = v.as(Double.self) { Text(Fmt.value(d, unit: unit)) } }
                            }
                        }
                        .frame(height: 170)
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        Text("曜日ごと（1 日あたり）").font(.headline)
                        Chart(Array(byDay.enumerated()), id: \.offset) { d, v in
                            BarMark(x: .value("曜日", Self.weekdays[d]), y: .value("量", v))
                                .foregroundStyle(d >= 5 ? Color.orange.gradient : Color.accentColor.gradient)
                        }
                        .chartXScale(domain: Self.weekdays)
                        .chartYAxis {
                            AxisMarks { v in
                                AxisGridLine()
                                AxisValueLabel { if let d = v.as(Double.self) { Text(Fmt.value(d, unit: unit)) } }
                            }
                        }
                        .frame(height: 170)
                    }
                    .frame(maxWidth: 360)
                }
            }
        }
    }

    /// 活動の中心時刻（24 時間を円とみなした加重平均）と、平日・週末の差から一言。
    static func summary(byHour: [Double], byDay: [Double]) -> String {
        var sx = 0.0, sy = 0.0
        for (h, v) in byHour.enumerated() {
            let a = (Double(h) + 0.5) / 24 * 2 * .pi
            sx += v * cos(a)
            sy += v * sin(a)
        }
        var center = atan2(sy, sx) / (2 * .pi) * 24
        if center < 0 { center += 24 }
        let peak = byHour.enumerated().max { $0.element < $1.element }?.offset ?? 0
        let type: String
        switch center {
        case 4..<11: type = "朝型"
        case 11..<16: type = "昼型"
        case 16..<20: type = "夕方型"
        default: type = "夜型"
        }
        let weekday = byDay.prefix(5).reduce(0, +) / 5
        let weekend = byDay.suffix(2).reduce(0, +) / 2
        let ratio = weekday > 0 ? weekend / weekday : 0
        let week = ratio > 1.2 ? "週末のほうが多め" : (ratio < 0.8 ? "平日のほうが多め" : "平日と週末は同じくらい")
        return String(format: "あなたは %@（活動の中心 %d:%02d ごろ、いちばん多いのは %d 時台）・%@",
                      type, Int(center), Int((center - floor(center)) * 60), peak, week)
    }
}
