import AppKit
import SceneKit
import SwiftUI

enum TempMode: String, CaseIterable, Identifiable {
    case now = "現在"
    case max = "生涯最高"
    case min = "生涯最低"
    var id: String { rawValue }
}

/// センサーの推定位置と内部構造の図式モデル。
/// 内部部品の配置は MacBook Pro 14 インチ（M3 / A2918）の分解写真・X 線（Notebookcheck / iFixit）と
/// M3 ダイフロアプランに基づき、通常使用時の上から見た向きで配置している（docs/PLATFORM-NOTES.md）。
/// 座標の単位は cm。x: 左（MagSafe/USB-C 側）→ 右（HDMI/SD 側）、y: 上、z: 奥（ヒンジ側）→ 手前。原点は本体の底面中央。
enum SensorLayout {
    static let width: Float = 31.26
    static let depth: Float = 22.12
    static let height: Float = 1.55
    static let lidDepth: Float = 21.6

    /// 温度計ではない校正基準値（IORegistry の PMU tcal / PMU2 tcal）
    static let excludedKeys: Set<String> = ["TP0Z", "TR0Z"]

    /// 古い DB 行が残っていても正しいグループで扱うための正規化（temps.rs の group() と同期）
    static func effectiveGroup(key: String, fallback: String) -> String {
        if key == "TVD0" { return "soc" }
        if key.hasPrefix("TVS") { return "skin" }
        if key == "Ts1P" || key == "TsOP" || key == "Ts0P" { return "palm" }
        return fallback
    }

    static let groupNames: [String: String] = [
        "cpu_p": "CPU 高性能コア", "cpu_e": "CPU 高効率コア", "gpu": "GPU", "soc": "SoC のその他",
        "power": "電源回路", "ssd": "SSD", "wifi": "Wi‑Fi", "battery": "バッテリー",
        "palm": "パームレスト", "skin": "筐体表面", "display": "ディスプレイ",
        "air": "吸気・排気", "io": "ポート周り", "other": "その他",
    ]
    static let groupOrder = [
        "cpu_p", "cpu_e", "gpu", "soc", "power", "ssd", "wifi",
        "battery", "palm", "skin", "display", "air", "io", "other",
    ]

    struct Region {
        let x0: Float, x1: Float, z0: Float, z1: Float, y: Float
    }

    /// M3 ダイ（中央 x=-2.75..0.25, z=-5.4..-2.2）と周辺部品の配置領域。
    /// M3 ダイ内はフロアプランに合わせ、奥側=GPU、手前左=CPU 高性能コア、手前右=高効率コア・SoC に分割。
    static let regions: [String: Region] = [
        "gpu": Region(x0: -2.65, x1: 0.15, z0: -5.30, z1: -4.15, y: 0.98),
        "cpu_p": Region(x0: -2.65, x1: -0.90, z0: -3.95, z1: -2.30, y: 0.98),
        "cpu_e": Region(x0: -0.75, x1: 0.15, z0: -3.95, z1: -3.25, y: 0.98),
        "soc": Region(x0: -0.75, x1: 0.15, z0: -3.10, z1: -2.30, y: 0.98),
        // 電源回路はメイン PMU（SoC 左側）とサブ PMU / VRM（SoC 手前右側）に分けて配置する
        "power_main": Region(x0: -5.85, x1: -3.45, z0: -3.05, z1: 0.45, y: 0.85),
        "power_aux": Region(x0: 0.60, x1: 6.20, z0: -1.25, z1: 0.90, y: 0.85),
        "power": Region(x0: -5.85, x1: -3.45, z0: -3.05, z1: 0.45, y: 0.85),
        "ssd": Region(x0: 6.60, x1: 8.80, z0: -6.70, z1: -5.40, y: 0.86),
        "wifi": Region(x0: 2.80, x1: 4.40, z0: -7.60, z1: -6.40, y: 0.86),
        "air": Region(x0: -11.5, x1: 11.5, z0: -10.4, z1: -10.4, y: 1.05),
        "io": Region(x0: -14.2, x1: -14.2, z0: -7.5, z1: -2.5, y: 0.86),
        "battery": Region(x0: -0.4, x1: 0.4, z0: 3.0, z1: 7.4, y: 0.78),
        "palm": Region(x0: -10.5, x1: 10.5, z0: 6.4, z1: 6.4, y: 1.62),
        "skin": Region(x0: -4.5, x1: 4.5, z0: -1.0, z1: 0.6, y: 1.60),
        "other": Region(x0: 7.2, x1: 11.2, z0: -3.8, z1: -1.6, y: 0.85),
    ]

