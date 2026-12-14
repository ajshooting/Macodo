//! 接続の開設とマイグレーション。
//!
//! 書き手はデーモンだけ（単一ライター）。アプリと CLI の参照系は `open_readonly` を使う。

use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

use crate::schema::{MIGRATIONS, SCHEMA_VERSION};
use crate::{Error, Result};

fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// 書き込み用に開く（無ければ作成）。WAL・incremental auto_vacuum を設定し、マイグレーションする。
pub fn open_rw(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let conn = Connection::open(path)?;
    configure_rw(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

/// テスト用のインメモリ DB。
pub fn open_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    configure_rw(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

fn configure_rw(conn: &Connection) -> Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    let fresh: i64 = conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
    if fresh == 0 {
        // テーブル作成前でないと効かない（後から有効にするには VACUUM が必要）。
        conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")?;
    }
    // journal_mode は DB ファイルに永続化される。インメモリでは "memory" が返るが問題ない。
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    conn.execute_batch(
        "PRAGMA synchronous = NORMAL;
         PRAGMA journal_size_limit = 4194304;
         PRAGMA temp_store = MEMORY;",
    )?;
    Ok(())
}

/// 読み取り専用で開く（アプリ・CLI 用）。読み取りトランザクションは短く保つこと
/// （長く開いたままだと WAL のチェックポイントが進まず WAL が肥大する）。
pub fn open_readonly(path: &Path) -> Result<Connection> {
    if !path.exists() {
        return Err(Error::Invalid(format!(
            "データベースがまだありません: {}（デーモンを一度起動してください）",
            path.display()
        )));
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI,
    )?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let v = user_version(&conn)?;
    if v > SCHEMA_VERSION {
        return Err(Error::Invalid(format!(
            "DB のスキーマ (v{v}) がこのバイナリ (v{SCHEMA_VERSION}) より新しいです。Macodo を更新してください"
        )));
    }
    Ok(conn)
}

pub fn migrate(conn: &Connection) -> Result<()> {
    let current = user_version(conn)?;
    if current > SCHEMA_VERSION {
        return Err(Error::Invalid(format!(
            "DB のスキーマ (v{current}) がこのバイナリ (v{SCHEMA_VERSION}) より新しいです"
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        let version = i as i64 + 1;
        conn.execute_batch(&format!("BEGIN IMMEDIATE;\n{sql}\nPRAGMA user_version = {version};\nCOMMIT;"))
            .map_err(|e| {
                let _ = conn.execute_batch("ROLLBACK;");
                Error::Invalid(format!("migration v{version} failed: {e}"))
            })?;
        log::info!("schema migrated to v{version}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_and_are_idempotent() {
        let conn = open_memory().unwrap();
        assert_eq!(user_version(&conn).unwrap(), SCHEMA_VERSION);
        migrate(&conn).unwrap();
        assert_eq!(user_version(&conn).unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn file_db_uses_wal_and_incremental_vacuum() {
        let dir = std::env::temp_dir().join(format!("macodo-db-test-{}", std::process::id()));
        let path = dir.join("t.sqlite3");
        {
            let conn = open_rw(&path).unwrap();
            let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
            assert_eq!(mode, "wal");
            let av: i64 = conn.query_row("PRAGMA auto_vacuum", [], |r| r.get(0)).unwrap();
            assert_eq!(av, 2, "auto_vacuum should be INCREMENTAL");
        }
        let ro = open_readonly(&path).unwrap();
        let n: i64 = ro.query_row("SELECT count(*) FROM metric", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        drop(ro);
        std::fs::remove_dir_all(&dir).ok();
    }
}
