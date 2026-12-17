//! 設定ファイル（`config.json`）。
//!
//! - 書き手はダッシュボードアプリと `macodod config set`。デーモンは読むだけ。
//! - デーモンはサンプリングごとに mtime を見て、変わっていれば読み直す（数秒以内に反映）。
//! - 書き込みは一時ファイル + rename のアトミック置換で行うこと（読みかけを防ぐ）。
//! - 未知のフィールドは保持する（新しいアプリが書いた項目を古いデーモン/CLI が消さない）。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

use crate::registry;

pub const CONFIG_SCHEMA: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub schema: u32,
    /// 瞬間値・状態を読む間隔（秒）。累積カウンタはこれに関係なく 1 分ごとに読む。
    pub sample_interval_secs: u32,
    /// 何分ぶんの 1 分バケットをまとめて DB に書くか。大きいほど SSD 書き込みが減るが、
    /// クラッシュ時に失う範囲が広がる（累積カウンタは次回起動時に回収される）。
    pub flush_every_minutes: u32,
    pub retention: Retention,
    pub collectors: BTreeMap<String, CollectorConfig>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Retention {
    /// `sample_1m` の保持日数。
    pub minute_days: u32,
    /// `sample_1h` / `dim_1h` の保持日数。日次（`*_1d`）は無期限。
    pub hour_days: u32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CollectorConfig {
    pub enabled: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            schema: CONFIG_SCHEMA,
            sample_interval_secs: 5,
            flush_every_minutes: 1,
            retention: Retention::default(),
            collectors: BTreeMap::new(),
            extra: Map::new(),
        }
    }
}

impl Default for Retention {
    fn default() -> Self {
        Retention { minute_days: 30, hour_days: 365, extra: Map::new() }
    }
}

impl Default for CollectorConfig {
    fn default() -> Self {
        CollectorConfig { enabled: true, extra: Map::new() }
    }
}

impl Config {
    /// ファイルが無ければ既定値。壊れていればエラー（呼び出し側は直前の設定を使い続ける）。
    pub fn load(path: &Path) -> crate::Result<Config> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice::<Config>(&bytes)?.sanitized()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_atomic(&self, path: &Path) -> crate::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// 範囲外の値を安全な範囲に丸める。
    pub fn sanitized(mut self) -> Config {
        self.sample_interval_secs = self.sample_interval_secs.clamp(1, 60);
        self.flush_every_minutes = self.flush_every_minutes.clamp(1, 60);
        // 1分データは日次ロールアップの元なので最低 2 日は残す。
        self.retention.minute_days = self.retention.minute_days.clamp(2, 3650);
        self.retention.hour_days = self.retention.hour_days.clamp(7, 36500);
        self
    }

    /// コレクターが有効か。設定に無いものは registry の `default_enabled`（任意の機能だけ既定でオフ）。
    /// オフにできないものは常に有効。
    pub fn is_enabled(&self, collector_id: &str) -> bool {
        let def = registry::collector(collector_id);
        if def.is_some_and(|d| !d.toggleable) {
            return true;
        }
        self.collectors
            .get(collector_id)
            .map(|c| c.enabled)
            .unwrap_or_else(|| def.is_none_or(|d| d.default_enabled))
    }

    pub fn set_enabled(&mut self, collector_id: &str, enabled: bool) {
        self.collectors.entry(collector_id.to_string()).or_default().enabled = enabled;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_empty_object() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(c, Config::default());
        assert!(c.is_enabled("network"));
    }

    #[test]
    fn unknown_fields_survive_roundtrip() {
        let src = r#"{"collectors":{"network":{"enabled":false,"future_opt":3}},"ui":{"theme":"dark"}}"#;
        let c: Config = serde_json::from_str(src).unwrap();
        assert!(!c.is_enabled("network"));
        let out = serde_json::to_value(&c).unwrap();
        assert_eq!(out["ui"]["theme"], "dark");
        assert_eq!(out["collectors"]["network"]["future_opt"], 3);
    }

    #[test]
    fn opt_in_collector_is_off_until_enabled() {
        let mut c = Config::default();
        assert!(!c.is_enabled("wifi"));
        c.set_enabled("wifi", true);
        assert!(c.is_enabled("wifi"));
        // 知らない機能（新しいアプリが書いたもの等）は既定でオン
        assert!(c.is_enabled("future_collector"));
    }

    #[test]
    fn non_toggleable_is_always_enabled() {
        let mut c = Config::default();
        c.set_enabled("daemon", false);
        assert!(c.is_enabled("daemon"));
    }

    #[test]
    fn sanitize_clamps() {
        let c = Config {
            sample_interval_secs: 0,
            retention: Retention { minute_days: 0, ..Retention::default() },
            ..Config::default()
        }
        .sanitized();
        assert_eq!(c.sample_interval_secs, 1);
        assert_eq!(c.retention.minute_days, 2);
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("macodo-cfg-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let mut c = Config::default();
        c.set_enabled("disk", false);
        c.save_atomic(&path).unwrap();
        let back = Config::load(&path).unwrap();
        assert!(!back.is_enabled("disk"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
