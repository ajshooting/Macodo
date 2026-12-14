import Charts
import SwiftUI

/// 時系列と相関: 期間を選び、最大 4 つの指標を上下に並べて同じ時間軸で見る。
struct ChartsView: View {
    @Environment(DataStore.self) private var store
    @State private var period: Period = .today
    @AppStorage("charts.selected") private var selectedRaw = "energy.system_w,fan.rpm,input.keystrokes"

    private var selected: [String] { selectedRaw.split(separator: ",").map(String.init).filter { !$0.isEmpty } }

    private func toggle(_ key: String) {
        var s = selected
        if let i = s.firstIndex(of: key) {
            s.remove(at: i)
        } else {
            s.append(key)
            if s.count > 4 { s.removeFirst() }
        }
        selectedRaw = s.joined(separator: ",")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Picker("期間", selection: $period) {
                    ForEach(Period.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .frame(width: 380)
                Spacer()
                Menu("指標を選ぶ（最大 4 つ）") {
                    let groups = Dictionary(grouping: store.metrics.values.filter { $0.dimKind == nil }, by: \.collector)
                    ForEach(groups.keys.sorted(), id: \.self) { c in
                        Section(store.collectors.first { $0.id == c }?.title ?? c) {
                            ForEach(groups[c]!.map(\.key).sorted(), id: \.self) { k in
                                Button {
                                    toggle(k)
                                } label: {
                                    if selected.contains(k) { Label(Labels.name(k), systemImage: "checkmark") } else { Text(Labels.name(k)) }
                                }
                            }
                        }
                    }
                }
                .frame(width: 220)
            }
            ForEach(selected, id: \.self) { key in
                MetricChart(key: key, period: period)
            }
            Text("カウンタは区間ごとの量、瞬間値は平均（薄い帯は最小〜最大）。今日 = 5 分、7 日・30 日 = 1 時間、1 年・全期間 = 1 日ごと。")
                .font(.caption).foregroundStyle(.secondary)
        }
    }
}

struct MetricChart: View {
    let key: String
    let period: Period
    @Environment(DataStore.self) private var store

    private var domain: ClosedRange<Date> {
        let now = Date()
        switch period {
        case .today: return Calendar.current.startOfDay(for: now)...now
        case .week: return now.addingTimeInterval(-7 * 86_400)...now
        case .month: return now.addingTimeInterval(-30 * 86_400)...now
        case .year: return now.addingTimeInterval(-365 * 86_400)...now
        case .all: return now.addingTimeInterval(-365 * 86_400)...now
        }
    }

    private var barUnit: Calendar.Component {
        switch period {
        case .today: return .minute
        case .week, .month: return .hour
        case .year, .all: return .day
        }
    }

    var body: some View {
        let info = store.metrics[key]
        let unit = info?.unit ?? ""
        let gauge = info?.isGauge ?? false
        let pts = store.series(key, period)
        let summary: String = {
            guard !pts.isEmpty else { return "データなし" }
            if gauge {
                let avg = pts.map(\.value).reduce(0, +) / Double(pts.count)
                let mx = pts.compactMap(\.hi).max() ?? avg
                return "平均 \(Fmt.value(avg, unit: unit))・最大 \(Fmt.value(mx, unit: unit))"
            }
            return "合計 \(Fmt.value(pts.map(\.value).reduce(0, +), unit: unit))"
        }()
        let xDomain: ClosedRange<Date> = period == .all ? ((pts.first?.date ?? Date())...Date()) : domain

        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(Labels.name(key)).font(.headline)
                Spacer()
                Text(summary).foregroundStyle(.secondary).monospacedDigit()
            }
            Chart(pts) { p in
                if gauge {
                    if let lo = p.lo, let hi = p.hi {
                        AreaMark(x: .value("時刻", p.date), yStart: .value("最小", lo), yEnd: .value("最大", hi))
                            .foregroundStyle(Color.accentColor.opacity(0.15))
                    }
                    LineMark(x: .value("時刻", p.date), y: .value("値", p.value))
                } else {
                    BarMark(x: .value("時刻", p.date, unit: barUnit), y: .value("値", p.value))
                }
            }
            .chartXScale(domain: xDomain)
            .chartYAxis {
                AxisMarks { v in
                    AxisGridLine()
                    AxisValueLabel {
                        if let d = v.as(Double.self) { Text(Fmt.value(d, unit: unit)) }
                    }
                }
            }
            .frame(height: 170)
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.04)))
    }
}
