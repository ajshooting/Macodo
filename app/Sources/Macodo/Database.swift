import Foundation
import SQLite3

/// 読み取り専用の SQLite 接続（書き手はデーモンだけ。docs/DATA.md）。
/// 読み取りは 1 文ずつの自動コミットなので、WAL のチェックポイントを長く止めない。
final class Database {
    enum DBError: LocalizedError {
        case missing(String)
        case open(String)
        case tooNew(Int64)
        case query(String)

        var errorDescription: String? {
            switch self {
            case .missing(let p): return "データベースがまだありません（\(p)）。デーモンを起動すると作られます。"
            case .open(let m): return "データベースを開けません: \(m)"
            case .tooNew(let v): return "データベースの版（v\(v)）がこのアプリより新しいです。Macodo を更新してください。"
            case .query(let m): return "読み取りに失敗しました: \(m)"
            }
        }
    }

    /// このアプリが読めるスキーマの版（crates/macodo-core/src/schema.rs と合わせる）
    static let supportedSchema: Int64 = 1

    private var handle: OpaquePointer?

    init(path: String) throws {
        guard FileManager.default.fileExists(atPath: path) else { throw DBError.missing(path) }
        var h: OpaquePointer?
        let rc = sqlite3_open_v2(path, &h, SQLITE_OPEN_READONLY | SQLITE_OPEN_FULLMUTEX, nil)
        guard rc == SQLITE_OK, let h else {
            let msg = h.map { String(cString: sqlite3_errmsg($0)) } ?? "rc=\(rc)"
            sqlite3_close(h)
            throw DBError.open(msg)
        }
        handle = h
        sqlite3_busy_timeout(h, 3000)
        let version = try query("PRAGMA user_version").first?.first?.int ?? 0
        if version > Self.supportedSchema { throw DBError.tooNew(version) }
    }

    deinit {
        sqlite3_close(handle)
    }

    enum Value {
        case int(Int64), real(Double), text(String), null

        var double: Double? {
            switch self {
            case .int(let i): return Double(i)
            case .real(let d): return d
            default: return nil
            }
        }

        var int: Int64? {
            switch self {
            case .int(let i): return i
            case .real(let d): return Int64(d)
            default: return nil
            }
        }

        var string: String? {
            if case .text(let s) = self { return s }
            return nil
        }
    }

    private static let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)

    func query(_ sql: String, _ args: [Any?] = []) throws -> [[Value]] {
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(handle, sql, -1, &stmt, nil) == SQLITE_OK else {
            throw DBError.query(String(cString: sqlite3_errmsg(handle)))
        }
        defer { sqlite3_finalize(stmt) }
        for (i, a) in args.enumerated() {
            let idx = Int32(i + 1)
            switch a {
            case let v as Int: sqlite3_bind_int64(stmt, idx, Int64(v))
            case let v as Int64: sqlite3_bind_int64(stmt, idx, v)
            case let v as Double: sqlite3_bind_double(stmt, idx, v)
            case let v as String: sqlite3_bind_text(stmt, idx, v, -1, Self.transient)
            default: sqlite3_bind_null(stmt, idx)
            }
        }
        var rows: [[Value]] = []
        let n = sqlite3_column_count(stmt)
        while true {
            let rc = sqlite3_step(stmt)
            if rc == SQLITE_DONE { break }
            guard rc == SQLITE_ROW else { throw DBError.query(String(cString: sqlite3_errmsg(handle))) }
            var row: [Value] = []
            row.reserveCapacity(Int(n))
            for c in 0..<n {
                switch sqlite3_column_type(stmt, c) {
                case SQLITE_INTEGER: row.append(.int(sqlite3_column_int64(stmt, c)))
                case SQLITE_FLOAT: row.append(.real(sqlite3_column_double(stmt, c)))
                case SQLITE_TEXT: row.append(.text(String(cString: sqlite3_column_text(stmt, c))))
                default: row.append(.null)
                }
            }
            rows.append(row)
        }
        return rows
    }
}
