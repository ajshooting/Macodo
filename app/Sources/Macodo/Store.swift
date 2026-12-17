import CoreGraphics
import Foundation
import Observation

struct MetricInfo {
    let key: String
    let collector: String
    let kind: String
    let unit: String
    let dimKind: String?
    var isGauge: Bool { kind == "gauge" }
}

struct CollectorRow: Identifiable {
    let id: String
    let title: String
    let description: String
    let permission: String?
    let toggleable: Bool
    let state: String?
    let detail: String?
    let errorCount: Int64
    let lastError: String?
    let coveredUntil: Date?
    /// デーモンが今オンとして扱っているか（config.json に書かれていない機能の既定を知るのに使う）
    let enabledByDaemon: Bool?
}

struct DimRow: Identifiable {
    var id: String { key }
    let key: String
    let label: String?
    let value: Double
}

struct SensorRow: Identifiable {
    var id: String { key }
    let key: String
    let group: String
    let last: Double
    let lastAt: Date
    let max: Double
    let maxAt: Date
    let min: Double
}

struct EventRow: Identifiable {
    let id = UUID()
    let date: Date
    let kind: String
    let detail: String?
}

struct Point: Identifiable {
    var id: Double { date.timeIntervalSince1970 }
    let date: Date
    let value: Double
    let lo: Double?
    let hi: Double?
}

enum Period: String, CaseIterable, Identifiable {
    case today = "今日", week = "7日", month = "30日", year = "1年", all = "全期間"
    var id: String { rawValue }
}

/// DB からの読み出し（読み取り専用）。画面は 30 秒ごとに `refresh()` する。
@Observable
@MainActor
final class DataStore {
    var error: String?
    var metrics: [String: MetricInfo] = [:]
    var lifetime: [String: Double] = [:]
    var today: [String: Double] = [:]
    var latest: [String: Double] = [:]
    var collectors: [CollectorRow] = []
    var events: [EventRow] = []
    var sensors: [SensorRow] = []
    var lastFlush: Date?
    var daemonPid: Int32?
    var daemonAlive = false
    var daemonVersion: String?
    var daemonStarted: Date?
    var dbBytes: Int64 = 0
    var longestUptime: TimeInterval?
    var keyboardLayout = "JIS"
    var config: [String: Any] = [:]
    var refreshedAt: Date?

    private var db: Database?
    private var lastAutoRestart = Date.distantPast
    private var lastSelfHeal = Date.distantPast
    /// 自己修復をしたときの知らせ（画面に出す）。記録の再開（それより新しい書き込み）を確かめたら消す
    var notice: String?
    private var noticeAt = Date.distantPast

    /// 記録が止まっているか（書き込み間隔 + 2 分 以上、新しい書き込みが無い）
    var recordingStalled: Bool {
        guard let f = lastFlush else { return false }
        // 書き込み間隔（既定 1 分）+ 2 分 以上書いていなければ止まっている（起動直後は除く）。
        // 眠っている間は書かないのが正しいので、最後に起きた時刻からも数える（起きた直後に誤って止まったと判定しない）
        let limit = Double(max(1, configInt(["flush_every_minutes"], default: 1)) * 60 + 120)
        let since = daemonStarted.map { Date().timeIntervalSince($0) } ?? .infinity
        let awake = Self.lastWake().map { Date().timeIntervalSince($0) } ?? .infinity
        return Date().timeIntervalSince(f) > limit && awake > limit && (!daemonAlive || since > limit)
    }

    /// 最後にスリープから起きた時刻（`kern.waketime`。デーモンと同じ値）
    static func lastWake() -> Date? {
        var tv = timeval()
        var size = MemoryLayout<timeval>.size
        guard sysctlbyname("kern.waketime", &tv, &size, nil, 0) == 0, tv.tv_sec > 0 else { return nil }
        return Date(timeIntervalSince1970: TimeInterval(tv.tv_sec) + TimeInterval(tv.tv_usec) / 1e6)
    }

    /// 知らせを出す（記録が再開したら refresh で消える）
    func setNotice(_ text: String) {
        notice = text
        noticeAt = Date()
    }

    private func open() throws -> Database {
        if let db { return db }
        let d = try Database(path: Paths.db.path)
        db = d
        return d
    }

