//! 二重起動の防止（データフォルダの `macodod.lock` に flock）。
//!
//! 2 つのデーモンが同時に動くと同じ量を二重に数えてしまう。手で起動したものと launchd が
//! 起動したものが重なったときなどに備え、後から来たほうはロックが空くまで待ってから引き継ぐ。
//! ロックはプロセスが終わると OS が自動で外す（異常終了でも残らない）。

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::Path;

pub struct InstanceLock {
    _file: File,
}

pub enum TryLock {
    Acquired(InstanceLock),
    Busy(File),
}

pub fn try_lock(path: &Path) -> std::io::Result<TryLock> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)?;
    retry(file)
}

/// 前回 Busy だったファイルでもう一度試す。
pub fn retry(file: File) -> std::io::Result<TryLock> {
    let r = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if r == 0 {
        return Ok(TryLock::Acquired(InstanceLock { _file: file }));
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EWOULDBLOCK) { Ok(TryLock::Busy(file)) } else { Err(err) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_is_busy_until_first_drops() {
        let dir = std::env::temp_dir().join(format!("macodo-lock-test-{}", std::process::id()));
        let path = dir.join("macodod.lock");
        let first = match try_lock(&path).unwrap() {
            TryLock::Acquired(l) => l,
            TryLock::Busy(_) => panic!("first should acquire"),
        };
        let busy = match try_lock(&path).unwrap() {
            TryLock::Busy(f) => f,
            TryLock::Acquired(_) => panic!("second should be busy"),
        };
        drop(first);
        assert!(matches!(retry(busy).unwrap(), TryLock::Acquired(_)));
        std::fs::remove_dir_all(&dir).ok();
    }
}
