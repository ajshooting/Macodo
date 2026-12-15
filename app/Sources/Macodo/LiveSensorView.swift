import AppKit
import SceneKit
import SwiftUI
import simd

/// リアルタイム 3D 姿勢 + フタ角度連動の SceneKit シーン。
final class LiveAttitudeScene {
    let scene = SCNScene()
    let cameraNode = SCNNode()
    private let laptopRoot = SCNNode()
    private let lid = SCNNode()

    init(lidAngle: Double = 110) {
        let W: Float = SensorLayout.width
        let D: Float = SensorLayout.depth
        let H: Float = SensorLayout.height
        let LD: Float = SensorLayout.lidDepth

        scene.background.contents = NSColor(calibratedWhite: 0.09, alpha: 1)

        func box(_ w: Float, _ h: Float, _ d: Float, _ color: NSColor, alpha: CGFloat = 1, chamfer: CGFloat = 0.05) -> SCNNode {
            let g = SCNBox(width: CGFloat(w), height: CGFloat(h), length: CGFloat(d), chamferRadius: chamfer)
            let m = SCNMaterial()
            m.diffuse.contents = color
            m.transparency = alpha
            if alpha < 1 { m.writesToDepthBuffer = false }
            g.materials = [m]
            return SCNNode(geometry: g)
        }
        func put(_ n: SCNNode, _ x: Float, _ y: Float, _ z: Float, parent: SCNNode? = nil) {
            n.position = SCNVector3(x, y, z)
            (parent ?? scene.rootNode).addChildNode(n)
        }

        // 基準となる水平グリッドと方位リング（ワールド空間固定。傾き・回転が直感的に分かる）
        let floorY: Float = -8.5
        let gridColor = NSColor(calibratedWhite: 0.22, alpha: 1)
        for i in stride(from: -24 as Float, through: 24, by: 6) {
            put(box(48, 0.04, 0.08, gridColor, alpha: 0.55, chamfer: 0), 0, floorY, i)
            put(box(0.08, 0.04, 48, gridColor, alpha: 0.55, chamfer: 0), i, floorY, 0)
        }
        let ring = SCNTorus(ringRadius: 22.5, pipeRadius: 0.09)
        ring.firstMaterial?.diffuse.contents = NSColor(calibratedRed: 0.25, green: 0.55, blue: 0.85, alpha: 1)
        ring.firstMaterial?.transparency = 0.45
        put(SCNNode(geometry: ring), 0, floorY + 0.04, 0)
        // 正面（手前 +Z）マーカー
        put(box(2.2, 0.08, 0.6, NSColor(calibratedRed: 0.35, green: 0.72, blue: 1.0, alpha: 1), chamfer: 0.02), 0, floorY + 0.06, 22.5)

        // MacBook 本体ルート（IMU の姿勢クォータニオンで回転させる）
        scene.rootNode.addChildNode(laptopRoot)

        // アルミ筐体ベース
        let bodyColor = NSColor(calibratedWhite: 0.74, alpha: 1)
        put(box(W, H, D, bodyColor, chamfer: 0.48), 0, 0, 0, parent: laptopRoot)
        // キーボード部
        put(box(27.2, 0.08, 10.4, NSColor(calibratedWhite: 0.11, alpha: 1), chamfer: 0.06), 0, H / 2 + 0.01, -3.6, parent: laptopRoot)
        // キー列の簡易ライン
        let keyColor = NSColor(calibratedWhite: 0.18, alpha: 1)
        for row in 0..<6 {
            let z: Float = -7.8 + Float(row) * 1.65
            put(box(25.8, 0.05, 1.15, keyColor, chamfer: 0.03), 0, H / 2 + 0.05, z, parent: laptopRoot)
        }
        // スピーカーグリル（左右）
        let grillColor = NSColor(calibratedWhite: 0.22, alpha: 1)
        put(box(1.1, 0.03, 10.0, grillColor, chamfer: 0.02), -14.5, H / 2 + 0.02, -3.6, parent: laptopRoot)
        put(box(1.1, 0.03, 10.0, grillColor, chamfer: 0.02), 14.5, H / 2 + 0.02, -3.6, parent: laptopRoot)
        // トラックパッド
        put(box(13.0, 0.04, 8.0, NSColor(calibratedWhite: 0.62, alpha: 1), chamfer: 0.08), 0, H / 2 + 0.02, 6.3, parent: laptopRoot)
        // ポート目印（左: MagSafe / USB-C×2、右: HDMI / SDXC）
        let portColor = NSColor(calibratedWhite: 0.16, alpha: 1)
        for (x, z, d) in [(-W / 2 - 0.01, -7.8 as Float, 1.4 as Float), (-W / 2 - 0.01, -5.4, 0.9), (-W / 2 - 0.01, -3.8, 0.9),
                          (W / 2 + 0.01, -7.8, 1.5), (W / 2 + 0.01, -4.8, 2.4)] {
            put(box(0.08, 0.34, d, portColor, chamfer: 0.02), x, 0, z, parent: laptopRoot)
        }

        // フタ（ヒンジを軸にリアルタイム開閉）
        put(lid, 0, H / 2, -D / 2, parent: laptopRoot)
        let panel = box(W, 0.52, LD, NSColor(calibratedWhite: 0.72, alpha: 1), chamfer: 0.36)
        put(panel, 0, 0.26, LD / 2, parent: lid)
        // ベゼル（画面側 = ローカル -y）
        let bezel = box(W - 0.5, 0.04, LD - 0.5, NSColor(calibratedWhite: 0.05, alpha: 1), chamfer: 0.12)
        put(bezel, 0, -0.01, LD / 2, parent: lid)
        // 表示面（ほのかに光る濃いネイビー）
        let screen = SCNBox(width: CGFloat(W - 1.4), height: 0.02, length: CGFloat(LD - 1.7), chamferRadius: 0.06)
        let sm = SCNMaterial()
        sm.diffuse.contents = NSColor(calibratedRed: 0.10, green: 0.19, blue: 0.34, alpha: 1)
        sm.emission.contents = NSColor(calibratedRed: 0.06, green: 0.12, blue: 0.24, alpha: 1)
        screen.materials = [sm]
        put(SCNNode(geometry: screen), 0, -0.04, LD / 2 + 0.25, parent: lid)
        // ノッチ（上端中央）
        put(box(3.4, 0.03, 0.75, NSColor(calibratedWhite: 0.03, alpha: 1), chamfer: 0.02), 0, -0.05, LD - 0.75, parent: lid)

        update(attitude: simd_quatf(ix: 0, iy: 0, iz: 0, r: 1), lidAngle: lidAngle)

        // カメラとライティング
        let cam = SCNCamera()
        cam.fieldOfView = 38
        cam.zNear = 0.1
        cam.zFar = 500
        cameraNode.camera = cam
        resetCamera()
        scene.rootNode.addChildNode(cameraNode)

        let ambient = SCNNode()
        ambient.light = SCNLight()
        ambient.light?.type = .ambient
        ambient.light?.intensity = 520
        scene.rootNode.addChildNode(ambient)

        let key = SCNNode()
        key.light = SCNLight()
        key.light?.type = .directional
        key.light?.intensity = 750
        key.eulerAngles = SCNVector3(-0.9, 0.55, 0)
        scene.rootNode.addChildNode(key)
    }

