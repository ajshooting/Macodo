import AppKit
import SceneKit
import SwiftUI

enum TempMode: String, CaseIterable, Identifiable {
    case now = "現在"
    case max = "生涯最高"
    case min = "生涯最低"
    var id: String { rawValue }
}

/// センサーの推定位置。Apple は位置を公開していないので、キー名から部品を推定し、
/// MacBook Pro 14 インチの図式的な配置の上に置く（docs/PLATFORM-NOTES.md）。
/// 座標の単位は cm。x: 左 → 右、y: 上、z: 奥（ヒンジ側）→ 手前。原点は本体の底面中央。
enum SensorLayout {
    static let width: Float = 31.26
    static let depth: Float = 22.12
    static let height: Float = 1.55
    static let lidDepth: Float = 21.6

    static let groupNames: [String: String] = [
        "cpu_p": "CPU 高性能コア", "cpu_e": "CPU 高効率コア", "gpu": "GPU", "soc": "SoC のその他",
        "power": "電源回路", "ssd": "SSD", "wifi": "Wi‑Fi", "battery": "バッテリー", "palm": "パームレスト",
        "display": "ディスプレイ", "air": "吸気・排気", "io": "ポート周り", "other": "その他",
    ]
    static let groupOrder = ["cpu_p", "cpu_e", "gpu", "soc", "power", "ssd", "wifi", "battery", "palm", "display", "air", "io", "other"]

    struct Region {
        let x0: Float, x1: Float, z0: Float, z1: Float, y: Float
    }

    static let regions: [String: Region] = [
        "cpu_p": Region(x0: -2.3, x1: -0.25, z0: -8.6, z1: -5.6, y: 0.95),
        "cpu_e": Region(x0: -0.1, x1: 0.7, z0: -8.6, z1: -7.25, y: 0.95),
        "soc": Region(x0: -0.1, x1: 0.7, z0: -7.05, z1: -5.6, y: 0.95),
        "gpu": Region(x0: 0.85, x1: 1.75, z0: -8.6, z1: -5.6, y: 0.95),
        "ssd": Region(x0: 2.6, x1: 4.6, z0: -8.4, z1: -6.6, y: 0.8),
        "power": Region(x0: -7.2, x1: -2.8, z0: -10.2, z1: -4.4, y: 0.8),
        "wifi": Region(x0: 5.4, x1: 6.8, z0: -9.9, z1: -9.0, y: 0.8),
        "air": Region(x0: -9, x1: 9, z0: -10.85, z1: -10.85, y: 1.0),
        "io": Region(x0: -15.2, x1: -15.2, z0: -7, z1: -1, y: 0.8),
        "battery": Region(x0: -3, x1: 3, z0: 8.4, z1: 9.6, y: 0.7),
        "palm": Region(x0: -9.5, x1: 9.5, z0: 7.5, z1: 7.5, y: 1.62),
        "other": Region(x0: 2, x1: 5, z0: -5, z1: -3.8, y: 0.8),
    ]

    /// 意味がほぼ確かなキーの固定位置
    static let fixed: [String: SCNVector3] = [
        "TB0T": SCNVector3(-9.5, 0.75, 5.2), "TB1T": SCNVector3(0, 0.75, 4.6), "TB2T": SCNVector3(9.5, 0.75, 5.2),
        "Ts1P": SCNVector3(-9.5, 1.62, 7.5), "TsOP": SCNVector3(9.5, 1.62, 7.5),
        "TCHP": SCNVector3(-15.2, 0.8, -6.5), "TIOP": SCNVector3(-15.2, 0.8, -2.0),
    ]

    /// ディスプレイ上の位置（フタのローカル座標。x = 横、z = ヒンジからの距離）
    static func displayPoint(_ key: String) -> (Float, Float)? {
        let named: [String: (Float, Float)] = [
            "TDTC": (0, 20.2), "TDTP": (8, 20.2), "TDBP": (0, 1.6), "TDEL": (-14.6, 11), "TDER": (14.6, 11),
            "TDeL": (-13, 3), "TDeR": (13, 3), "TDVx": (0, 11),
        ]
        if let p = named[key] { return p }
        // TD + 行 + 列（3 行 × 5 列の格子。0 行目を上とみなす）
        let c = Array(key)
        if c.count == 4, let r = c[2].wholeNumberValue, let col = c[3].wholeNumberValue, r < 3, col < 5 {
            return (-12 + Float(col) * 6, 16.8 - Float(r) * 5.4)
        }
        return nil
    }

