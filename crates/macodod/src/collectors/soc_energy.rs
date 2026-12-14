//! SoC 部品別の電力量（IOReport "Energy Model"、**非公開 API**）。
//!
//! macOS 27.2 では、権限の無いプロセスから読むと CPU / DRAM / ANE などの mJ 系チャネルは
//! 値が止まったままで、更新されるのは "GPU Energy"（nJ）だけだった（docs/PLATFORM-NOTES.md）。
//! 止まった値を記録すると「0 J」と誤解されるので、確かめられた GPU だけを記録する。
//! 累積値なので 1 分に 1 回読めば正確。

use macodo_core::record::Recorder;

use super::{CResult, CollectError, Collector, MinuteCtx};
use crate::sys::ioreport::Subscription;

/// (IOReport のチャネル名, メトリクス)
const CHANNELS: &[(&str, &str)] = &[("GPU Energy", "energy.gpu_j")];

#[derive(Default)]
pub struct SocEnergy {
    sub: Option<Subscription>,
}

impl Collector for SocEnergy {
    fn id(&self) -> &'static str {
        "soc_energy"
    }

    fn start(&mut self) -> CResult {
        self.sub = Some(
            Subscription::new("Energy Model")
                .ok_or_else(|| CollectError::Unavailable("IOReport の Energy Model を購読できません".into()))?,
        );
        Ok(())
    }

    fn minute(&mut self, ctx: &mut MinuteCtx, rec: &mut Recorder) -> CResult {
        let sub = self.sub.as_ref().ok_or_else(|| CollectError::Failed("not started".into()))?;
        let channels = sub.sample().ok_or_else(|| CollectError::Failed("IOReport のサンプルを取れません".into()))?;
        let now = ctx.now_i64();
        let mut found = 0;
        for (name, metric) in CHANNELS {
            let Some(ch) = channels.iter().find(|c| c.name == *name) else { continue };
            found += 1;
            let Some(scale) = ch.unit_scale() else { continue };
            if let Some(d) = ctx.counters.delta(&format!("soc_energy:{name}"), ch.value.max(0) as u64, now) {
                rec.add(metric, d as f64 * scale);
            }
        }
        if found == 0 {
            return Err(CollectError::Unavailable("IOReport に GPU Energy チャネルがありません".into()));
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.sub = None;
    }
}