    func resetCamera() {
        cameraNode.position = SCNVector3(26, 28, 54)
        cameraNode.look(at: SCNVector3(0, 3.0, -1.5))
    }

    func update(attitude: simd_quatf, lidAngle: Double) {
        SCNTransaction.begin()
        SCNTransaction.animationDuration = 0
        laptopRoot.simdOrientation = attitude
        lid.eulerAngles.x = -CGFloat(max(0, min(180, lidAngle)) * .pi / 180)
        SCNTransaction.commit()
    }

    func snapshot(size: CGSize) -> NSImage {
        let r = SCNRenderer(device: MTLCreateSystemDefaultDevice(), options: nil)
        r.scene = scene
        r.pointOfView = cameraNode
        r.autoenablesDefaultLighting = true
        return r.snapshot(atTime: 0, with: size, antialiasingMode: .multisampling4X)
    }
}

private struct LiveSceneContainer: NSViewRepresentable {
    let liveScene: LiveAttitudeScene
    let resetToken: Int

    func makeNSView(context: Context) -> SCNView {
        let v = SCNView()
        v.scene = liveScene.scene
        v.pointOfView = liveScene.cameraNode
        v.allowsCameraControl = true
        v.autoenablesDefaultLighting = true
        v.antialiasingMode = .multisampling4X
        v.backgroundColor = NSColor(calibratedWhite: 0.09, alpha: 1)
        return v
    }

