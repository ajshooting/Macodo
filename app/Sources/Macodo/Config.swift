import Foundation

/// データ置き場（デーモンと同じ規則: MACODO_DATA_DIR → ~/Library/Application Support/Macodo）
enum Paths {
    static var dataDir: URL {
        if let d = ProcessInfo.processInfo.environment["MACODO_DATA_DIR"], !d.isEmpty {
            return URL(fileURLWithPath: d)
        }
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/Macodo")
    }

    static var db: URL { dataDir.appendingPathComponent("macodo.sqlite3") }
    static var config: URL { dataDir.appendingPathComponent("config.json") }

    /// DB 本体 + WAL + SHM のバイト数
    static func dbBytes() -> Int64 {
        ["", "-wal", "-shm"].reduce(Int64(0)) { sum, suffix in
            let attrs = try? FileManager.default.attributesOfItem(atPath: db.path + suffix)
            return sum + ((attrs?[.size] as? NSNumber)?.int64Value ?? 0)
        }
    }

    /// 同梱のデーモン（Macodo.app/Contents/MacOS/macodod）。開発時は MACODO_DAEMON で指定できる。
    static var daemonBinary: URL? {
        if let p = ProcessInfo.processInfo.environment["MACODO_DAEMON"], FileManager.default.isExecutableFile(atPath: p) {
            return URL(fileURLWithPath: p)
        }
        if let u = Bundle.main.url(forAuxiliaryExecutable: "macodod") { return u }
        return nil
    }
}

/// config.json の読み書き（docs/DATA.md の取り決め）。
/// - 自分が知っている項目だけを書き換え、知らないキーはそのまま残す
/// - 一時ファイルに書いて rename で置き換える（デーモンが読みかけを掴まない）
enum ConfigFile {
    static func load() -> [String: Any] {
        guard let data = try? Data(contentsOf: Paths.config),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return [:] }
        return obj
    }

    static func save(_ obj: [String: Any]) throws {
        try FileManager.default.createDirectory(at: Paths.dataDir, withIntermediateDirectories: true)
        var o = obj
        if o["schema"] == nil { o["schema"] = 1 }
        let data = try JSONSerialization.data(withJSONObject: o, options: [.prettyPrinted, .sortedKeys])
        let tmp = Paths.config.appendingPathExtension("tmp")
        try data.write(to: tmp)
        _ = try FileManager.default.replaceItemAt(Paths.config, withItemAt: tmp)
    }

    /// config.json に書かれたオン/オフ。書かれていなければ nil（既定はデーモンが知っている。DataStore.isEnabled）。
    static func explicitEnabled(_ obj: [String: Any], collector: String) -> Bool? {
        let cols = obj["collectors"] as? [String: Any]
        let c = cols?[collector] as? [String: Any]
        return c?["enabled"] as? Bool
    }

    static func setEnabled(_ collector: String, _ on: Bool) throws {
        var obj = load()
        var cols = obj["collectors"] as? [String: Any] ?? [:]
        var c = cols[collector] as? [String: Any] ?? [:]
        c["enabled"] = on
        cols[collector] = c
        obj["collectors"] = cols
        try save(obj)
    }

    static func intValue(_ obj: [String: Any], _ path: [String], default d: Int) -> Int {
        var cur: Any? = obj
        for p in path { cur = (cur as? [String: Any])?[p] }
        return (cur as? NSNumber)?.intValue ?? d
    }

    static func setInt(_ path: [String], _ v: Int) throws {
        var obj = load()
        if path.count == 1 {
            obj[path[0]] = v
        } else if path.count == 2 {
            var inner = obj[path[0]] as? [String: Any] ?? [:]
            inner[path[1]] = v
            obj[path[0]] = inner
        }
        try save(obj)
    }
}
