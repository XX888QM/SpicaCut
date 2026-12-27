
use serde::Serialize;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Levels {
    pub peak: [f32; 2],
    pub rms: [f32; 2],
}

#[derive(Default)]
pub struct Meter {
    peak: [f32; 2],
    sum: [f64; 2],
    n: usize,
}

impl Meter {
    pub fn feed(&mut self, out: &[f32]) {
        for f in out.chunks_exact(2) {
            for (ch, &v) in f.iter().enumerate() {
                self.peak[ch] = self.peak[ch].max(v.abs());
                self.sum[ch] += (v as f64) * (v as f64);
            }
        }
        self.n += out.len() / 2;
    }

    pub fn take(&mut self) -> Option<Levels> {
        if self.n == 0 {
            return None;
        }
        let rms = |s: f64| (s / self.n as f64).sqrt() as f32;
        let l = Levels { peak: self.peak, rms: [rms(self.sum[0]), rms(self.sum[1])] };
        *self = Meter::default();
        Some(l)
    }
}

pub fn metered(mut render: impl FnMut(i64, &mut [f32]) + Send, meter: Arc<Mutex<Meter>>) -> impl FnMut(i64, &mut [f32]) + Send {
    move |start: i64, out: &mut [f32]| {
        render(start, out);
        meter.lock().unwrap_or_else(|e| e.into_inner()).feed(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_loud_and_clipping_clips() {
        let Ok(tools) = yunxin_media::Tools::locate(None) else { return };
        let t = tempfile::tempdir().unwrap();
        let make = |name: &str, src: &str| {
            assert!(std::process::Command::new(&tools.ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", src, "-t", "1", "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"])
                .arg(t.path().join(name))
                .status()
                .unwrap()
                .success());
        };
        make("静音.wav", "anullsrc=r=48000:cl=stereo");
        make("正弦.wav", "aevalsrc=0.5*sin(2*PI*1000*t)|0.5*sin(2*PI*1000*t):s=48000");
        let level = |file: &str, volume: f64| -> Levels {
            let p = yunxin_core::Project::from_json(&format!(
                r#"{{"version":1,"stage":{{"width":64,"height":64,"fps":{{"num":30,"den":1}}}},"tracks":[{{"id":"a1","kind":"audio","clips":[
                {{"id":"c1","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"audio","path":"{file}","duration":1000000}},"audio":{{"volume":{volume}}}}}]}}]}}"#
            ))
            .unwrap();
            let mut mixer = yunxin_export::build_mixer(&tools, &p, t.path()).unwrap();
            let meter = Arc::new(Mutex::new(Meter::default()));
            let mut src = metered(move |s, o: &mut [f32]| mixer.render(s, o), meter.clone());
            let mut buf = vec![0f32; 2 * 4800];
            src(24_000, &mut buf);
            let got = meter.lock().unwrap().take().unwrap();
            assert!(meter.lock().unwrap().take().is_none(), "报过就清零");
            got
        };
        let quiet = level("静音.wav", 1.0);
        assert!(quiet.peak.iter().all(|&p| p < 1e-4), "静音量出来不是 0：{quiet:?}");
        let loud = level("正弦.wav", 1.0);
        for ch in 0..2 {
            assert!((loud.peak[ch] - 0.5).abs() < 0.01, "峰值不对：{loud:?}");
            assert!((loud.rms[ch] - 0.5 / 2f32.sqrt()).abs() < 0.01, "均方根不对：{loud:?}");
        }
        let hot = level("正弦.wav", 4.0);
        assert!(hot.peak.iter().all(|&p| p > 1.0), "放大 10 倍没爆：{hot:?}");
        make("左响右轻.wav", "aevalsrc=0.5*sin(2*PI*1000*t)|0.05*sin(2*PI*1000*t):s=48000");
        let lr = level("左响右轻.wav", 1.0);
        assert!((lr.peak[0] - 0.5).abs() < 0.01 && (lr.peak[1] - 0.05).abs() < 0.005, "左右的峰值不对（接反了？）：{lr:?}");
        assert!((lr.rms[0] - 0.5 / 2f32.sqrt()).abs() < 0.01 && (lr.rms[1] - 0.05 / 2f32.sqrt()).abs() < 0.002, "左右的均方根不对：{lr:?}");
    }
}
