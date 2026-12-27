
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