    func refresh() {
        config = ConfigFile.load()
        dbBytes = Paths.dbBytes()
        do {
            let db = try open()
            if metrics.isEmpty {
                for r in try db.query("SELECT key, collector, kind, unit, dim_kind FROM metric") {
                    guard let k = r[0].string else { continue }
                    metrics[k] = MetricInfo(key: k, collector: r[1].string ?? "", kind: r[2].string ?? "counter",
                                            unit: r[3].string ?? "", dimKind: r[4].string)
                }
            }
            lifetime = dict(try db.query("SELECT key, value FROM v_lifetime_counter"))
            let midnight = Calendar.current.startOfDay(for: Date()).timeIntervalSince1970
            today = dict(try db.query(
                "SELECT key, SUM(value) FROM v_sample_1m WHERE kind = 'counter' AND ts >= ? GROUP BY key", [Int64(midnight)]))
            var lat: [String: Double] = [:]
            for r in try db.query("""
                SELECT key, value FROM v_sample_1m
                WHERE kind = 'gauge' AND ts >= (SELECT MAX(ts) FROM sample_1m) - 7200 ORDER BY ts
                """) {
                if let k = r[0].string, let v = r[1].double { lat[k] = v }
            }
            latest = lat
            collectors = try db.query("""
                SELECT c.id, c.title, c.description, c.permission, c.toggleable, s.state, s.detail,
                       COALESCE(s.error_count, 0), s.last_error,
                       (SELECT end_ts FROM coverage WHERE collector = c.id ORDER BY id DESC LIMIT 1), s.enabled
                FROM collector c LEFT JOIN collector_status s ON s.collector = c.id ORDER BY c.sort_order
                """).map { r in
                CollectorRow(id: r[0].string ?? "", title: r[1].string ?? "", description: r[2].string ?? "",
                             permission: r[3].string, toggleable: (r[4].int ?? 1) != 0, state: r[5].string,
                             detail: r[6].string, errorCount: r[7].int ?? 0, lastError: r[8].string,
                             coveredUntil: r[9].int.map { Date(timeIntervalSince1970: TimeInterval($0)) },
                             enabledByDaemon: r[10].int.map { $0 != 0 })
            }
            let kv = Dictionary(uniqueKeysWithValues: try db.query("SELECT key, value FROM kv").compactMap { r -> (String, String)? in
                guard let k = r[0].string, let v = r[1].string else { return nil }
                return (k, v)
            })
            lastFlush = kv["daemon.last_flush"].flatMap(TimeInterval.init).map(Date.init(timeIntervalSince1970:))
            daemonPid = kv["daemon.pid"].flatMap(Int32.init)
            daemonVersion = kv["daemon.version"]
            daemonStarted = kv["daemon.started"].flatMap(TimeInterval.init).map(Date.init(timeIntervalSince1970:))
            daemonAlive = daemonPid.map { kill($0, 0) == 0 } ?? false
            if notice != nil, let f = lastFlush, f > noticeAt { notice = nil }
            longestUptime = try db.query("SELECT MAX(last_seen - boot_ts) FROM boot_session").first?.first?.double
            if let l = try db.query("SELECT detail FROM event WHERE kind = 'keyboard_layout' ORDER BY ts DESC LIMIT 1").first?.first?.string {
                keyboardLayout = l
            }
            // sensor 表は v2 から（古い DB では無い）。校正定数を除き、最新のグループ分類で正規化する
            sensors = ((try? db.query("SELECT key, grp, last, last_ts, max, max_ts, min FROM sensor WHERE kind = 'temp' ORDER BY key")) ?? []).compactMap { r in
                let key = r[0].string ?? ""
                guard !key.isEmpty, !SensorLayout.excludedKeys.contains(key) else { return nil }
                let grp = SensorLayout.effectiveGroup(key: key, fallback: r[1].string ?? "other")
                return SensorRow(key: key, group: grp, last: r[2].double ?? 0,
                                 lastAt: Date(timeIntervalSince1970: r[3].double ?? 0), max: r[4].double ?? 0,
                                 maxAt: Date(timeIntervalSince1970: r[5].double ?? 0), min: r[6].double ?? 0)
            }
            events = try db.query("SELECT ts, kind, detail FROM event ORDER BY ts DESC LIMIT 50").map { r in
                EventRow(date: Date(timeIntervalSince1970: r[0].double ?? 0), kind: r[1].string ?? "", detail: r[2].string)
            }
            error = nil
            autoRestartIfPermissionGranted()
            selfHealIfStalled()
        } catch {
            self.error = error.localizedDescription
            db = nil
        }
        refreshedAt = Date()
    }