    func updateNSView(_ v: SCNView, context: Context) {
        if v.scene !== liveScene.scene {
            v.scene = liveScene.scene
            v.pointOfView = liveScene.cameraNode
        }
        if context.coordinator.lastReset != resetToken {
            context.coordinator.lastReset = resetToken
            liveScene.resetCamera()
            v.pointOfView = liveScene.cameraNode
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }
    final class Coordinator { var lastReset = 0 }
}

private enum AccelChartMode: String, CaseIterable, Identifiable {
    case raw = "生値 (G)"
    case vibration = "振動 (重力除去)"
    var id: String { rawValue }
}

/// ライブセンサー: 加速度・ジャイロ・3D 姿勢 + フタ角度のリアルタイム可視化。
struct LiveSensorView: View {
    @Environment(DataStore.self) private var store
    @State private var manager = LiveSensorManager()
    @State private var liveScene = LiveAttitudeScene()
    @State private var accelMode: AccelChartMode = .raw
    @State private var cameraResetToken = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            headerBar

            if manager.running && !manager.anyAvailable && manager.history.isEmpty {
                Text("この Mac では加速度・ジャイロ・フタ角度センサーを検出できませんでした（Apple Silicon 搭載 MacBook 向け）。")
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 8)
            }

            HStack(alignment: .top, spacing: 16) {
                ZStack(alignment: .topLeading) {
                    LiveSceneContainer(liveScene: liveScene, resetToken: cameraResetToken)
                        .frame(minHeight: 430)
                        .clipShape(RoundedRectangle(cornerRadius: 12))
                    attitudeOverlay.padding(12)
                }
                .frame(maxWidth: .infinity)

                sidePanel.frame(width: 270)
            }

            HStack(alignment: .top, spacing: 16) {
                accelWaveformCard
                gyroWaveformCard
            }

