import SwiftUI

/// フタの角度: 今の角度（横から見た MacBook）と、10° ごとの使用時間の分布（扇形）。
struct LidAngleView: View {
    @Environment(DataStore.self) private var store
    @State private var liveAngle: Double?

    var body: some View {
        // "000"〜"180" の区間ごとの秒数
        var buckets: [Int: Double] = [:]
        for r in store.dims("lid.angle_s", limit: 40) {
            if let b = Int(r.key) { buckets[b] = r.value }
        }
        let total = buckets.values.reduce(0, +)
        let mean = total > 0 ? buckets.reduce(0.0) { $0 + (Double($1.key) + 5) * $1.value } / total : nil
        let favorite = buckets.max { $0.value < $1.value }?.key
        let current = liveAngle ?? store.latest["lid.angle_deg"]

        return VStack(alignment: .leading, spacing: 22) {
            HStack(alignment: .top, spacing: 40) {
                VStack(alignment: .leading, spacing: 8) {
                    Text("いまの角度").font(.headline)
                    LaptopSideView(angle: current ?? mean ?? 110)
                        .frame(width: 300, height: 220)
                    Text(current.map { String(format: "%.0f°", $0) } ?? "—")
                        .font(.system(size: 44, weight: .semibold, design: .rounded)).monospacedDigit()
                }
                VStack(alignment: .leading, spacing: 8) {
                    Text("どの角度で使っているか（生涯）").font(.headline)
                    AngleFanChart(buckets: buckets)
                        .frame(width: 460, height: 260)
                    if total > 0 {
                        Text("いちばん長いのは \(favorite ?? 0)〜\((favorite ?? 0) + 10)°・平均 \(String(format: "%.0f", mean ?? 0))°・合計 \(Fmt.duration(total))")
                            .foregroundStyle(.secondary)
                    } else {
                        Text("まだデータがありません（1 時間ごとに書き込まれます）").foregroundStyle(.secondary)
                    }
                }
            }
            let cols = [GridItem(.adaptive(minimum: 200), spacing: 14)]
            LazyVGrid(columns: cols, spacing: 14) {
                StatCard(title: "フタを開けた回数", value: Fmt.count(store.lifetime["lid.open_count"] ?? 0) + " 回", icon: "laptopcomputer")
                StatCard(title: "閉じたまま稼働", value: Fmt.duration(store.lifetime["lid.closed_awake_s"] ?? 0), icon: "laptopcomputer.slash")
                StatCard(title: "平均の角度", value: mean.map { String(format: "%.0f°", $0) } ?? "—", icon: "angle")
            }
        }
        .task {
            guard let reader = LidAngleReader() else { return }
            defer { reader.close() }
            while !Task.isCancelled {
                if let a = reader.read() { liveAngle = a }
                try? await Task.sleep(for: .milliseconds(40))
            }
        }
    }
}

/// 横から見た MacBook。本体は水平、ヒンジ（左端）を中心にフタを `angle` 度だけ開く。
struct LaptopSideView: View {
    let angle: Double

