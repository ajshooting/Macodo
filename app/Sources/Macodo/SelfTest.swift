import Foundation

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
        print("  dims apps: \(s.dims("apps.app.active_s").count)  keys: \(s.dims("input.key.presses").count)  layout: \(s.keyboardLayout)")
        print("  config: sample=\(s.configInt(["sample_interval_secs"], default: 5))s flush=\(s.configInt(["flush_every_minutes"], default: 1))min")
        print("OK")
        exit(0)
    }
}
