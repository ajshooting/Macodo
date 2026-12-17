import AppKit
import Foundation
import SwiftUI

/// `Macodo --selftest`: DB を読んで要約を標準出力に出し、終了コードで結果を返す。
enum SelfTest {
    @MainActor
    static func run() -> Never {
        let s = DataStore()
        s.refresh()
        if let e = s.error {
            print("ERROR: \(e)")
            exit(1)
        }
        print("db: \(Paths.db.path) (\(Fmt.bytes(Double(s.dbBytes))))")
        print("daemon: \(s.daemonAlive ? "alive" : "stopped") pid=\(s.daemonPid.map(String.init) ?? "-") last_flush=\(s.lastFlush.map(Fmt.ago) ?? "-")")
        print("metrics: \(s.metrics.count)  lifetime counters: \(s.lifetime.count)  today: \(s.today.count)  gauges: \(s.latest.count)")
        print("collectors: " + s.collectors.map { "\($0.id)=\($0.state ?? "-")" }.joined(separator: " "))
        for k in ["input.keystrokes", "energy.system_j", "net.rx_bytes", "system.awake_s"] {
            let unit = s.metrics[k]?.unit ?? ""
            print("  today \(Labels.name(k)): \(Fmt.value(s.today[k] ?? 0, unit: unit))")
        }
        for (k, p) in [("energy.system_w", Period.today), ("input.keystrokes", .week), ("battery.raw_max_mah", .all)] {
            print("  series \(k) [\(p.rawValue)]: \(s.series(k, p).count) points")
        }
        print("  dims apps: \(s.dims("apps.app.active_s").count)  keys: \(s.dims("input.key.presses").count)  media keys: \(s.dims("input.media_key.presses").count)  layout: \(s.keyboardLayout)")
        print("  config: sample=\(s.configInt(["sample_interval_secs"], default: 5))s flush=\(s.configInt(["flush_every_minutes"], default: 1))min")
        print("OK")
        exit(0)
    }
}

/// `Macodo --snapshot <フォルダ>`: 主な画面と 3D の温度マップを PNG に書き出す（画面を見られないエージェントの確認用）。
enum Snapshot {
    @MainActor
    static func run(dir: String) -> Never {
        let s = DataStore()
        s.refresh()
        let out = URL(fileURLWithPath: dir)
        try? FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)

        func save(_ img: NSImage?, _ name: String) {
            guard let img, let tiff = img.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
                  let png = rep.representation(using: .png, properties: [:]) else {
                print("failed: \(name)")
                return
            }
            try? png.write(to: out.appendingPathComponent("\(name).png"))
            print("wrote \(name).png")
        }
        func render(_ v: some View, _ name: String) {
            let r = ImageRenderer(content: v.environment(s).padding(20).frame(width: 1100).background(Color.white))
            r.scale = 1
            save(r.nsImage, name)
        }
        render(OdometerView(), "odometer")
        render(RhythmView(), "rhythm")
        render(LidAngleView(), "lid")
        render(DevicesView(), "devices")
        render(KeyboardView(), "keyboard")
        render(SettingsView(), "settings")
        if !s.sensors.isEmpty {
            let scene = TempScene(sensors: s.sensors, lidAngle: s.latest["lid.angle_deg"] ?? 110)
            scene.update(values: Dictionary(uniqueKeysWithValues: s.sensors.map { ($0.key, $0.last) }), selected: nil)
            save(scene.snapshot(size: CGSize(width: 1200, height: 800)), "tempmap")
            render(GroupList(sensors: s.sensors, mode: .now).frame(width: 260), "tempgroups")
        } else {
            print("no sensors yet")
        }
        let liveScene = LiveAttitudeScene(lidAngle: s.latest["lid.angle_deg"] ?? 110)
        save(liveScene.snapshot(size: CGSize(width: 1200, height: 800)), "live3d")
        exit(0)
    }
}
