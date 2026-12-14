//! AppleSMC（**非公開 API**）の読み取り。書き込みはしない（root も不要）。
//!
//! - Apple Silicon では `AppleSMC` に一致するサービスのうち `AppleSMCKeysEndpoint` を開く。
//! - 値の型はキーごとに照会する（`flt `=f32 リトルエンディアン、`fpe2`=u16 ビッグエンディアン固定小数、`ui8 ` 等）。
//!
//! 構造体のレイアウトは smcFanControl / macmon と同じ（C の sizeof = 80）。

use super::iokit::IoObject;

type KernReturn = i32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyDataVer {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PLimitData {
    version: u16,
    length: u16,
    cpu_p_limit: u32,
    gpu_p_limit: u32,
    mem_p_limit: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyInfo {
    data_size: u32,
    data_type: u32,
    data_attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyData {
    key: u32,
    vers: KeyDataVer,
    p_limit_data: PLimitData,
    key_info: KeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

const _: () = assert!(std::mem::size_of::<KeyData>() == 80);

const KERNEL_INDEX_SMC: u32 = 2;
const CMD_READ_BYTES: u8 = 5;
const CMD_READ_INDEX: u8 = 8;
const CMD_READ_KEYINFO: u8 = 9;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    static mach_task_self_: u32;
    fn IOServiceOpen(service: u32, owning_task: u32, conn_type: u32, connect: *mut u32) -> KernReturn;
    fn IOServiceClose(connect: u32) -> KernReturn;
    fn IOConnectCallStructMethod(
        connection: u32,
        selector: u32,
        input: *const KeyData,
        input_size: usize,
        output: *mut KeyData,
        output_size: *mut usize,
    ) -> KernReturn;
}

pub fn fourcc(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut v = 0u32;
    for i in 0..4 {
        v = (v << 8) | *b.get(i).unwrap_or(&b' ') as u32;
    }
    v
}

pub fn fourcc_str(v: u32) -> String {
    v.to_be_bytes().iter().map(|&c| c as char).collect()
}

/// 型と生バイト列から数値に直す。
pub fn decode(data_type: &str, bytes: &[u8]) -> Option<f64> {
    let be16 = || Some(u16::from_be_bytes([*bytes.first()?, *bytes.get(1)?]));
    match data_type {
        "flt " => Some(f32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as f64),
        "fpe2" => be16().map(|v| v as f64 / 4.0),
        "fp88" => be16().map(|v| v as f64 / 256.0),
        "sp78" => be16().map(|v| v as i16 as f64 / 256.0),
        "ui8 " | "si8 " | "flag" => bytes.first().map(|&v| v as f64),
        "ui16" => be16().map(|v| v as f64),
        "ui32" => Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?) as f64),
        // Apple Silicon の 64bit 固定小数（下位 16bit が小数部、リトルエンディアン）
        "ioft" => Some(u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?) as f64 / 65536.0),
        _ => None,
    }
}

pub struct Smc {
    conn: u32,
}

impl Smc {
    pub fn open() -> Option<Smc> {
        for svc in IoObject::all_matching("AppleSMC") {
            let name = svc.name().unwrap_or_default();
            // Intel Mac は "AppleSMC" そのもの、Apple Silicon は "AppleSMCKeysEndpoint"
            if name != "AppleSMCKeysEndpoint" && name != "AppleSMC" {
                continue;
            }
            let mut conn = 0u32;
            let kr = unsafe { IOServiceOpen(svc.raw(), mach_task_self_, 0, &mut conn) };
            if kr == 0 && conn != 0 {
                return Some(Smc { conn });
            }
        }
        None
    }

    fn call(&self, input: &KeyData) -> Option<KeyData> {
        let mut out = KeyData::default();
        let mut size = std::mem::size_of::<KeyData>();
        let kr = unsafe {
            IOConnectCallStructMethod(
                self.conn,
                KERNEL_INDEX_SMC,
                input,
                std::mem::size_of::<KeyData>(),
                &mut out,
                &mut size,
            )
        };
        if kr != 0 || out.result != 0 { None } else { Some(out) }
    }

    /// (データ型, サイズ)
    pub fn key_type(&self, key: &str) -> Option<(String, u32)> {
        let input = KeyData { key: fourcc(key), data8: CMD_READ_KEYINFO, ..Default::default() };
        let info = self.call(&input)?.key_info;
        Some((fourcc_str(info.data_type), info.data_size))
    }

    /// (データ型, 生バイト列)
    pub fn read_raw(&self, key: &str) -> Option<(String, Vec<u8>)> {
        let mut input = KeyData { key: fourcc(key), data8: CMD_READ_KEYINFO, ..Default::default() };
        let info = self.call(&input)?.key_info;
        let size = (info.data_size as usize).min(32);
        input.key_info.data_size = info.data_size;
        input.data8 = CMD_READ_BYTES;
        let out = self.call(&input)?;
        Some((fourcc_str(info.data_type), out.bytes[..size].to_vec()))
    }

    /// 全キー数（`#KEY`）。
    pub fn key_count(&self) -> Option<u32> {
        let (_, b) = self.read_raw("#KEY")?;
        Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?))
    }

    /// i 番目のキー名（調査用）。
    pub fn key_at(&self, i: u32) -> Option<String> {
        let input = KeyData { data8: CMD_READ_INDEX, data32: i, ..Default::default() };
        Some(fourcc_str(self.call(&input)?.key))
    }

    /// 型とサイズがわかっているキーを 1 回の呼び出しで読む（温度センサーをまとめて読むとき用）。
    pub fn read_known(&self, key: u32, data_type: &str, size: u32) -> Option<f64> {
        let mut input = KeyData { key, data8: CMD_READ_BYTES, ..Default::default() };
        input.key_info.data_size = size;
        let out = self.call(&input)?;
        decode(data_type, &out.bytes[..(size as usize).min(32)]).filter(|v| v.is_finite())
    }

    pub fn read_f64(&self, key: &str) -> Option<f64> {
        let (t, b) = self.read_raw(key)?;
        decode(&t, &b).filter(|v| v.is_finite())
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        unsafe {
            IOServiceClose(self.conn);
        }
    }
}

/// デバッグ表示用: 生バイト列を 16 進に。
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourcc_roundtrip() {
        assert_eq!(fourcc_str(fourcc("F0Ac")), "F0Ac");
        assert_eq!(fourcc_str(fourcc("ui8")), "ui8 ");
    }

    #[test]
    fn decode_types() {
        assert_eq!(decode("flt ", &1234.5f32.to_le_bytes()), Some(1234.5));
        assert_eq!(decode("fpe2", &[0x1f, 0x40]), Some(2000.0)); // 0x1f40 = 8000 / 4
        assert_eq!(decode("ui8 ", &[2]), Some(2.0));
        assert_eq!(decode("sp78", &[0x28, 0x80]), Some(40.5));
        assert_eq!(decode("ioft", &[0, 0, 0x1d, 0, 0, 0, 0, 0]), Some(29.0));
        assert_eq!(decode("????", &[0]), None);
    }
}