    private func dict(_ rows: [[Database.Value]]) -> [String: Double] {
        var out: [String: Double] = [:]
        for r in rows {
            if let k = r[0].string, let v = r[1].double { out[k] = v }
        }
        return out
    }

    /// デーモンとアプリは同じ「Macodo」の入力監視の許可を使う。許可は起動時に読まれるので、
    /// アプリ側で許可が見えたのにデーモンがまだ「権限なし」なら起動し直す（多くても 1 分に 1 回）。
    @discardableResult
    func autoRestartIfPermissionGranted() -> Bool {
        // 状態は今のデーモンが最初に書き込んだ後でないと古い可能性がある（起動し直した直後など）
        guard daemonAlive, let started = daemonStarted, let flushed = lastFlush, flushed > started,
              collectors.first(where: { $0.id == "keyboard" })?.state == "permission",
              isEnabled("keyboard") || isEnabled("shortcuts"),
              Date().timeIntervalSince(lastAutoRestart) > 60,
              Agent.state == .enabled,
              CGPreflightListenEventAccess()
        else { return false }
        lastAutoRestart = Date()
        return Agent.restartDaemon()
    }

    /// 自動起動は有効なのに記録が止まっていたら、登録し直して起動させる（多くても 10 分に 1 回）。
    /// 例: アプリの署名が変わり、登録時の起動制約に合わなくなったとき（OS_REASON_CODESIGNING）。
    func selfHealIfStalled() {
        guard recordingStalled, Agent.state == .enabled, Agent.isInApplications,
              Date().timeIntervalSince(lastSelfHeal) > 600
        else { return }
        lastSelfHeal = Date()
        do {
            try Agent.reregister()
            setNotice("記録が止まっていたので、自動起動を登録し直しました。")
        } catch {
            setNotice("記録が止まっています。設定の「常駐と許可」から自動起動を有効にし直してください（\(error.localizedDescription)）")
        }
    }

    // MARK: - ディメンション（ランキング）

    func dims(_ key: String, limit: Int = 20) -> [DimRow] {
        guard let db = try? open() else { return [] }
        let rows = (try? db.query(
            "SELECT dim_key, dim_label, value FROM v_lifetime_dim WHERE key = ? ORDER BY value DESC LIMIT ?", [key, limit])) ?? []
        return rows.map { DimRow(key: $0[0].string ?? "", label: $0[1].string, value: $0[2].double ?? 0) }
    }

    // MARK: - 時系列

    private func doneUntil(_ db: Database, _ level: String) -> Double {
        (try? db.query("SELECT done_until FROM rollup_state WHERE level = ?", [level]).first?.first?.double) ?? 0
    }

    private struct Raw {
        let ts: Double
        let value: Double
        let lo: Double?
        let hi: Double?
        let cov: Double?
    }

    private func fetch(_ db: Database, _ table: String, _ key: String, from: Double, to: Double) -> [Raw] {
        guard to > from else { return [] }
        let sql = """
            SELECT s.ts, s.value, s.min, s.max, s.cov FROM \(table) s JOIN metric m ON m.id = s.metric_id
            WHERE m.key = ? AND s.ts >= ? AND s.ts < ? ORDER BY s.ts
            """
        let rows = (try? db.query(sql, [key, Int64(from), Int64(to.rounded(.up))])) ?? []
        return rows.map { Raw(ts: $0[0].double ?? 0, value: $0[1].double ?? 0, lo: $0[2].double, hi: $0[3].double, cov: $0[4].double) }
    }