    /// 意味・実測分布がはっきりしているキーの固定位置
    static let fixed: [String: SCNVector3] = [
        // バッテリー 6 セル（左 2・中央 2・右 2）+ 中央 BMU ガスゲージ
        "TB0T": SCNVector3(-9.1, 0.72, 3.8), "TG0B": SCNVector3(-9.1, 0.72, 7.6),
        "TB1T": SCNVector3(-2.75, 0.72, 5.3), "TG1B": SCNVector3(2.75, 0.72, 5.3),
        "TB2T": SCNVector3(9.1, 0.72, 3.8), "TG2B": SCNVector3(9.1, 0.72, 7.6),
        "TG0C": SCNVector3(0.0, 0.78, 3.2), "TG0H": SCNVector3(0.0, 0.78, 5.2), "TG0V": SCNVector3(0.0, 0.78, 7.2),
        // パームレスト: Ts0P / TsOP = 左（暖かい側）、Ts1P = 右
        "TsOP": SCNVector3(-10.5, 1.62, 6.4), "Ts0P": SCNVector3(-10.5, 1.62, 6.4),
        "Ts1P": SCNVector3(10.5, 1.62, 6.4),
        // 筐体表面の仮想温度（Virtual Skin）
        "TVS0": SCNVector3(-4.5, 1.60, 0.6), "TVS1": SCNVector3(4.5, 1.60, -1.2), "TVSx": SCNVector3(0.0, 1.60, -0.4),
        // SSD（右奥の NAND 2 チップ + 最大値）
        "TH0a": SCNVector3(7.0, 0.86, -6.2), "TH0b": SCNVector3(8.4, 0.86, -6.2), "TH0x": SCNVector3(7.7, 0.86, -5.0),
        // Wi-Fi / Bluetooth モジュール（右奥・アンテナ引き込み付近）
        "TW0P": SCNVector3(3.6, 0.86, -7.0),
        // 吸気・排気・外気: 左奥のファン排気側（TaLR / TaLW）、右奥の非排気側（TAOL / TVA0）
        "TaLR": SCNVector3(-9.6, 1.05, -10.5), "TaLW": SCNVector3(-12.2, 1.05, -5.8),
        "TAOL": SCNVector3(5.0, 1.05, -10.5), "TVA0": SCNVector3(11.0, 1.05, -10.5),
        // ポート周り（左側面: MagSafe 3 / 充電 IC 寄り・USB-C I/O ボード）
        "TCHP": SCNVector3(-14.2, 0.86, -7.8), "TIOP": SCNVector3(-14.2, 0.86, -3.5),
    ]

    /// ディスプレイ上の位置（フタのローカル座標。x = 左→右、z = ヒンジからの距離）
    static func displayPoint(_ key: String) -> (Float, Float)? {
        let named: [String: (Float, Float)] = [
            // 下端ヒンジ沿いの T-CON / バックライト駆動基板（TDTC / TDBP / TDTP）
            "TDTC": (-3.5, 1.4), "TDBP": (0.0, 1.4), "TDTP": (3.5, 1.4),
            // 左右エッジ（実測でも TDEL > TDER、TDeL > TDeR で左奥排気の影響を受ける）
            "TDEL": (-14.6, 10.5), "TDER": (14.6, 10.5),
            "TDeL": (-13.4, 3.6), "TDeR": (13.4, 3.6),
            // 仮想最大値（実測は TD21 と一致。格子点 TD12 と重ならない下端中央寄りに配置）
            "TDVx": (0.0, 3.6),
        ]
        if let p = named[key] { return p }
        // TD + 行 + 列（3 行 × 5 列の格子。0 行目が上、0 列目が左）
        let c = Array(key)
        if c.count == 4, let r = c[2].wholeNumberValue, let col = c[3].wholeNumberValue, r < 3, col < 5 {
            return (-12 + Float(col) * 6, 17.6 - Float(r) * 5.4)
        }
        return nil
    }

