//! sysctl の読み取り。

use std::ffi::{CString, c_int, c_void};
use std::io;

/// 名前で生バイト列を読む。
pub fn raw_by_name(name: &str) -> io::Result<Vec<u8>> {
    let cname = CString::new(name).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut len: libc::size_t = 0;
    let r = unsafe { libc::sysctlbyname(cname.as_ptr(), std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0u8; len];
    let r = unsafe {
        libc::sysctlbyname(cname.as_ptr(), buf.as_mut_ptr() as *mut c_void, &mut len, std::ptr::null_mut(), 0)
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(len);
    Ok(buf)
}

/// MIB で生バイト列を読む（NET_RT_IFLIST2 など）。サイズが途中で増えたら数回やり直す。
pub fn raw_by_mib(mib: &mut [c_int]) -> io::Result<Vec<u8>> {
    for _ in 0..4 {
        let mut len: libc::size_t = 0;
        let r = unsafe {
            libc::sysctl(mib.as_mut_ptr(), mib.len() as u32, std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0)
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
        len += len / 8 + 512; // 増えた分の余裕
        let mut buf = vec![0u8; len];
        let r = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                mib.len() as u32,
                buf.as_mut_ptr() as *mut c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if r == 0 {
            buf.truncate(len);
            return Ok(buf);
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::ENOMEM) {
            return Err(err);
        }
    }
    Err(io::Error::from_raw_os_error(libc::ENOMEM))
}

/// 固定長の構造体として読む（サイズが合わなければ None）。
pub fn read<T: Copy>(name: &str) -> Option<T> {
    let buf = raw_by_name(name).ok()?;
    if buf.len() != std::mem::size_of::<T>() {
        return None;
    }
    Some(unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const T) })
}

pub fn string(name: &str) -> Option<String> {
    let buf = raw_by_name(name).ok()?;
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[..end]).into_owned())
}

/// `struct timeval` を UNIX 秒（小数）で読む（kern.boottime / kern.sleeptime / kern.waketime）。
pub fn timeval(name: &str) -> Option<f64> {
    let tv: libc::timeval = read(name)?;
    if tv.tv_sec <= 0 {
        return None;
    }
    Some(tv.tv_sec as f64 + tv.tv_usec as f64 / 1e6)
}