    /// 本体側の位置（ディスプレイ以外）
    static func basePositions(_ keys: [(String, String)]) -> [String: SCNVector3] {
        var out: [String: SCNVector3] = [:]
        var byGroup: [String: [String]] = [:]
        for (k, g) in keys where g != "display" {
            if let f = fixed[k] { out[k] = f } else { byGroup[g, default: []].append(k) }
        }
        for (g, ks) in byGroup {
            let r = regions[g] ?? regions["other"]!
            let sorted = ks.sorted()
            let n = sorted.count
            let w = r.x1 - r.x0, d = r.z1 - r.z0
            let cols: Int
            if d <= 0.01 { cols = n } else if w <= 0.01 { cols = 1 } else {
                cols = max(1, Int((Float(n) * w / d).squareRoot().rounded()))
            }
            let rows = Int((Double(n) / Double(cols)).rounded(.up))
            for (i, k) in sorted.enumerated() {
                let col = i % cols, row = i / cols
                let x = w <= 0.01 ? r.x0 : r.x0 + (Float(col) + 0.5) * w / Float(cols)
                let z = d <= 0.01 ? r.z0 : r.z0 + (Float(row) + 0.5) * d / Float(max(rows, 1))
                out[k] = SCNVector3(x, r.y, z)
            }
        }
        return out
    }

    /// 20 ℃ = 青 → 105 ℃ = 赤
    static func color(_ t: Double) -> NSColor {
        let f = max(0, min(1, (t - 20) / 85))
        return NSColor(hue: CGFloat(0.66 * (1 - f)), saturation: 0.9, brightness: 1, alpha: 1)
    }
}

/// SceneKit のシーン（MacBook の図式モデル + センサーの点）。
final class TempScene {
    let scene = SCNScene()
    let cameraNode = SCNNode()
    private let lid = SCNNode()
    private(set) var nodes: [String: SCNNode] = [:]
    let keys: Set<String>

    init(sensors: [SensorRow], lidAngle: Double) {
        keys = Set(sensors.map(\.key))
        let L = SensorLayout.self
        scene.background.contents = NSColor(calibratedWhite: 0.09, alpha: 1)

        func box(_ w: Float, _ h: Float, _ d: Float, _ color: NSColor, alpha: CGFloat = 1, chamfer: CGFloat = 0.05) -> SCNNode {
            let g = SCNBox(width: CGFloat(w), height: CGFloat(h), length: CGFloat(d), chamferRadius: chamfer)
            let m = SCNMaterial()
            m.diffuse.contents = color
            m.transparency = alpha
            if alpha < 1 {
                m.writesToDepthBuffer = false
                m.isDoubleSided = true
            }
            g.materials = [m]
            return SCNNode(geometry: g)
        }
        func put(_ n: SCNNode, _ x: Float, _ y: Float, _ z: Float, parent: SCNNode? = nil) {
            n.position = SCNVector3(x, y, z)
            (parent ?? scene.rootNode).addChildNode(n)
        }

        // 本体（半透明の外装）と中身
        let shell = box(L.width, L.height, L.depth, NSColor(calibratedWhite: 0.8, alpha: 1), alpha: 0.12, chamfer: 0.5)
        shell.renderingOrder = 10
        put(shell, 0, L.height / 2, 0)
        put(box(17, 0.12, 7.2, NSColor(calibratedRed: 0.1, green: 0.3, blue: 0.22, alpha: 1)), -0.5, 0.55, -7.3) // ロジックボード
        put(box(4.4, 0.22, 3.4, NSColor(calibratedWhite: 0.22, alpha: 1)), -0.3, 0.72, -7.1) // SoC
        put(box(2.4, 0.1, 2.2, NSColor(calibratedWhite: 0.35, alpha: 1)), 3.6, 0.66, -7.5) // SSD
        for (x, w) in [(-9.5 as Float, 8.6 as Float), (0, 8.0), (9.5, 8.6)] { // バッテリーのセル
            put(box(w, 0.55, 9.2, NSColor(calibratedRed: 0.3, green: 0.36, blue: 0.5, alpha: 1), alpha: 0.55), x, 0.4, 5.6)
        }
        let fan = SCNNode(geometry: SCNCylinder(radius: 2.0, height: 0.6))
        fan.geometry?.firstMaterial?.diffuse.contents = NSColor(calibratedWhite: 0.45, alpha: 1)
        fan.geometry?.firstMaterial?.transparency = 0.7
        put(fan, -10.5, 0.6, -7.6)
        put(box(27.5, 0.08, 10.6, NSColor(calibratedWhite: 0.05, alpha: 1), alpha: 0.35), 0, L.height - 0.05, -5.2) // キーボード
        put(box(13.6, 0.04, 8.6, NSColor(calibratedWhite: 0.7, alpha: 1), alpha: 0.35), 0, L.height + 0.01, 5.9) // トラックパッド

        // フタ（ヒンジを軸に開く）。画面はフタのローカル -y 側
        put(lid, 0, L.height, -L.depth / 2)
        let panel = box(L.width, 0.55, L.lidDepth, NSColor(calibratedWhite: 0.6, alpha: 1), alpha: 0.85, chamfer: 0.4)
        put(panel, 0, 0.275, L.lidDepth / 2, parent: lid)
        let screen = box(L.width - 1.2, 0.02, L.lidDepth - 1.6, NSColor(calibratedWhite: 0.03, alpha: 1))
        put(screen, 0, -0.02, L.lidDepth / 2 + 0.3, parent: lid)
        setLidAngle(lidAngle)

        // センサー
        let base = L.basePositions(sensors.map { ($0.key, $0.group) })
        for s in sensors {
            let radius: CGFloat = ["cpu_p", "cpu_e", "gpu", "soc"].contains(s.group) ? 0.11 : (s.group == "power" ? 0.18 : 0.3)
            let sphere = SCNSphere(radius: radius)
            let m = SCNMaterial()
            m.lightingModel = .constant
            sphere.materials = [m]
            let n = SCNNode(geometry: sphere)
            n.name = "sensor:\(s.key)"
            n.renderingOrder = 20
            if s.group == "display", let (x, z) = L.displayPoint(s.key) {
                put(n, x, -0.12, z, parent: lid)
            } else if let p = base[s.key] {
                n.position = p
                scene.rootNode.addChildNode(n)
            } else {
                continue
            }
            nodes[s.key] = n
        }

        // カメラ（手前・右・上から）
        let cam = SCNCamera()
        cam.fieldOfView = 38
        cam.zNear = 0.1
        cam.zFar = 500
        cameraNode.camera = cam
        cameraNode.position = SCNVector3(26, 34, 46)
        scene.rootNode.addChildNode(cameraNode)
        cameraNode.look(at: SCNVector3(0, 6, -4))
        let ambient = SCNNode()
        ambient.light = SCNLight()
        ambient.light?.type = .ambient
        ambient.light?.intensity = 500
        scene.rootNode.addChildNode(ambient)
    }

