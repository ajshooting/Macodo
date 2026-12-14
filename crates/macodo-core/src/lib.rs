//! Macodo のコアライブラリ。
//!
//! OS には依存しない（ただし macOS 前提の時刻計算に libc を使う）部分をここに集める:
//! スキーマとマイグレーション、メトリクス定義（レジストリ）、1分バケットへの集計、
//! 累積カウンタの差分計算、ロールアップと保持期間、読み取りクエリ、エクスポート、設定ファイル。
//!
//! 収集（IOKit / sysctl / Mach 等）は `macodod` クレート側の責務。

pub mod config;
pub mod counter;
pub mod db;
pub mod export;
pub mod paths;
pub mod query;
pub mod record;
pub mod registry;
pub mod rollup;
pub mod schema;
pub mod store;
pub mod timeutil;

pub use rusqlite;

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    Json(serde_json::Error),
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Sql(e) => write!(f, "sqlite: {e}"),
            Error::Io(e) => write!(f, "io: {e}"),
            Error::Json(e) => write!(f, "json: {e}"),
            Error::Invalid(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}