    var body: some View {
        Canvas { ctx, size in
            let hinge = CGPoint(x: size.width * 0.3, y: size.height * 0.86)
            let baseLen = size.width * 0.62
            // 目盛り（+14）まで枠に収まる長さ（後ろに倒れた分だけ左に場所が要る）
            let back = -cos(angle * .pi / 180)
            let lidLen = min(baseLen * 0.96, hinge.y - 18, back > 0.05 ? (hinge.x - 18) / back : .infinity)
            // 本体
            var base = Path()
            base.addRoundedRect(in: CGRect(x: hinge.x, y: hinge.y, width: baseLen, height: 10), cornerSize: CGSize(width: 4, height: 4))
            ctx.fill(base, with: .color(Color.gray.opacity(0.75)))
            // 角度の目盛り（0〜180°）
            for a in stride(from: 0.0, through: 180.0, by: 30.0) {
                let r = a * .pi / 180
                let p1 = CGPoint(x: hinge.x + cos(r) * (lidLen + 6), y: hinge.y - sin(r) * (lidLen + 6))
                let p2 = CGPoint(x: hinge.x + cos(r) * (lidLen + 14), y: hinge.y - sin(r) * (lidLen + 14))
                var t = Path()
                t.move(to: p1)
                t.addLine(to: p2)
                ctx.stroke(t, with: .color(.secondary.opacity(0.5)), lineWidth: 1)
            }
            // 開いた範囲の扇
            ctx.fill(wedge(center: hinge, radius: 34, from: 0, to: angle), with: .color(Color.accentColor.opacity(0.18)))
            // フタ（本体の上面から角度だけ起こす）
            let r = angle * .pi / 180
            let tip = CGPoint(x: hinge.x + cos(r) * lidLen, y: hinge.y - sin(r) * lidLen)
            var lid = Path()
            lid.move(to: hinge)
            lid.addLine(to: tip)
            ctx.stroke(lid, with: .color(Color.primary.opacity(0.85)), style: StrokeStyle(lineWidth: 8, lineCap: .round))
            // 画面側（内側）に色を付ける
            let n = CGPoint(x: sin(r) * 5, y: cos(r) * 5)
            var screen = Path()
            screen.move(to: CGPoint(x: hinge.x + n.x + cos(r) * 8, y: hinge.y + n.y - sin(r) * 8))
            screen.addLine(to: CGPoint(x: tip.x + n.x - cos(r) * 8, y: tip.y + n.y + sin(r) * 8))
            ctx.stroke(screen, with: .color(Color.accentColor), lineWidth: 3)
        }
    }
}

/// 10° ごとの使用時間を、ヒンジを中心とした扇形の長さで表す。
struct AngleFanChart: View {
    let buckets: [Int: Double]

    var body: some View {
        Canvas { ctx, size in
            let center = CGPoint(x: size.width / 2, y: size.height - 18)
            let maxR = min(size.width / 2, size.height) - 26
            let top = buckets.values.max() ?? 0
            // 目安の円と角度
            for f in [0.33, 0.66, 1.0] {
                var c = Path()
                c.addLines(arcPoints(center: center, radius: maxR * f, from: 0, to: 180))
                ctx.stroke(c, with: .color(.secondary.opacity(0.25)), lineWidth: 1)
            }
            for a in stride(from: 0, through: 180, by: 30) {
                let r = Double(a) * .pi / 180
                // 0°（閉じた）を右、180° を左に置く
                let p = CGPoint(x: center.x + cos(r) * (maxR + 12), y: center.y - sin(r) * (maxR + 12))
                ctx.draw(Text("\(a)°").font(.caption2).foregroundStyle(.secondary), at: p)
            }
            guard top > 0 else { return }
            for (b, v) in buckets {
                let len = maxR * sqrt(v / top) // 面積が時間に比例するように
                let w = wedge(center: center, radius: len, from: Double(b), to: Double(min(b + 10, 180)))
                let t = v / top
                let color = Color(hue: 0.6 - 0.55 * t, saturation: 0.75, brightness: 0.95)
                ctx.fill(w, with: .color(color.opacity(0.85)))
                ctx.stroke(w, with: .color(.black.opacity(0.15)), lineWidth: 0.5)
            }
        }
    }
}

/// 数学の角度（0° = 右、90° = 上）で円弧上の点を並べる。SwiftUI の addArc の向きの取り違えを避けるため。
func arcPoints(center: CGPoint, radius: Double, from: Double, to: Double, steps: Int = 24) -> [CGPoint] {
    (0...steps).map { i in
        let a = (from + (to - from) * Double(i) / Double(steps)) * .pi / 180
        return CGPoint(x: center.x + cos(a) * radius, y: center.y - sin(a) * radius)
    }
}

/// 中心から from°〜to° の扇形。
func wedge(center: CGPoint, radius: Double, from: Double, to: Double) -> Path {
    var p = Path()
    p.move(to: center)
    p.addLines([center] + arcPoints(center: center, radius: radius, from: from, to: to))
    p.closeSubpath()
    return p
}