    func setLidAngle(_ deg: Double) {
        // 閉じた状態（0°）からヒンジまわりに起こす
        lid.eulerAngles.x = -CGFloat(max(0, min(180, deg)) * .pi / 180)
    }

    func update(values: [String: Double], selected: String?) {
        for (k, n) in nodes {
            let v = values[k]
            n.geometry?.firstMaterial?.diffuse.contents = v.map(SensorLayout.color) ?? NSColor.darkGray
            let s: CGFloat = (k == selected) ? 2.2 : 1
            n.scale = SCNVector3(s, s, s)
        }
    }

    /// 画面を出さずに画像にする（確認用）
    func snapshot(size: CGSize) -> NSImage {
        let r = SCNRenderer(device: MTLCreateSystemDefaultDevice(), options: nil)
        r.scene = scene
        r.pointOfView = cameraNode
        r.autoenablesDefaultLighting = true
        return r.snapshot(atTime: 0, with: size, antialiasingMode: .multisampling4X)
    }
}

struct SceneContainer: NSViewRepresentable {
    let tempScene: TempScene
    var onSelect: (String?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onSelect: onSelect) }

    func makeNSView(context: Context) -> SCNView {
        let v = SCNView()
        v.scene = tempScene.scene
        v.pointOfView = tempScene.cameraNode
        v.allowsCameraControl = true
        v.autoenablesDefaultLighting = true
        v.antialiasingMode = .multisampling4X
        v.backgroundColor = NSColor(calibratedWhite: 0.09, alpha: 1)
        v.addGestureRecognizer(NSClickGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.clicked(_:))))
        return v
    }

    func updateNSView(_ v: SCNView, context: Context) {
        context.coordinator.onSelect = onSelect
        if v.scene !== tempScene.scene {
            v.scene = tempScene.scene
            v.pointOfView = tempScene.cameraNode
        }
    }

    final class Coordinator: NSObject {
        var onSelect: (String?) -> Void
        init(onSelect: @escaping (String?) -> Void) { self.onSelect = onSelect }

        @objc func clicked(_ g: NSClickGestureRecognizer) {
            guard let v = g.view as? SCNView else { return }
            let hits = v.hitTest(g.location(in: v), options: [.searchMode: SCNHitTestSearchMode.all.rawValue])
            let key = hits.compactMap(\.node.name).first { $0.hasPrefix("sensor:") }.map { String($0.dropFirst(7)) }
            onSelect(key)
        }
    }
}

/// 温度マップ: 3D の図式モデル + 部品ごとの一覧。
struct TempMapView: View {
    @Environment(DataStore.self) private var store
    @State private var mode: TempMode = .now
    @State private var selected: String?
    @State private var tempScene: TempScene?

