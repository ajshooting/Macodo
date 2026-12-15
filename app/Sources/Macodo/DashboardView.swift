import AppKit
import SwiftUI

enum Page: String, CaseIterable, Identifiable {
    case odometer = "オドメーター"
    case charts = "時系列"
    case rhythm = "生活リズム"
    case keyboard = "キーボード"
    case devices = "アプリ・デバイス"
    case lid = "フタの角度"
    case temps = "温度マップ"
    case live = "ライブセンサー"
    case health = "バッテリー・SSD"
    case events = "イベント"
    case settings = "設定"

    var id: String { rawValue }

    var icon: String {
        switch self {
        case .odometer: return "gauge.with.dots.needle.67percent"
        case .charts: return "chart.xyaxis.line"
        case .rhythm: return "calendar.day.timeline.left"
        case .lid: return "laptopcomputer"
        case .temps: return "thermometer.variable.and.figure"
        case .live: return "gyroscope"
        case .keyboard: return "keyboard"
        case .devices: return "macwindow.on.rectangle"
        case .health: return "battery.75percent"
        case .events: return "list.bullet.rectangle"
        case .settings: return "gearshape"
        }
    }
}

struct DashboardView: View {
    @Environment(DataStore.self) private var store
    @State private var page: Page? = .odometer
    @AppStorage("setup.completed") private var setupCompleted = false
    @State private var showSetup = false
    @State private var agentState = Agent.state

    var body: some View {
        NavigationSplitView {
            List(Page.allCases, selection: $page) { p in
                Label(p.rawValue, systemImage: p.icon).tag(p)
            }
            .navigationSplitViewColumnWidth(min: 170, ideal: 190)
        } detail: {
            VStack(spacing: 0) {
                if store.recordingStalled || store.notice != nil {
                    HStack {
                        Image(systemName: "exclamationmark.octagon.fill").foregroundStyle(.red)
                        Text(store.notice ?? "記録が止まっています（最終書き込み \(store.lastFlush.map(Fmt.ago) ?? "—")）。")
                        Spacer()
                        Button("記録を起動し直す") {
                            try? Agent.reregister()
                            store.refresh()
                        }
                    }
                    .padding(10)
                    .background(Color.red.opacity(0.12))
                }
                if agentState != .enabled {
                    HStack {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                        Text("記録の自動起動が有効になっていません（\(agentState.text)）。")
                        Spacer()
                        Button("準備を開く") { showSetup = true }
                    }
                    .padding(10)
                    .background(Color.orange.opacity(0.12))
                }
                if let e = store.error {
                    Text(e)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(10)
                        .background(Color.red.opacity(0.12))
                }
                ScrollView {
                    Group {
                        switch page ?? .odometer {
                        case .odometer: OdometerView()
                        case .charts: ChartsView()
                        case .rhythm: RhythmView()
                        case .lid: LidAngleView()
                        case .temps: TempMapView()
                        case .live: LiveSensorView()
                        case .keyboard: KeyboardView()
                        case .devices: DevicesView()
                        case .health: HealthView()
                        case .events: EventsView()
                        case .settings: SettingsView()
                        }
                    }
                    .padding(20)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .navigationTitle(page?.rawValue ?? "Macodo")
        }
        .task {
            while !Task.isCancelled {
                store.refresh()
                try? await Task.sleep(for: .seconds(30))
            }
        }
        // 開いている間だけ Dock と Cmd+Tab に出す（閉じたらメニューバーだけに戻る）
        .onAppear {
            NSApp.setActivationPolicy(.regular)
            NSApp.activate()
            agentState = Agent.state
            if !setupCompleted { showSetup = true }
        }
        .sheet(isPresented: $showSetup, onDismiss: { agentState = Agent.state }) {
            SetupView().environment(store)
        }
        .onDisappear { NSApp.setActivationPolicy(.accessory) }
    }
}

/// 数字 1 つのカード。
struct StatCard: View {
    let title: String
    let value: String
    let icon: String
    var note: String? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(title, systemImage: icon).font(.subheadline).foregroundStyle(.secondary)
            Text(value).font(.system(size: 26, weight: .semibold, design: .rounded)).monospacedDigit()
                .lineLimit(1).minimumScaleFactor(0.6)
            if let note { Text(note).font(.caption).foregroundStyle(.secondary) }
        }
        .frame(maxWidth: .infinity, minHeight: 92, alignment: .topLeading)
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))
    }
}

/// ランキング（横棒）。
struct RankingList: View {
    let title: String
    let rows: [DimRow]
    let unit: String
    var label: (DimRow) -> String = { $0.label?.isEmpty == false ? $0.label! : $0.key }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.headline)
            if rows.isEmpty {
                Text("まだデータがありません（内訳は 1 時間ごとに書き込まれます）").font(.caption).foregroundStyle(.secondary)
            }
            let top = rows.map(\.value).max() ?? 1
            ForEach(rows) { r in
                HStack(spacing: 8) {
                    Text(label(r)).lineLimit(1).truncationMode(.middle).frame(width: 220, alignment: .leading)
                    GeometryReader { g in
                        RoundedRectangle(cornerRadius: 3).fill(Color.accentColor.opacity(0.7))
                            .frame(width: max(2, g.size.width * r.value / max(top, 1e-9)))
                    }
                    .frame(height: 12)
                    Text(Fmt.value(r.value, unit: unit)).monospacedDigit().frame(width: 110, alignment: .trailing)
                }
                .font(.callout)
            }
        }
    }
}