            Text("このタブを開いている間だけ SPU の加速度・ジャイロ・フタ角度センサーをリアルタイムに読み出します（DB へは記録しません）。別のタブへ移るかウィンドウを閉じるとセンサーは自動的に停止します。")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .onAppear {
            let initialLid = store.latest["lid.angle_deg"] ?? 110
            liveScene.update(attitude: manager.attitude, lidAngle: initialLid)
            manager.start(fallbackLidAngle: initialLid)
        }
        .onDisappear { manager.stop() }
        .onChange(of: manager.attitude) { _, q in
            liveScene.update(attitude: q, lidAngle: manager.lidAngle)
        }
        .onChange(of: manager.lidAngle) { _, a in
            liveScene.update(attitude: manager.attitude, lidAngle: a)
        }
    }

    private var headerBar: some View {
        HStack(spacing: 12) {
            HStack(spacing: 6) {
                Circle()
                    .fill(manager.paused ? Color.orange : (manager.anyAvailable ? Color.green : Color.secondary))
                    .frame(width: 8, height: 8)
                if manager.paused {
                    Text("一時停止中").font(.callout.weight(.medium))
                } else if manager.anyAvailable {
                    let hz = manager.sampleRateHz > 1 ? String(format: "・%.0f Hz", manager.sampleRateHz) : ""
                    Text("リアルタイム計測中\(hz)").font(.callout.weight(.medium)).monospacedDigit()
                } else {
                    Text("センサー待機中").font(.callout).foregroundStyle(.secondary)
                }
            }
            sensorBadge("加速度", ok: manager.accelAvailable)
            sensorBadge("ジャイロ", ok: manager.gyroAvailable)
            sensorBadge("フタ角度", ok: manager.lidAvailable)
            Spacer()
            Button(manager.paused ? "再開" : "一時停止") { manager.paused.toggle() }
            Button("ヨーをリセット") { manager.resetYaw() }
                .disabled(!manager.gyroAvailable && !manager.accelAvailable)
            Button("視点リセット") { cameraResetToken += 1 }
        }
    }

    private func sensorBadge(_ label: String, ok: Bool) -> some View {
        Text(label)
            .font(.caption)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(Capsule().fill(ok ? Color.accentColor.opacity(0.16) : Color.secondary.opacity(0.12)))
            .foregroundStyle(ok ? Color.accentColor : Color.secondary)
    }

    private var attitudeOverlay: some View {
        HStack(spacing: 14) {
            overlayMetric("ロール", String(format: "%+.1f°", manager.rollDeg))
            overlayMetric("ピッチ", String(format: "%+.1f°", manager.pitchDeg))
            overlayMetric("ヨー", String(format: "%+.1f°", manager.yawDeg))
            Divider().frame(height: 24)
            overlayMetric("フタ", manager.lidAvailable ? String(format: "%.0f°", manager.lidAngle) : "—")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(RoundedRectangle(cornerRadius: 8).fill(.regularMaterial))
    }

    private func overlayMetric(_ title: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(title).font(.caption2).foregroundStyle(.secondary)
            Text(value).font(.callout.weight(.semibold)).monospacedDigit()
        }
    }

    private var sidePanel: some View {
        VStack(alignment: .leading, spacing: 12) {
            // バブル水準器
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("水準器（傾き）").font(.headline)
                    Spacer()
                    let level = abs(manager.rollDeg) < 1.5 && abs(manager.pitchDeg) < 1.5
                    Text(level ? "水平" : String(format: "%.1f°", hypot(manager.rollDeg, manager.pitchDeg)))
                        .font(.caption.weight(.medium))
                        .monospacedDigit()
                        .foregroundStyle(level ? .green : .secondary)
                }
                BubbleLevelView(rollDeg: manager.rollDeg, pitchDeg: manager.pitchDeg)
                    .frame(height: 150)
            }
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))

            // フタの角度（ライブ）
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("フタの角度").font(.headline)
                    Spacer()
                    Text(manager.lidAvailable ? String(format: "%.0f°", manager.lidAngle) : "—")
                        .font(.title3.weight(.semibold)).monospacedDigit()
                }
                LaptopSideView(angle: manager.lidAngle)
                    .frame(height: 92)
            }
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))

            // 振動メーター
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("振動（|a| − 1G）").font(.headline)
                    Spacer()
                    Button("クリア") { manager.clearPeak() }
                        .buttonStyle(.borderless)
                        .font(.caption)
                }
                let vibMg = manager.vibrationG * 1000
                let peakMg = manager.peakVibrationG * 1000
                HStack(alignment: .firstTextBaseline) {
                    Text(String(format: "%.1f mG", vibMg))
                        .font(.title3.weight(.semibold)).monospacedDigit()
                    Spacer()
                    Text(String(format: "最大 %.1f mG", peakMg))
                        .font(.caption).foregroundStyle(.secondary).monospacedDigit()
                }
                GeometryReader { g in
                    let frac = min(1.0, manager.vibrationG / 0.25)
                    let peakFrac = min(1.0, manager.peakVibrationG / 0.25)
                    ZStack(alignment: .leading) {
                        Capsule().fill(Color.primary.opacity(0.1))
                        Capsule()
                            .fill(vibMg > 80 ? Color.red : (vibMg > 25 ? Color.orange : Color.accentColor))
                            .frame(width: max(3, g.size.width * frac))
                        if peakFrac > 0.01 {
                            Rectangle()
                                .fill(Color.primary.opacity(0.75))
                                .frame(width: 2, height: 10)
                                .offset(x: max(0, g.size.width * peakFrac - 1))
                        }
                    }
                }
                .frame(height: 8)
                if let t = manager.imuTempC {
                    Text(String(format: "IMU センサー温度 %.1f ℃", t))
                        .font(.caption2).foregroundStyle(.secondary).monospacedDigit()
                }
            }
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))
        }
    }

    private var accelWaveformCard: some View {
        let samples = manager.history
        let series: ([Double], [Double], [Double])
        let fixedRange: Double
        if accelMode == .raw {
            series = (samples.map(\.accel.x), samples.map(\.accel.y), samples.map(\.accel.z))
            let peak = samples.reduce(1.25) { m, s in max(m, abs(s.accel.x), abs(s.accel.y), abs(s.accel.z)) }
            fixedRange = peak * 1.1
        } else {
            let mx = samples.isEmpty ? 0 : samples.map(\.accel.x).reduce(0, +) / Double(samples.count)
            let my = samples.isEmpty ? 0 : samples.map(\.accel.y).reduce(0, +) / Double(samples.count)
            let mz = samples.isEmpty ? -1 : samples.map(\.accel.z).reduce(0, +) / Double(samples.count)
            let dx = samples.map { $0.accel.x - mx }
            let dy = samples.map { $0.accel.y - my }
            let dz = samples.map { $0.accel.z - mz }
            series = (dx, dy, dz)
            let peak = max(0.04, (dx + dy + dz).map(abs).max() ?? 0.04)
            fixedRange = peak * 1.25
        }
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("3軸加速度").font(.headline)
                Spacer()
                Picker("", selection: $accelMode) {
                    ForEach(AccelChartMode.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .frame(width: 190)
            }
            axisReadout(x: manager.accel.x, y: manager.accel.y, z: manager.accel.z, unit: "G", digits: 3)
            WaveformCanvas(xs: series.0, ys: series.1, zs: series.2, range: fixedRange, unit: "G")
                .frame(height: 150)
        }
        .padding(14)
        .frame(maxWidth: .infinity)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))
    }

    private var gyroWaveformCard: some View {
        let samples = manager.history
        let xs = samples.map(\.gyro.x)
        let ys = samples.map(\.gyro.y)
        let zs = samples.map(\.gyro.z)
        let peak = max(15.0, (xs + ys + zs).map(abs).max() ?? 15.0)
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("3軸ジャイロ（角速度）").font(.headline)
                Spacer()
                Text("直近 3 秒").font(.caption).foregroundStyle(.secondary)
            }
            axisReadout(x: manager.gyro.x, y: manager.gyro.y, z: manager.gyro.z, unit: "°/s", digits: 1)
            WaveformCanvas(xs: xs, ys: ys, zs: zs, range: peak * 1.15, unit: "°/s")
                .frame(height: 150)
        }
        .padding(14)
        .frame(maxWidth: .infinity)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))
    }

    private func axisReadout(x: Double, y: Double, z: Double, unit: String, digits: Int) -> some View {
        let f = "%+.\(digits)f"
        return HStack(spacing: 14) {
            axisChip("X", String(format: f, x) + " " + unit, .red)
            axisChip("Y", String(format: f, y) + " " + unit, .green)
            axisChip("Z", String(format: f, z) + " " + unit, .blue)
            Spacer()
        }
        .font(.caption.monospacedDigit())
    }

    private func axisChip(_ axis: String, _ text: String, _ color: Color) -> some View {
        HStack(spacing: 4) {
            Circle().fill(color).frame(width: 7, height: 7)
            Text("\(axis): \(text)")
        }
    }
}