    private func values() -> [String: Double] {
        Dictionary(uniqueKeysWithValues: store.sensors.map { s in
            (s.key, mode == .now ? s.last : (mode == .max ? s.max : s.min))
        })
    }

    private func rebuildIfNeeded() {
        let keys = Set(store.sensors.map(\.key))
        if tempScene == nil || tempScene?.keys != keys, !keys.isEmpty {
            tempScene = TempScene(sensors: store.sensors, lidAngle: store.latest["lid.angle_deg"] ?? 110)
        } else if let a = store.latest["lid.angle_deg"] {
            tempScene?.setLidAngle(a)
        }
        tempScene?.update(values: values(), selected: selected)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 18) {
                Picker("表示", selection: $mode) {
                    ForEach(TempMode.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .frame(width: 280)
                TempLegend()
                Spacer()
            }
            if store.sensors.isEmpty {
                Text("まだ温度センサーのデータがありません（記録が始まって 1 分ほどで表示されます）。").foregroundStyle(.secondary)
            } else {
                HStack(alignment: .top, spacing: 16) {
                    ZStack(alignment: .topLeading) {
                        if let tempScene {
                            SceneContainer(tempScene: tempScene, onSelect: { selected = $0 })
                                .frame(minHeight: 540)
                                .clipShape(RoundedRectangle(cornerRadius: 12))
                        }
                        if let key = selected, let s = store.sensors.first(where: { $0.key == key }) {
                            SensorCard(s: s).padding(12)
                        }
                    }
                    .frame(maxWidth: .infinity)
                    GroupList(sensors: store.sensors, mode: mode)
                        .frame(width: 250)
                }
                Text("ドラッグで回転、スクロールで拡大、点をクリックで詳細。位置は SMC のキー名から部品を推定した図式的な配置で、実際の位置とは異なります（Apple は位置を公開していません）。フタは記録した角度で開いています。")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .onAppear(perform: rebuildIfNeeded)
        .onChange(of: store.refreshedAt) { rebuildIfNeeded() }
        .onChange(of: mode) { rebuildIfNeeded() }
        .onChange(of: selected) { rebuildIfNeeded() }
    }
}

struct TempLegend: View {
    var body: some View {
        HStack(spacing: 6) {
            Text("20℃").font(.caption)
            LinearGradient(colors: stride(from: 20.0, through: 105.0, by: 8.5).map { Color(nsColor: SensorLayout.color($0)) },
                           startPoint: .leading, endPoint: .trailing)
                .frame(width: 180, height: 10)
                .clipShape(Capsule())
            Text("105℃").font(.caption)
        }
    }
}

struct SensorCard: View {
    let s: SensorRow

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("\(s.key)・\(SensorLayout.groupNames[s.group] ?? s.group)").font(.headline)
            Text(String(format: "現在 %.1f ℃", s.last)).monospacedDigit()
            Text(String(format: "生涯最高 %.1f ℃（%@）", s.max, s.maxAt.formatted(date: .abbreviated, time: .shortened))).monospacedDigit()
            Text(String(format: "生涯最低 %.1f ℃", s.min)).monospacedDigit()
        }
        .font(.callout)
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 8).fill(.regularMaterial))
    }
}

struct GroupList: View {
    let sensors: [SensorRow]
    let mode: TempMode

    var body: some View {
        let groups = Dictionary(grouping: sensors, by: \.group)
        VStack(alignment: .leading, spacing: 8) {
            Text("部品ごと（\(sensors.count) 個）").font(.headline)
            ForEach(SensorLayout.groupOrder.filter { groups[$0] != nil }, id: \.self) { g in
                let vs = groups[g]!.map { mode == .now ? $0.last : (mode == .max ? $0.max : $0.min) }
                let top = vs.max() ?? 0
                HStack {
                    Circle().fill(Color(nsColor: SensorLayout.color(top))).frame(width: 10, height: 10)
                    Text(SensorLayout.groupNames[g] ?? g)
                    Spacer()
                    Text(String(format: "%.0f℃", top)).monospacedDigit()
                    Text("×\(vs.count)").font(.caption).foregroundStyle(.secondary).frame(width: 30, alignment: .trailing)
                }
                .font(.callout)
            }
            if let hottest = sensors.max(by: { $0.max < $1.max }) {
                Divider()
                Text("生涯最高").font(.caption).foregroundStyle(.secondary)
                Text(String(format: "%.1f ℃（%@）", hottest.max, hottest.key)).font(.title3.bold()).monospacedDigit()
                Text(hottest.maxAt.formatted(date: .abbreviated, time: .shortened)).font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}
