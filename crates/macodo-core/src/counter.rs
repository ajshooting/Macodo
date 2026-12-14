//! OS の累積カウンタ（起動以降の合計値）から区間の差分を作る。
//!
//! 再起動の判定はカウンタの減少ではなく **起動セッション ID**（`kern.bootsessionuuid`）で行う。
//! 「減ったら再起動」という判定だと、再起動後に前回値を超えるまで動いてからデーモンが
//! 起動した場合に誤った差分を足してしまうため。
//!
//! 前回の生値（ベースライン）は DB の `counter_state` 表に、その分の差分と**同じトランザクション**で
//! 書く。こうすると、クラッシュしても「書いた差分」と「ベースライン」が必ず揃う
//! （書いていない差分は、次回起動時の最初の読み取りでまとめて回収される）。
//!
//! キーは `"{collector_id}:{...}"` の形にすること（コレクターをオフにしたとき前方一致で消すため）。

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Baseline {
    pub boot: String,
    pub raw: u64,
    pub ts: i64,
}

#[derive(Debug)]
pub struct CounterTracker {
    boot: String,
    map: HashMap<String, Baseline>,
    dirty: HashSet<String>,
    removed: HashSet<String>,
}

impl CounterTracker {
    pub fn new(boot: impl Into<String>) -> Self {
        CounterTracker {
            boot: boot.into(),
            map: HashMap::new(),
            dirty: HashSet::new(),
            removed: HashSet::new(),
        }
    }

    pub fn boot(&self) -> &str {
        &self.boot
    }

    /// DB から読み込んだベースラインを入れる（dirty にはしない）。
    pub fn load(&mut self, entries: impl IntoIterator<Item = (String, Baseline)>) {
        for (k, b) in entries {
            self.map.insert(k, b);
        }
    }

    /// 生値 `raw` を観測し、前回からの増分を返す。
    ///
    /// - ベースラインが無い（初観測・コレクター再有効化直後）: None（基準にするだけ）
    /// - 前回と起動セッションが違う: `raw`（起動以降の全量）
    /// - 同じ起動で増えた: `raw - prev`
    /// - 同じ起動で減った（インターフェース再作成など、起動中のリセット）: `raw`
    pub fn delta(&mut self, key: &str, raw: u64, now: i64) -> Option<u64> {
        let result = match self.map.get(key) {
            None => None,
            Some(prev) if prev.boot != self.boot => Some(raw),
            Some(prev) if raw == prev.raw => return Some(0), // 変化なし: DB を書き直さない
            Some(prev) if raw > prev.raw => Some(raw - prev.raw),
            Some(_) => Some(raw),
        };
        self.map.insert(key.to_string(), Baseline { boot: self.boot.clone(), raw, ts: now });
        self.dirty.insert(key.to_string());
        self.removed.remove(key);
        result
    }

    /// コレクターをオフにしたときに呼ぶ。オフの間の増分を、再びオンにした瞬間に足さないため。
    pub fn forget_prefix(&mut self, prefix: &str) {
        let keys: Vec<String> = self.map.keys().filter(|k| k.starts_with(prefix)).cloned().collect();
        for k in keys {
            self.map.remove(&k);
            self.dirty.remove(&k);
            self.removed.insert(k);
        }
    }

    /// 現在の起動セッション以外のベースラインを捨てる。
    /// 新しい起動で最初の 1 周の読み取りが終わったあとに呼ぶ（消えたインターフェース等の掃除）。
    pub fn prune_other_boots(&mut self) {
        let keys: Vec<String> = self
            .map
            .iter()
            .filter(|(_, b)| b.boot != self.boot)
            .map(|(k, _)| k.clone())
            .collect();
        for k in keys {
            self.map.remove(&k);
            self.dirty.remove(&k);
            self.removed.insert(k);
        }
    }

    /// DB に書くべき変更（upsert, delete）。書き込み成功後に `commit` を呼ぶこと。
    pub fn pending(&self) -> (Vec<(String, Baseline)>, Vec<String>) {
        let ups = self
            .dirty
            .iter()
            .filter_map(|k| self.map.get(k).map(|b| (k.clone(), b.clone())))
            .collect();
        let dels = self.removed.iter().cloned().collect();
        (ups, dels)
    }

    pub fn commit(&mut self) {
        self.dirty.clear();
        self.removed.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(boot: &str, raw: u64) -> Baseline {
        Baseline { boot: boot.into(), raw, ts: 0 }
    }

    #[test]
    fn first_observation_is_baseline_only() {
        let mut t = CounterTracker::new("A");
        assert_eq!(t.delta("net:en0:rx", 1000, 0), None);
        assert_eq!(t.delta("net:en0:rx", 1500, 60), Some(500));
    }

    #[test]
    fn reboot_counts_everything_since_boot_even_if_larger_than_prev() {
        // 旧ロジック（current < prev なら再起動）では検出できないケース
        let mut t = CounterTracker::new("B");
        t.load([("net:en0:rx".to_string(), b("A", 1_000))]);
        assert_eq!(t.delta("net:en0:rx", 5_000, 0), Some(5_000));
    }

    #[test]
    fn unchanged_value_is_not_rewritten() {
        let mut t = CounterTracker::new("A");
        t.delta("disk:disk0:wb", 10, 0);
        t.commit();
        assert_eq!(t.delta("disk:disk0:wb", 10, 60), Some(0));
        assert!(t.pending().0.is_empty());
    }

    #[test]
    fn reset_within_same_boot() {
        let mut t = CounterTracker::new("A");
        t.load([("net:en5:rx".to_string(), b("A", 9_000))]);
        assert_eq!(t.delta("net:en5:rx", 100, 0), Some(100));
    }

    #[test]
    fn restart_within_same_boot_recovers_gap() {
        let mut t = CounterTracker::new("A");
        t.load([("disk:disk0:wb".to_string(), b("A", 1_000))]);
        assert_eq!(t.delta("disk:disk0:wb", 4_000, 0), Some(3_000));
    }

    #[test]
    fn forget_prefix_rebaselines() {
        let mut t = CounterTracker::new("A");
        t.delta("network:en0:rx", 10, 0);
        t.delta("disk:disk0:rb", 10, 0);
        t.commit();
        t.forget_prefix("network:");
        let (ups, dels) = t.pending();
        assert!(ups.is_empty());
        assert_eq!(dels, vec!["network:en0:rx".to_string()]);
        assert_eq!(t.delta("network:en0:rx", 999, 0), None);
        assert_eq!(t.delta("disk:disk0:rb", 15, 0), Some(5));
    }

    #[test]
    fn prune_other_boots() {
        let mut t = CounterTracker::new("B");
        t.load([("network:en9:rx".to_string(), b("A", 5)), ("network:en0:rx".to_string(), b("A", 5))]);
        t.delta("network:en0:rx", 50, 0);
        t.prune_other_boots();
        let (_, dels) = t.pending();
        assert_eq!(dels, vec!["network:en9:rx".to_string()]);
    }
}
