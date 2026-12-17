//! Wi-Fi ネットワーク（SSID）別の通信量と接続時間。任意の機能（既定でオフ）。
//!
//! - SSID を読むには位置情報サービスの許可が要る（`sys::wifi`）。つながっているのに読めなければ Permission。
//! - Wi-Fi インターフェースの累積カウンタ（network と同じ NET_RT_IFLIST2）を 1 分ごとに読み、
//!   そのときつながっていた SSID に割り振る。分の途中で接続先が変わったときは、configd の通知で気づいた
//!   時点の生カウンタを控えておき、そこで区切る（切り替わった時刻が分からないぶんは、前の接続先に入れる）。
//! - 接続先を読む（CoreWLAN に問い合わせる）のは、通知が来たときと 1 分ごとだけ。tick では notify の共有メモリを見るだけ。
//! - 内訳は SSID 別のディメンション（1 時間単位）だけ。SSID は「いつどこにいたか」の手がかりになる。

use macodo_core::record::Recorder;

use super::network::read_interfaces;
use super::{CResult, CollectError, Collector, MinuteCtx, TickCtx};
use crate::sys::notify::{self, NotifyToken};
use crate::sys::wifi::{self, Link};

const PERMISSION: &str = "Wi‑Fi につながっていますが、ネットワーク名（SSID）を読めません。\
システム設定 > プライバシーとセキュリティ > 位置情報サービス で「Macodo」をオンにしてください";

/// 接続先が変わった時点の生カウンタと、それより前の接続先。
#[derive(Debug, Clone, PartialEq)]
struct Mark {
    rx: u64,
    tx: u64,
    /// None = 未接続、または記録を始める前（割り振らない）
    before: Option<String>,
}

#[derive(Default)]
pub struct Wifi {
    token: Option<NotifyToken>,
    interface: String,
    cur: Option<String>,
    marks: Vec<Mark>,
}

fn raw(interface: &str) -> Option<(u64, u64)> {
    read_interfaces().ok()?.into_iter().find(|i| i.name == interface).map(|i| (i.rx_bytes, i.tx_bytes))
}

/// (インターフェース名, 接続中の SSID)
fn read_link() -> Result<(String, Option<String>), CollectError> {
    let st = wifi::current().ok_or_else(|| CollectError::Unavailable("Wi‑Fi インターフェースがありません".into()))?;
    match st.link {
        Link::Connected(s) => Ok((st.interface, Some(s))),
        Link::Disconnected => Ok((st.interface, None)),
        Link::Hidden => Err(CollectError::Permission(PERMISSION.into())),
    }
}

/// 1 分ぶんの増分 `total` を、切り替えた時点の生カウンタ（`marks`、古い順）で区切って接続先に割り振る。
/// 新しい区間から順に、生カウンタの差のぶんだけ取り、残りは最初の切り替えより前の接続先に入れる。
fn split<'a>(total: u64, raw_now: u64, marks: &[(u64, Option<&'a str>)], cur: Option<&'a str>) -> Vec<(Option<&'a str>, u64)> {
    let mut out = Vec::with_capacity(marks.len() + 1);
    let mut remaining = total;
    let mut upper = raw_now;
    let mut owner = cur;
    for &(at, before) in marks.iter().rev() {
        let seg = upper.saturating_sub(at).min(remaining);
        out.push((owner, seg));
        remaining -= seg;
        upper = at;
        owner = before;
    }
    out.push((owner, remaining));
    out
}

impl Wifi {
    /// 記録を始める（または interface が変わった）時点で区切る。それより前のぶんは割り振らない。
    fn reset_at_now(&mut self, interface: String, ssid: Option<String>) -> CResult {
        let (rx, tx) = raw(&interface)
            .ok_or_else(|| CollectError::Failed(format!("{interface} の通信量を読めません")))?;
        self.interface = interface;
        self.marks = vec![Mark { rx, tx, before: None }];
        self.cur = ssid;
        Ok(())
    }