    /// 本体側の位置（ディスプレイ以外）
    static func basePositions(_ keys: [(String, String)]) -> [String: SCNVector3] {
        var out: [String: SCNVector3] = [:]
        var byGroup: [String: [String]] = [:]
        for (k, g) in keys where g != "display" {
            if let f = fixed[k] {
                out[k] = f
            } else if g == "power" {
                // メイン PMU（TPD* / TPMP / TSCD）は SoC 左側、サブ PMU / VRM（TR* / TPSP / TMVR）は SoC 手前右側へ
                let bucket = (k.hasPrefix("TR") || k == "TPSP" || k == "TMVR") ? "power_aux" : "power_main"
                byGroup[bucket, default: []].append(k)
            } else {
                byGroup[g, default: []].append(k)
            }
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

/// SceneKit のシーン（MacBook Pro 14" M3 の内部構造モデル + センサーの点）。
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
        func cyl(_ r: Float, _ h: Float, _ color: NSColor, alpha: CGFloat = 1) -> SCNNode {
            let g = SCNCylinder(radius: CGFloat(r), height: CGFloat(h))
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

        // 本体（半透明アルミ筐体）
        let shell = box(L.width, L.height, L.depth, NSColor(calibratedWhite: 0.8, alpha: 1), alpha: 0.12, chamfer: 0.5)
        shell.renderingOrder = 10
        put(shell, 0, L.height / 2, 0)

        // ロジックボード（A2918: 左側の 1 基ファンを避けて右奥まで広がる L 字形）
        let pcbColor = NSColor(calibratedRed: 0.09, green: 0.25, blue: 0.19, alpha: 1)
        put(box(19.0, 0.10, 10.6, pcbColor, chamfer: 0.02), 3.5, 0.46, -3.7)   // 中央〜右側
        put(box(7.8, 0.10, 2.2, pcbColor, chamfer: 0.02), -9.7, 0.46, 0.5)     // ファン手前ウイング

        // 冷却ファン 1 基（左奥。ブロワー筐体 + 羽根 + 銀色ハブ）
        let fanRoot = SCNNode()
        put(fanRoot, -9.6, 0.46, -3.8)
        put(cyl(3.0, 0.56, NSColor(calibratedWhite: 0.26, alpha: 1), alpha: 0.88), 0, 0, 0, parent: fanRoot)
        put(cyl(2.15, 0.60, NSColor(calibratedWhite: 0.14, alpha: 1)), 0, 0.01, 0, parent: fanRoot)
        for i in 0..<4 {
            let blade = box(4.0, 0.08, 0.20, NSColor(calibratedWhite: 0.38, alpha: 1), chamfer: 0.02)
            blade.eulerAngles.y = CGFloat(i) * .pi / 4
            put(blade, 0, 0.29, 0, parent: fanRoot)
        }
        put(cyl(0.95, 0.66, NSColor(calibratedWhite: 0.72, alpha: 1)), 0, 0.02, 0, parent: fanRoot)

        // ヒートシンクフィン（左奥ヒンジ沿いの排気口）
        put(box(6.4, 0.52, 2.0, NSColor(calibratedWhite: 0.42, alpha: 1), chamfer: 0.06), -9.4, 0.46, -8.5)
        for offset in stride(from: -2.8 as Float, through: 2.8, by: 0.56) {
            put(box(0.08, 0.06, 1.85, NSColor(calibratedWhite: 0.64, alpha: 1), chamfer: 0.01), -9.4 + offset, 0.74, -8.5)
        }

        // 銅ヒートパイプ（中央 M3 SoC から左奥ヒートシンクへ S 字に接続）
        let pipeColor = NSColor(calibratedRed: 0.68, green: 0.40, blue: 0.22, alpha: 1)
        put(box(5.0, 0.10, 0.70, pipeColor, alpha: 0.72), -0.3, 0.84, -3.8)
        let bridge = box(5.70, 0.10, 0.70, pipeColor, alpha: 0.72)
        bridge.eulerAngles.y = CGFloat(atan2(-4.4 as Float, 3.6 as Float))
        put(bridge, -4.5, 0.84, -6.0)
        put(box(5.6, 0.10, 0.70, pipeColor, alpha: 0.72), -9.1, 0.84, -8.2)
        put(cyl(0.35, 0.10, pipeColor, alpha: 0.72), -2.7, 0.84, -3.8)
        put(cyl(0.35, 0.10, pipeColor, alpha: 0.72), -6.3, 0.84, -8.2)

        // M3 パッケージ（中央: 基板 + SoC ダイ + 同パッケージ上の LPDDR5 ユニファイドメモリ 2 基）
        put(box(5.4, 0.10, 3.8, NSColor(calibratedRed: 0.07, green: 0.34, blue: 0.29, alpha: 1)), -0.3, 0.58, -3.8) // パッケージ基板
        put(box(3.0, 0.16, 3.2, NSColor(calibratedWhite: 0.28, alpha: 1)), -1.25, 0.70, -3.8) // M3 SoC ダイ
        // ダイ内の区画ガイド（奥=GPU、手前左=CPU P コア、手前右=CPU E コア・SoC）
        put(box(2.8, 0.03, 1.25, NSColor(calibratedRed: 0.22, green: 0.30, blue: 0.44, alpha: 1), chamfer: 0.01), -1.25, 0.79, -4.70)
        put(box(1.75, 0.03, 1.65, NSColor(calibratedRed: 0.42, green: 0.24, blue: 0.24, alpha: 1), chamfer: 0.01), -1.78, 0.79, -3.12)
        put(box(0.92, 0.03, 1.65, NSColor(calibratedRed: 0.22, green: 0.38, blue: 0.30, alpha: 1), chamfer: 0.01), -0.30, 0.79, -3.12)
        // LPDDR5 ユニファイドメモリ ×2（M3 ダイの右隣に直結）
        let memColor = NSColor(calibratedRed: 0.22, green: 0.42, blue: 0.74, alpha: 1)
        put(box(1.6, 0.18, 1.45, memColor), 1.35, 0.71, -4.60)
        put(box(1.6, 0.18, 1.45, memColor), 1.35, 0.71, -3.00)

        // SSD（右奥の NAND フラッシュ 2 基）
        let nandColor = NSColor(calibratedWhite: 0.62, alpha: 1)
        put(box(1.15, 0.16, 1.35, nandColor), 7.0, 0.61, -6.2)
        put(box(1.15, 0.16, 1.35, nandColor), 8.4, 0.61, -6.2)

        // Wi-Fi / Bluetooth モジュール（右奥・アンテナ付近）
        put(box(2.4, 0.16, 2.0, NSColor(calibratedWhite: 0.36, alpha: 1)), 3.6, 0.61, -7.0)

        // PMU / VRM 電源エリア（SoC 左側シールド + SoC 手前右側インダクタ列）
        let pmuColor = NSColor(calibratedWhite: 0.20, alpha: 1)
        put(box(2.8, 0.14, 3.9, pmuColor), -4.65, 0.60, -1.3)
        put(box(6.2, 0.13, 2.5, pmuColor), 3.4, 0.60, -0.2)

        // バッテリー 6 セル（A2519: 左 2・中央トラックパッド下 2 + 中央 BMU・右 2）
        let batColor = NSColor(calibratedRed: 0.26, green: 0.36, blue: 0.54, alpha: 1)
        let cells: [(Float, Float, Float, Float)] = [
            (-9.1, 3.8, 5.8, 3.4), (-9.1, 7.6, 5.8, 3.6),   // 左 2 セル
            (-2.75, 5.3, 4.3, 5.8), (2.75, 5.3, 4.3, 5.8),  // 中央 2 セル
            (9.1, 3.8, 5.8, 3.4), (9.1, 7.6, 5.8, 3.6),     // 右 2 セル
        ]
        for (x, z, w, d) in cells {
            put(box(w, 0.52, d, batColor, alpha: 0.62, chamfer: 0.12), x, 0.36, z)
        }
        put(box(0.85, 0.24, 6.2, NSColor(calibratedWhite: 0.18, alpha: 1)), 0, 0.54, 5.2) // 中央 BMU 基板
        put(box(4.4, 0.22, 0.65, NSColor(calibratedRed: 0.72, green: 0.44, blue: 0.24, alpha: 1)), 0, 0.30, 9.2) // Force Touch コイル

        // 左右スピーカー（6 スピーカーシステム・手前両端）
        let spkColor = NSColor(calibratedWhite: 0.19, alpha: 1)
        put(box(2.2, 0.64, 5.2, spkColor, alpha: 0.80, chamfer: 0.12), -13.8, 0.42, 6.8)
        put(box(2.2, 0.64, 5.2, spkColor, alpha: 0.80, chamfer: 0.12), 13.8, 0.42, 6.8)

        // 左右ポートの目印（左: MagSafe 3 / USB-C ×2 / オーディオ、右: HDMI / SDXC）
        let portColor = NSColor(calibratedWhite: 0.48, alpha: 1)
        for (x, z, d) in [(-15.35 as Float, -7.8 as Float, 1.4 as Float), (-15.35, -5.4, 0.9), (-15.35, -3.8, 0.9),
                          (-15.35, -1.8, 0.6), (15.35, -7.8, 1.5), (15.35, -4.8, 2.4)] {
            put(box(0.55, 0.34, d, portColor, chamfer: 0.04), x, 0.55, z)
        }

        // キーボード・トラックパッド（天面ガイド）
        put(box(27.2, 0.05, 10.4, NSColor(calibratedWhite: 0.05, alpha: 1), alpha: 0.24), 0, L.height - 0.04, -3.6)
        put(box(13.0, 0.04, 8.0, NSColor(calibratedWhite: 0.72, alpha: 1), alpha: 0.25), 0, L.height + 0.01, 6.3)

        // フタ（ヒンジを軸に開く）。画面はフタのローカル -y 側
        put(lid, 0, L.height, -L.depth / 2)
        let panel = box(L.width, 0.55, L.lidDepth, NSColor(calibratedWhite: 0.6, alpha: 1), alpha: 0.85, chamfer: 0.4)
        put(panel, 0, 0.275, L.lidDepth / 2, parent: lid)
        let screen = box(L.width - 1.2, 0.02, L.lidDepth - 1.6, NSColor(calibratedWhite: 0.03, alpha: 1))
        put(screen, 0, -0.02, L.lidDepth / 2 + 0.3, parent: lid)
        // ディスプレイ下端の T-CON / バックライト駆動基板
        put(box(22.0, 0.05, 1.1, NSColor(calibratedRed: 0.12, green: 0.28, blue: 0.22, alpha: 1), alpha: 0.85), 0, 0.02, 1.1, parent: lid)
        setLidAngle(lidAngle)

        // センサー
        let base = L.basePositions(sensors.map { ($0.key, $0.group) })
        for s in sensors {
            let radius: CGFloat = ["cpu_p", "cpu_e", "gpu", "soc"].contains(s.group) ? 0.095 : (s.group == "power" ? 0.18 : 0.28)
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
        // 閉じた状態（0°）からヒンジまわりに起こす（リアルタイム連動時に遅延しないようアニメーション無効）
        SCNTransaction.begin()
        SCNTransaction.animationDuration = 0
        lid.eulerAngles.x = -CGFloat(max(0, min(180, deg)) * .pi / 180)
        SCNTransaction.commit()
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
    @State private var liveLidAngle: Double?

    private func values() -> [String: Double] {
        Dictionary(uniqueKeysWithValues: store.sensors.map { s in
            (s.key, mode == .now ? s.last : (mode == .max ? s.max : s.min))
        })
    }

    private func rebuildIfNeeded() {
        let keys = Set(store.sensors.map(\.key))
        let angle = liveLidAngle ?? store.latest["lid.angle_deg"] ?? 110
        if tempScene == nil || tempScene?.keys != keys, !keys.isEmpty {
            tempScene = TempScene(sensors: store.sensors, lidAngle: angle)
        } else {
            tempScene?.setLidAngle(angle)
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
                HardwareLegend()
                Text("ドラッグで回転、スクロールで拡大、点をクリックで詳細。ファン・ロジックボード・M3（CPU/GPU）・メモリ・SSD・6 セルバッテリーの配置は MacBook Pro 14\" M3（A2918）の分解写真に基づき、各温度センサーは SMC キー名と実測から部品位置を推定しています。フタは記録した角度で開いています。")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .onAppear(perform: rebuildIfNeeded)
        .onChange(of: store.refreshedAt) { rebuildIfNeeded() }
        .onChange(of: mode) { rebuildIfNeeded() }
        .onChange(of: selected) { rebuildIfNeeded() }
        .task {
            guard let reader = LidAngleReader() else { return }
            defer { reader.close() }
            while !Task.isCancelled {
                if let a = reader.read() {
                    liveLidAngle = a
                    tempScene?.setLidAngle(a)
                }
                try? await Task.sleep(for: .milliseconds(40))
            }
        }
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

struct HardwareLegend: View {
    private let items: [(String, Color)] = [
        ("M3 CPU/GPU", Color(red: 0.42, green: 0.28, blue: 0.32)),
        ("ユニファイドメモリ ×2", Color(red: 0.22, green: 0.42, blue: 0.74)),
        ("SSD (NAND ×2)", Color(white: 0.62)),
        ("ファン・ヒートパイプ", Color(red: 0.68, green: 0.40, blue: 0.22)),
        ("バッテリー (6セル)", Color(red: 0.26, green: 0.36, blue: 0.54)),
        ("ロジックボード", Color(red: 0.12, green: 0.32, blue: 0.24)),
        ("スピーカー", Color(white: 0.28)),
    ]

    var body: some View {
        HStack(spacing: 14) {
            ForEach(items, id: \.0) { label, color in
                HStack(spacing: 5) {
                    RoundedRectangle(cornerRadius: 2).fill(color).frame(width: 10, height: 10)
                    Text(label).font(.caption).foregroundStyle(.secondary)
                }
            }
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
