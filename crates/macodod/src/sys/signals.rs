//! シグナル（SIGTERM/SIGINT = 終了、SIGHUP = 設定の再読み込み）をチャネルで受ける。
//!
//! **他のスレッドを作る前に** `install` を呼ぶこと（シグナルマスクは子スレッドに継承されるため）。

use std::sync::mpsc::{Receiver, channel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Terminate,
    Reload,
}

pub fn install() -> Receiver<Signal> {
    let mut set: libc::sigset_t = 0;
    unsafe {
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::sigaddset(&mut set, libc::SIGHUP);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            loop {
                let mut sig: libc::c_int = 0;
                if unsafe { libc::sigwait(&set, &mut sig) } != 0 {
                    continue;
                }
                let s = if sig == libc::SIGHUP { Signal::Reload } else { Signal::Terminate };
                if tx.send(s).is_err() || s == Signal::Terminate {
                    break;
                }
            }
        })
        .expect("spawn signal thread");
    rx
}