/// 2D バブル水準器（±30° を外周にマップ）。
struct BubbleLevelView: View {
    let rollDeg: Double
    let pitchDeg: Double

    var body: some View {
        Canvas { ctx, size in
            let r = min(size.width, size.height) / 2 - 8
            let c = CGPoint(x: size.width / 2, y: size.height / 2)

            // 同心円ガイド（5°, 15°, 30°）
            for deg in [5.0, 15.0, 30.0] {
                let rad = r * (deg / 30.0)
                let rect = CGRect(x: c.x - rad, y: c.y - rad, width: rad * 2, height: rad * 2)
                ctx.stroke(Path(ellipseIn: rect), with: .color(.secondary.opacity(deg == 30 ? 0.45 : 0.22)), lineWidth: 1)
            }
            // 十字線
            var cross = Path()
            cross.move(to: CGPoint(x: c.x - r, y: c.y))
            cross.addLine(to: CGPoint(x: c.x + r, y: c.y))
            cross.move(to: CGPoint(x: c.x, y: c.y - r))
            cross.addLine(to: CGPoint(x: c.x, y: c.y + r))
            ctx.stroke(cross, with: .color(.secondary.opacity(0.22)), lineWidth: 1)

            // 泡の位置（右傾き=+roll で右、手前下がり=-pitch で下へ）
            let nx = rollDeg / 30.0
            let ny = -pitchDeg / 30.0
            let len = hypot(nx, ny)
            let scale = len > 1.0 ? 1.0 / len : 1.0
            let bx = c.x + nx * scale * (r - 10)
            let by = c.y + ny * scale * (r - 10)
            let isLevel = abs(rollDeg) < 1.5 && abs(pitchDeg) < 1.5
            let bubbleColor: Color = isLevel ? .green : (hypot(rollDeg, pitchDeg) < 10 ? .cyan : .orange)
            let bubbleRect = CGRect(x: bx - 9, y: by - 9, width: 18, height: 18)
            ctx.fill(Path(ellipseIn: bubbleRect), with: .color(bubbleColor.opacity(0.88)))
            ctx.stroke(Path(ellipseIn: bubbleRect), with: .color(.white.opacity(0.75)), lineWidth: 1.5)
        }
    }
}

