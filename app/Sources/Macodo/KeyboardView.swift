import SwiftUI

/// キーボードのヒートマップ（生涯）、ショートカットのランキング、コピペの回数。
struct KeyboardView: View {
    @Environment(DataStore.self) private var store

    private func lt(_ k: String) -> Double { store.lifetime[k] ?? 0 }

    var body: some View {
        let layout = store.keyboardLayout
        var counts: [Int: Double] = [:]
        for r in store.dims("input.key.presses", limit: 512) {
            if let c = Int(r.key) { counts[c] = r.value }
        }
        var media: [String: Double] = [:]
        for r in store.dims("input.media_key.presses", limit: 64) { media[r.key] = r.value }
        // 上段キーは、F キーとしての回数に Fn なしで押した機能（明るさ・音量など）の回数を足す
        var functionUse: [Int: Double] = [:]
        for (code, f) in Labels.fKeyFunctions {
            functionUse[code] = f.codes.reduce(0) { $0 + (counts[$1] ?? 0) } + f.media.reduce(0) { $0 + (media[$1] ?? 0) }
        }
        var totals = counts
        for (code, n) in functionUse { totals[code, default: 0] += n }
        let top = totals.values.max() ?? 0

        return VStack(alignment: .leading, spacing: 22) {
            VStack(alignment: .leading, spacing: 8) {
                Text("キーボードのヒートマップ（\(layout) 配列・生涯）").font(.headline)
                ForEach(Array(Labels.rows(layout: layout).enumerated()), id: \.offset) { _, row in
                    HStack(spacing: 4) {
                        ForEach(Array(row.enumerated()), id: \.offset) { _, key in
                            let label = Labels.key(key.0, layout: layout)
                            let total = totals[key.0] ?? 0
                            if let f = Labels.fKeyFunctions[key.0] {
                                KeyCap(label: label, count: total, top: top, width: key.1, symbol: f.symbol,
                                       detail: "\(label)（\(f.name)）: \(Fmt.count(total)) 回 — \(label) として \(Fmt.count(counts[key.0] ?? 0)) 回、\(f.name)として \(Fmt.count(functionUse[key.0] ?? 0)) 回")
                            } else {
                                KeyCap(label: label, count: total, top: top, width: key.1)
                            }
                        }
                    }
                }
                Text("色は回数の対数。文字や順序は記録していません（キーの位置ごとの回数だけ）。")
                    .font(.caption).foregroundStyle(.secondary)
            }
            HStack(alignment: .top, spacing: 30) {
                RankingList(title: "ショートカット ランキング", rows: store.dims("input.shortcut.presses", limit: 20), unit: "count",
                            label: { Labels.shortcut($0.key, layout: layout) })
                    .frame(maxWidth: 520)
                VStack(alignment: .leading, spacing: 10) {
                    Text("コピー・カット・ペースト").font(.headline)
                    Grid(alignment: .leading, horizontalSpacing: 18, verticalSpacing: 6) {
                        GridRow { Text("コピー（⌘C）"); Text(Fmt.count(lt("input.copy_count"))).monospacedDigit() }
                        GridRow { Text("カット（⌘X）"); Text(Fmt.count(lt("input.cut_count"))).monospacedDigit() }
                        GridRow { Text("ペースト（⌘V）"); Text(Fmt.count(lt("input.paste_count"))).monospacedDigit() }
                        GridRow { Text("クリップボード更新"); Text(Fmt.count(lt("clipboard.changes"))).monospacedDigit() }
                    }
                    let copies = lt("input.copy_count") + lt("input.cut_count")
                    if copies > 0 {
                        Text(String(format: "1 回のコピーあたり %.2f 回ペースト", lt("input.paste_count") / copies))
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
    }
}

struct KeyCap: View {
    let label: String
    let count: Double
    let top: Double
    let width: CGFloat
    /// 上段キーの機能のアイコン（SF Symbols）
    var symbol: String? = nil
    /// ツールチップ（無ければ「ラベル: 回数」）
    var detail: String? = nil

    var body: some View {
        let t = top > 0 ? log1p(count) / log1p(top) : 0
        VStack(spacing: 1) {
            HStack(spacing: 2) {
                if let symbol { Image(systemName: symbol).font(.system(size: 8)) }
                Text(label).font(.system(size: 11, weight: .semibold)).lineLimit(1).minimumScaleFactor(0.6)
            }
            if count > 0 { Text(Fmt.count(count)).font(.system(size: 8)).foregroundStyle(.secondary).lineLimit(1).minimumScaleFactor(0.5) }
        }
        .frame(width: 38 * width + 4 * (width - 1), height: 38)
        .background(RoundedRectangle(cornerRadius: 5).fill(Color.orange.opacity(0.08 + 0.85 * t)))
        .overlay(RoundedRectangle(cornerRadius: 5).stroke(Color.primary.opacity(0.12)))
        .help(detail ?? "\(label): \(Fmt.count(count)) 回")
    }
}
