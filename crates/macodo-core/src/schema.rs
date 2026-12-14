//! スキーマとマイグレーション（`PRAGMA user_version`）。
//!
//! ルール:
//! - 既存のマイグレーションは**絶対に書き換えない**。変更は新しい要素を `MIGRATIONS` の末尾に足す。
//! - メトリクスの追加はマイグレーション不要（`registry.rs` に足すだけ）。
//! - 書き込み量を抑えるため、時系列表の主キーは `ts` 先頭（追記がページ末尾にまとまる）。
//!   メトリクス別の範囲検索が必要な 1h / 1d には別途インデックスを張る（書き込みは 1 時間に 1 回なので安い）。
//! - 値は REAL。整数値の REAL は SQLite がディスク上で整数として詰めて保存する。

pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

pub const MIGRATIONS: &[&str] = &[V1, V2];

const V1: &str = r#"
CREATE TABLE device (
    id          INTEGER PRIMARY KEY,
    hw_uuid     TEXT NOT NULL UNIQUE,
    model       TEXT,
    first_seen  INTEGER NOT NULL
);

-- registry.rs から起動時に同期される（アプリの設定画面はここを読む）
CREATE TABLE collector (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    description TEXT NOT NULL,
    permission  TEXT,
    toggleable  INTEGER NOT NULL,
    sort_order  INTEGER NOT NULL    -- 設定画面の並び順（registry の順）
) WITHOUT ROWID;

CREATE TABLE metric (
    id          INTEGER PRIMARY KEY,
    key         TEXT NOT NULL UNIQUE,
    collector   TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('counter', 'gauge')),
    unit        TEXT NOT NULL,
    dim_kind    TEXT
);

CREATE TABLE dim (
    id          INTEGER PRIMARY KEY,
    kind        TEXT NOT NULL,
    key         TEXT NOT NULL,
    label       TEXT,
    UNIQUE (kind, key)
);

-- counter: value = 区間合計, min/max/cov = NULL
-- gauge:   value = 時間加重平均, min/max, cov = 観測秒数
CREATE TABLE sample_1m (
    ts          INTEGER NOT NULL,
    device_id   INTEGER NOT NULL,
    metric_id   INTEGER NOT NULL,
    value       REAL NOT NULL,
    min         REAL,
    max         REAL,
    cov         REAL,
    PRIMARY KEY (ts, device_id, metric_id)
) WITHOUT ROWID;

CREATE TABLE sample_1h (
    ts          INTEGER NOT NULL,
    device_id   INTEGER NOT NULL,
    metric_id   INTEGER NOT NULL,
    value       REAL NOT NULL,
    min         REAL,
    max         REAL,
    cov         REAL,
    PRIMARY KEY (ts, device_id, metric_id)
) WITHOUT ROWID;
CREATE INDEX sample_1h_by_metric ON sample_1h (metric_id, ts);

-- ts = ローカル日の 0:00 (UNIX 秒)
CREATE TABLE sample_1d (
    ts          INTEGER NOT NULL,
    device_id   INTEGER NOT NULL,
    metric_id   INTEGER NOT NULL,
    value       REAL NOT NULL,
    min         REAL,
    max         REAL,
    cov         REAL,
    PRIMARY KEY (ts, device_id, metric_id)
) WITHOUT ROWID;
CREATE INDEX sample_1d_by_metric ON sample_1d (metric_id, ts);

-- ディメンション別（キー別・アプリ別・IF別など）。1 時間より細かい粒度は持たない。
CREATE TABLE dim_1h (
    ts          INTEGER NOT NULL,
    device_id   INTEGER NOT NULL,
    metric_id   INTEGER NOT NULL,
    dim_id      INTEGER NOT NULL,
    value       REAL NOT NULL,
    PRIMARY KEY (ts, device_id, metric_id, dim_id)
) WITHOUT ROWID;

CREATE TABLE dim_1d (
    ts          INTEGER NOT NULL,
    device_id   INTEGER NOT NULL,
    metric_id   INTEGER NOT NULL,
    dim_id      INTEGER NOT NULL,
    value       REAL NOT NULL,
    PRIMARY KEY (ts, device_id, metric_id, dim_id)
) WITHOUT ROWID;
CREATE INDEX dim_1d_by_metric ON dim_1d (metric_id, dim_id, ts);

-- 状態遷移・出来事（スリープ/復帰、AC 抜き差し、フタ開閉、ロック、起動、デーモン開始/停止 …）
CREATE TABLE event (
    id          INTEGER PRIMARY KEY,
    ts          REAL NOT NULL,
    device_id   INTEGER NOT NULL,
    kind        TEXT NOT NULL,
    detail      TEXT
);
CREATE INDEX event_by_ts ON event (ts);
CREATE INDEX event_by_kind ON event (kind, ts);

-- コレクターが観測できていた区間 [start_ts, end_ts)。
-- 区間内で sample 行が無い = 0、区間外 = 不明 (NULL)。
CREATE TABLE coverage (
    id          INTEGER PRIMARY KEY,
    device_id   INTEGER NOT NULL,
    collector   TEXT NOT NULL,
    start_ts    INTEGER NOT NULL,
    end_ts      INTEGER NOT NULL
);
CREATE INDEX coverage_by_collector ON coverage (collector, end_ts);

