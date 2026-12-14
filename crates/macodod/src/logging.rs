//! ログ出力。端末から起動したときは stderr、launchd から起動したときは syslog(3)。
//! macOS の syslog は統合ログ（unified logging）に入るので、ログファイルもローテーションも不要。
//!
//! 見方: `/usr/bin/log show --last 1h --predicate 'process == "macodod"'`
//! （シェルによっては `log` が別のコマンドに隠れているのでフルパスで呼ぶ）

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::ffi::CString;
use std::sync::OnceLock;

use macodo_core::timeutil::{format_local, now_f64};

struct Logger {
    to_stderr: bool,
    level: LevelFilter,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

impl Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= self.level
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let msg = record.args().to_string();
        if self.to_stderr {
            eprintln!("{} {:<5} {}", format_local(now_f64() as i64), record.level(), msg);
        } else {
            let prio = match record.level() {
                Level::Error => libc::LOG_ERR,
                Level::Warn => libc::LOG_WARNING,
                Level::Info => libc::LOG_NOTICE,
                Level::Debug | Level::Trace => libc::LOG_DEBUG,
            };
            if let Ok(c) = CString::new(msg.replace('\0', "")) {
                unsafe { libc::syslog(prio, c"%s".as_ptr(), c.as_ptr()) };
            }
        }
    }

    fn flush(&self) {}
}

pub fn init(verbose: bool) {
    let to_stderr = unsafe { libc::isatty(2) } == 1 || std::env::var_os("MACODO_LOG_STDERR").is_some();
    if !to_stderr {
        unsafe { libc::openlog(c"macodod".as_ptr(), libc::LOG_PID, libc::LOG_USER) };
    }
    let level = if verbose { LevelFilter::Debug } else { LevelFilter::Info };
    let logger = LOGGER.get_or_init(|| Logger { to_stderr, level });
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}
