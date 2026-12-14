import Foundation

/// 単位ごとの表示（CLI の cli.rs の fmt_* と揃える）。
enum Fmt {
    static func count(_ v: Double) -> String {
        let f = NumberFormatter()
        f.numberStyle = .decimal
        f.maximumFractionDigits = 0
        return f.string(from: NSNumber(value: v.rounded())) ?? "\(Int(v))"
    }

    static func bytes(_ v: Double) -> String {
        let units = ["B", "KB", "MB", "GB", "TB", "PB"]
        var x = v
        var i = 0
        while abs(x) >= 1000, i < units.count - 1 {
            x /= 1000
            i += 1
        }
        return i == 0 ? String(format: "%.0f B", x) : String(format: "%.2f %@", x, units[i])
    }

    static func duration(_ s: Double) -> String {
        if s < 60 { return String(format: "%.0f 秒", s) }
        if s < 3600 { return String(format: "%.1f 分", s / 60) }
        if s < 172_800 { return String(format: "%.1f 時間", s / 3600) }
        return String(format: "%.1f 日", s / 86_400)
    }

    static func energy(_ j: Double) -> String {
        if j >= 3.6e6 { return String(format: "%.3f kWh", j / 3.6e6) }
        if j >= 3600 { return String(format: "%.1f Wh", j / 3600) }
        return String(format: "%.0f J", j)
    }

    static func distance(_ m: Double) -> String {
        m >= 1000 ? String(format: "%.2f km", m / 1000) : String(format: "%.1f m", m)
    }

    static func value(_ v: Double, unit: String) -> String {
        switch unit {
        case "bytes": return bytes(v)
        case "s": return duration(v)
        case "us": return v < 1e6 ? String(format: "%.1f ms", v / 1e3) : duration(v / 1e6)
        case "J": return energy(v)
        case "W": return String(format: "%.1f W", v)
        case "m": return distance(v)
        case "rpm": return String(format: "%.0f rpm", v)
        case "deg": return String(format: "%.0f°", v)
        case "rev": return count(v) + " 回転"
        case "%": return String(format: "%.1f %%", v)
        case "degC": return String(format: "%.1f ℃", v)
        case "mAh": return String(format: "%.0f mAh", v)
        case "h": return count(v) + " 時間"
        default: return count(v)
        }
    }

    static func ago(_ d: Date) -> String {
        let s = Date().timeIntervalSince(d)
        if s < 90 { return "\(Int(s)) 秒前" }
        if s < 5400 { return "\(Int(s / 60)) 分前" }
        return "\(Int(s / 3600)) 時間前"
    }
}