    /// 接続先を読み直す。変わっていたら、その時点の生カウンタで区切る。
    fn refresh(&mut self) -> CResult {
        let (interface, ssid) = read_link()?;
        if interface != self.interface {
            return self.reset_at_now(interface, ssid);
        }
        if ssid != self.cur {
            if let Some((rx, tx)) = raw(&self.interface) {
                self.marks.push(Mark { rx, tx, before: self.cur.take() });
            }
            self.cur = ssid;
        }
        Ok(())
    }
}

impl Collector for Wifi {
    fn id(&self) -> &'static str {
        "wifi"
    }

    fn start(&mut self) -> CResult {
        let (interface, ssid) = read_link()?;
        self.token = NotifyToken::register(notify::NETWORK_CHANGE);
        if let Some(t) = &self.token {
            t.check(); // 初回は必ず true なので読み捨てる
        }
        self.reset_at_now(interface, ssid)
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        // 前回の tick からの区間は、前回読んだ接続先のもの
        if let Some(s) = &self.cur {
            rec.dim("wifi.ssid.connected_s", s, ctx.dt_awake);
        }
        if self.token.as_ref().is_some_and(|t| t.check()) {
            self.refresh()?;
        }
        Ok(())
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        // 通知を取りこぼしても、1 分ごとに接続先を確かめる
        self.refresh()?;
        let (rx, tx) = raw(&self.interface)
            .ok_or_else(|| CollectError::Failed(format!("{} の通信量を読めません", self.interface)))?;
        let now = ctx.now_i64();
        let drx = ctx.counters.delta(&format!("wifi:{}:rxb", self.interface), rx, now);
        let dtx = ctx.counters.delta(&format!("wifi:{}:txb", self.interface), tx, now);
        let marks = std::mem::take(&mut self.marks);
        let cur = self.cur.as_deref();
        for (key, delta, now_raw, pick) in [
            ("wifi.ssid.rx_bytes", drx, rx, (|m: &Mark| m.rx) as fn(&Mark) -> u64),
            ("wifi.ssid.tx_bytes", dtx, tx, |m: &Mark| m.tx),
        ] {
            let Some(total) = delta else { continue };
            let ms: Vec<(u64, Option<&str>)> = marks.iter().map(|m| (pick(m), m.before.as_deref())).collect();
            for (ssid, v) in split(total, now_raw, &ms, cur) {
                if let Some(s) = ssid {
                    rec.dim(key, s, v as f64);
                }
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.token = None;
        self.interface.clear();
        self.cur = None;
        self.marks.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_without_switch_goes_to_current() {
        assert_eq!(split(500, 10_500, &[], Some("home")), vec![(Some("home"), 500)]);
    }

    #[test]
    fn split_at_switch() {
        // 1,000 から 1,300 までは cafe、1,300 から 1,500 までは home
        let marks = [(1_300, Some("cafe"))];
        assert_eq!(split(500, 1_500, &marks, Some("home")), vec![(Some("home"), 200), (Some("cafe"), 300)]);
    }

    #[test]
    fn split_drops_before_start() {
        // 記録開始（1,200）より前の 200 は誰にも割り振らない
        let marks = [(1_200, None), (1_400, Some("a"))];
        assert_eq!(split(500, 1_500, &marks, Some("b")), vec![(Some("b"), 100), (Some("a"), 200), (None, 200)]);
    }

    #[test]
    fn split_never_exceeds_total() {
        // 生カウンタの差が増分より大きい（途中のリセットなど）ときも、合計は増分を超えない
        let marks = [(100, Some("a"))];
        let out = split(50, 1_000, &marks, Some("b"));
        assert_eq!(out, vec![(Some("b"), 50), (Some("a"), 0)]);
        assert_eq!(out.iter().map(|x| x.1).sum::<u64>(), 50);
    }

    #[test]
    fn split_disconnected_is_dropped() {
        // 途中で切れた: 切れたあとの区間（owner = None）は割り振らない
        let marks = [(1_300, Some("home"))];
        assert_eq!(split(400, 1_400, &marks, None), vec![(None, 100), (Some("home"), 300)]);
    }
}