CREATE TABLE collector_status (
    collector     TEXT PRIMARY KEY,
    enabled       INTEGER NOT NULL,
    state         TEXT NOT NULL,   -- ok | disabled | unavailable | permission | error | crashed
    detail        TEXT,
    last_error_ts INTEGER,
    last_error    TEXT,
    error_count   INTEGER NOT NULL DEFAULT 0,
    updated_at    INTEGER NOT NULL
) WITHOUT ROWID;

-- 累積カウンタの前回生値。差分と同じトランザクションで更新する（counter.rs 参照）。
CREATE TABLE counter_state (
    key         TEXT PRIMARY KEY,
    boot_uuid   TEXT NOT NULL,
    raw         INTEGER NOT NULL,
    ts          INTEGER NOT NULL
) WITHOUT ROWID;

-- 起動セッション。最長無再起動記録 = max(last_seen - boot_ts)
CREATE TABLE boot_session (
    boot_uuid   TEXT PRIMARY KEY,
    device_id   INTEGER NOT NULL,
    boot_ts     INTEGER NOT NULL,
    last_seen   INTEGER NOT NULL
) WITHOUT ROWID;

-- ロールアップ済みの境界（この ts より前は集約済み）
CREATE TABLE rollup_state (
    level       TEXT PRIMARY KEY,  -- '1h' | '1d'
    done_until  INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE kv (
    key         TEXT PRIMARY KEY,
    value       TEXT
) WITHOUT ROWID;

-- ---- アプリ・エクスポート向けビュー ----
CREATE VIEW v_sample_1m AS
    SELECT s.ts, s.device_id, m.key, m.collector, m.kind, m.unit, s.value, s.min, s.max, s.cov
    FROM sample_1m s JOIN metric m ON m.id = s.metric_id;
CREATE VIEW v_sample_1h AS
    SELECT s.ts, s.device_id, m.key, m.collector, m.kind, m.unit, s.value, s.min, s.max, s.cov
    FROM sample_1h s JOIN metric m ON m.id = s.metric_id;
CREATE VIEW v_sample_1d AS
    SELECT s.ts, s.device_id, m.key, m.collector, m.kind, m.unit, s.value, s.min, s.max, s.cov
    FROM sample_1d s JOIN metric m ON m.id = s.metric_id;
CREATE VIEW v_dim_1h AS
    SELECT x.ts, x.device_id, m.key, d.kind AS dim_kind, d.key AS dim_key, d.label AS dim_label, m.unit, x.value
    FROM dim_1h x JOIN metric m ON m.id = x.metric_id JOIN dim d ON d.id = x.dim_id;
CREATE VIEW v_dim_1d AS
    SELECT x.ts, x.device_id, m.key, d.kind AS dim_kind, d.key AS dim_key, d.label AS dim_label, m.unit, x.value
    FROM dim_1d x JOIN metric m ON m.id = x.metric_id JOIN dim d ON d.id = x.dim_id;

-- 生涯累計（カウンタのみ）= 日次ロールアップ済みの分 + それ以降の 1 分データ
CREATE VIEW v_lifetime_counter AS
    WITH b AS (SELECT COALESCE((SELECT done_until FROM rollup_state WHERE level = '1d'), 0) AS until)
    SELECT m.key, m.collector, m.unit, SUM(x.value) AS value
    FROM metric m JOIN (
        SELECT metric_id, value FROM sample_1d, b WHERE sample_1d.ts < b.until
        UNION ALL
        SELECT metric_id, value FROM sample_1m, b WHERE sample_1m.ts >= b.until
    ) x ON x.metric_id = m.id
    WHERE m.kind = 'counter'
    GROUP BY m.id;

-- ディメンション別の生涯累計 = 日次ロールアップ済み + それ以降の 1 時間データ
CREATE VIEW v_lifetime_dim AS
    WITH b AS (SELECT COALESCE((SELECT done_until FROM rollup_state WHERE level = '1d'), 0) AS until)
    SELECT m.key, d.kind AS dim_kind, d.key AS dim_key, d.label AS dim_label, m.unit, SUM(x.value) AS value
    FROM (
        SELECT metric_id, dim_id, value FROM dim_1d, b WHERE dim_1d.ts < b.until
        UNION ALL
        SELECT metric_id, dim_id, value FROM dim_1h, b WHERE dim_1h.ts >= b.until
    ) x JOIN metric m ON m.id = x.metric_id JOIN dim d ON d.id = x.dim_id
    GROUP BY x.metric_id, x.dim_id;
"#;

/// v2: センサーごとの最新値と生涯の最高・最低（温度センサーなど、数が多く時系列にはしないもの）。
const V2: &str = r#"
CREATE TABLE sensor (
    device_id   INTEGER NOT NULL,
    kind        TEXT NOT NULL,     -- 'temp'
    key         TEXT NOT NULL,     -- SMC のキー（例: Tp0Q）
    grp         TEXT NOT NULL,     -- 部品の推定（cpu_p / gpu / battery / display ...）
    last        REAL NOT NULL,
    last_ts     INTEGER NOT NULL,
    max         REAL NOT NULL,
    max_ts      INTEGER NOT NULL,
    min         REAL NOT NULL,
    min_ts      INTEGER NOT NULL,
    PRIMARY KEY (device_id, kind, key)
) WITHOUT ROWID;
"#;
