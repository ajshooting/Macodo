//! データ置き場のパス。
//!
//! 既定: `~/Library/Application Support/Macodo/`
//! 開発・テスト時は環境変数 `MACODO_DATA_DIR` か CLI の `--data-dir` で差し替える。

use std::path::PathBuf;

pub const DB_FILE: &str = "macodo.sqlite3";
pub const CONFIG_FILE: &str = "config.json";
pub const ENV_DATA_DIR: &str = "MACODO_DATA_DIR";

pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(ENV_DATA_DIR) {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Library").join("Application Support").join("Macodo")
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub dir: PathBuf,
}

impl Paths {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Paths { dir: dir.unwrap_or_else(default_data_dir) }
    }

    pub fn db(&self) -> PathBuf {
        self.dir.join(DB_FILE)
    }

    pub fn config(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }

    /// 二重起動防止のロックファイル
    pub fn lock(&self) -> PathBuf {
        self.dir.join("macodod.lock")
    }

    /// DB 本体 + WAL + SHM の合計バイト数。
    pub fn db_total_bytes(&self) -> u64 {
        let db = self.db();
        let mut total = 0;
        for suffix in ["", "-wal", "-shm"] {
            let mut p = db.clone().into_os_string();
            p.push(suffix);
            if let Ok(m) = std::fs::metadata(PathBuf::from(p)) {
                total += m.len();
            }
        }
        total
    }
}