    /// 期間に合わせて粒度を選ぶ: 今日 = 5 分、7 日 / 30 日 = 1 時間、1 年 / 全期間 = 1 日。
    /// まだロールアップされていない直近ぶんは 1 分データから集計して足す。
    func series(_ key: String, _ period: Period) -> [Point] {
        guard let db = try? open(), let info = metrics[key] else { return [] }
        let now = Date().timeIntervalSince1970
        let cal = Calendar.current
        var raws: [Raw] = []
        let bucket: (Double) -> Double
        switch period {
        case .today:
            let from = cal.startOfDay(for: Date()).timeIntervalSince1970
            raws = fetch(db, "sample_1m", key, from: from, to: now + 60)
            bucket = { floor($0 / 300) * 300 }
        case .week, .month:
            let days: Double = period == .week ? 7 : 30
            let from = floor((now - days * 86_400) / 3600) * 3600
            let h = doneUntil(db, "1h")
            raws = fetch(db, "sample_1h", key, from: from, to: h) + fetch(db, "sample_1m", key, from: max(from, h), to: now + 60)
            bucket = { floor($0 / 3600) * 3600 }
        case .year, .all:
            let from = period == .year ? cal.startOfDay(for: Date(timeIntervalSinceNow: -365 * 86_400)).timeIntervalSince1970 : 0
            let d = doneUntil(db, "1d")
            raws = fetch(db, "sample_1d", key, from: from, to: d) + fetch(db, "sample_1m", key, from: max(from, d), to: now + 60)
            bucket = { cal.startOfDay(for: Date(timeIntervalSince1970: $0)).timeIntervalSince1970 }
        }
        // 同じバケットをまとめる（counter: 合計、gauge: 時間加重平均・最小・最大）
        var order: [Double] = []
        var acc: [Double: (sum: Double, w: Double, lo: Double, hi: Double)] = [:]
        for r in raws {
            let b = bucket(r.ts)
            let w = info.isGauge ? (r.cov ?? 1) : 1
            let lo = r.lo ?? r.value
            let hi = r.hi ?? r.value
            if var a = acc[b] {
                a.sum += info.isGauge ? r.value * w : r.value
                a.w += w
                a.lo = min(a.lo, lo)
                a.hi = max(a.hi, hi)
                acc[b] = a
            } else {
                order.append(b)
                acc[b] = (info.isGauge ? r.value * w : r.value, w, lo, hi)
            }
        }
        return order.compactMap { b in
            guard let a = acc[b] else { return nil }
            let v = info.isGauge ? (a.w > 0 ? a.sum / a.w : 0) : a.sum
            return Point(date: Date(timeIntervalSince1970: b), value: v, lo: info.isGauge ? a.lo : nil, hi: info.isGauge ? a.hi : nil)
        }
    }

    // MARK: - 生活リズム（曜日×時刻）

    /// 曜日（月=0〜日=6）× 時刻（0〜23）ごとの、1 日あたりの平均。`days` が nil なら全期間。
    func weekHourGrid(_ key: String, days: Int?) -> (grid: [[Double]], from: Date?) {
        var grid = Array(repeating: Array(repeating: 0.0, count: 24), count: 7)
        guard let db = try? open() else { return (grid, nil) }
        let now = Date().timeIntervalSince1970
        let from = days.map { now - Double($0) * 86_400 } ?? 0
        let h = doneUntil(db, "1h")
        let raws = fetch(db, "sample_1h", key, from: from, to: h) + fetch(db, "sample_1m", key, from: max(from, h), to: now + 60)
        guard let first = raws.first?.ts else { return (grid, nil) }
        let cal = Calendar.current
        for r in raws {
            let c = cal.dateComponents([.weekday, .hour], from: Date(timeIntervalSince1970: r.ts))
            guard let wd = c.weekday, let hr = c.hour else { continue }
            grid[(wd + 5) % 7][hr] += r.value
        }
        // 期間中にその曜日が何回あったかで割る（データのある最初の日から今日まで）
        var counts = Array(repeating: 0.0, count: 7)
        var d = cal.startOfDay(for: Date(timeIntervalSince1970: first))
        let end = Date()
        while d <= end {
            counts[(cal.component(.weekday, from: d) + 5) % 7] += 1
            d = cal.date(byAdding: .day, value: 1, to: d) ?? end.addingTimeInterval(1)
        }
        for w in 0..<7 where counts[w] > 0 {
            for hr in 0..<24 { grid[w][hr] /= counts[w] }
        }
        return (grid, Date(timeIntervalSince1970: first))
    }

    // MARK: - 設定

    /// config.json に書かれていればその値。無ければデーモンの扱い（registry の既定。任意の機能は既定でオフ）。
    func isEnabled(_ id: String) -> Bool {
        if let v = ConfigFile.explicitEnabled(config, collector: id) { return v }
        return collectors.first(where: { $0.id == id })?.enabledByDaemon ?? true
    }

    func setEnabled(_ id: String, _ on: Bool) {
        do {
            try ConfigFile.setEnabled(id, on)
            config = ConfigFile.load()
        } catch {
            self.error = "設定を保存できません: \(error.localizedDescription)"
        }
    }

    func configInt(_ path: [String], default d: Int) -> Int { ConfigFile.intValue(config, path, default: d) }

    func setConfigInt(_ path: [String], _ v: Int) {
        do {
            try ConfigFile.setInt(path, v)
            config = ConfigFile.load()
        } catch {
            self.error = "設定を保存できません: \(error.localizedDescription)"
        }
    }
}