/// 3 軸リアルタイム波形（Canvas 描画で 30〜60fps でも低負荷）。
struct WaveformCanvas: View {
    let xs: [Double]
    let ys: [Double]
    let zs: [Double]
    let range: Double
    let unit: String

    var body: some View {
        Canvas { ctx, size in
            let w = size.width
            let h = size.height
            let midY = h / 2
            let span = max(range, 1e-4)

            // ゼロ線と上下基準線
            for frac in [-0.5, 0.0, 0.5] {
                let y = midY - CGFloat(frac) * (h - 16)
                var line = Path()
                line.move(to: CGPoint(x: 0, y: y))
                line.addLine(to: CGPoint(x: w, y: y))
                ctx.stroke(line, with: .color(.secondary.opacity(frac == 0 ? 0.35 : 0.15)), lineWidth: 1)
            }
            let fmt = span >= 10 ? String(format: "±%.0f %@", span, unit) : String(format: "±%.2f %@", span, unit)
            ctx.draw(Text(fmt).font(.caption2).foregroundStyle(.secondary), at: CGPoint(x: 34, y: 10))

            func drawLine(_ vals: [Double], color: Color) {
                guard vals.count >= 2 else { return }
                let maxN = 180
                let offset = max(0, maxN - vals.count)
                var p = Path()
                for (i, v) in vals.enumerated() {
                    let x = CGFloat(i + offset) / CGFloat(maxN - 1) * w
                    let clamped = max(-span, min(span, v))
                    let y = midY - CGFloat(clamped / span) * (h / 2 - 8)
                    if i == 0 { p.move(to: CGPoint(x: x, y: y)) } else { p.addLine(to: CGPoint(x: x, y: y)) }
                }
                ctx.stroke(p, with: .color(color.opacity(0.9)), lineWidth: 1.6)
            }

            drawLine(xs, color: .red)
            drawLine(ys, color: .green)
            drawLine(zs, color: .blue)
        }
        .background(RoundedRectangle(cornerRadius: 8).fill(Color.black.opacity(0.18)))
    }
}
