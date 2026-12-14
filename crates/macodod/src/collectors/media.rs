//! オーディオ出力・マイク・カメラの稼働時間。音声・映像には一切触れない。
//!
//! 「IsRunningSomewhere」は、無音のままデバイスを開いているアプリ（会議アプリ等）でも true になるので、
//! 再生時間は多めに出る。

use std::collections::HashMap;

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, StateTimer, TickCtx};
use crate::sys::{cmio, coreaudio};

/// (uid, name) をデバイス ID ごとに覚えておく（毎回問い合わせない）。
#[derive(Default)]
struct DeviceNames(HashMap<u32, (String, String)>);

impl DeviceNames {
    fn get(&mut self, dev: u32) -> (String, String) {
        self.0
            .entry(dev)
            .or_insert_with(|| {
                let uid = coreaudio::uid(dev).unwrap_or_else(|| format!("dev{dev}"));
                let name = coreaudio::name(dev).unwrap_or_default();
                (uid, name)
            })
            .clone()
    }
}

// ---------------------------------------------------------------- audio（出力）

#[derive(Default)]
pub struct Audio {
    names: DeviceNames,
    playing: StateTimer<bool>,
}

fn volume_bucket(dev: u32) -> String {
    if coreaudio::muted(dev) == Some(true) {
        return "muted".into();
    }
    match coreaudio::volume(dev) {
        Some(v) => format!("{:03}", ((v * 10.0).floor().min(9.0) as u32) * 10),
        None => "fixed".into(),
    }
}

impl Collector for Audio {
    fn id(&self) -> &'static str {
        "audio"
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let Some(dev) = coreaudio::default_device(true) else {
            self.playing.reset();
            return Ok(()); // 出力デバイスが無い（ヘッドレス等）
        };
        let running = coreaudio::running_somewhere(dev)
            .ok_or_else(|| CollectError::Failed("出力デバイスの状態を読めません".into()))?;
        let (prev, _) = self.playing.observe(running);
        if prev == Some(true) && running {
            let (uid, name) = self.names.get(dev);
            rec.add("audio.playing_s", ctx.dt_awake);
            rec.dim("audio.dev.playing_s", &uid, ctx.dt_awake);
            rec.dim_label("audio_out", &uid, &name);
            rec.dim("audio.volume_s", &volume_bucket(dev), ctx.dt_awake);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.playing.reset();
    }
}

// ---------------------------------------------------------------- mic（入力）

#[derive(Default)]
pub struct Mic {
    names: DeviceNames,
    active: StateTimer<bool>,
}

impl Collector for Mic {
    fn id(&self) -> &'static str {
        "mic"
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let Some(dev) = coreaudio::default_device(false) else {
            self.active.reset();
            return Ok(());
        };
        let running = coreaudio::running_somewhere(dev)
            .ok_or_else(|| CollectError::Failed("入力デバイスの状態を読めません".into()))?;
        let (prev, changed) = self.active.observe(running);
        let (uid, name) = self.names.get(dev);
        if changed {
            rec.event(ctx.now, if running { "mic_on" } else { "mic_off" }, Some(name.clone()));
        }
        if prev == Some(true) {
            rec.add("mic.active_s", ctx.dt_awake);
            rec.dim("mic.dev.active_s", &uid, ctx.dt_awake);
            rec.dim_label("audio_in", &uid, &name);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.active.reset();
    }
}

// ---------------------------------------------------------------- camera

#[derive(Default)]
pub struct Camera {
    active: StateTimer<bool>,
    running_names: Vec<String>,
}

impl Collector for Camera {
    fn id(&self) -> &'static str {
        "camera"
    }

    fn tick(&mut self, ctx: &TickCtx, rec: &mut Recorder) -> CResult {
        let names: Vec<String> = cmio::devices()
            .into_iter()
            .filter(|&d| cmio::running_somewhere(d) == Some(true))
            .map(|d| cmio::name(d).unwrap_or_else(|| format!("camera{d}")))
            .collect();
        let running = !names.is_empty();
        let (prev, changed) = self.active.observe(running);
        if changed {
            let detail = if running { names.join(", ") } else { self.running_names.join(", ") };
            rec.event(ctx.now, if running { "camera_on" } else { "camera_off" }, Some(detail));
        }
        if prev == Some(true) {
            rec.add("camera.active_s", ctx.dt_awake);
            for n in &self.running_names {
                rec.dim("camera.dev.active_s", n, ctx.dt_awake);
            }
        }
        self.running_names = names;
        Ok(())
    }

    fn stop(&mut self) {
        *self = Camera::default();
    }
}
