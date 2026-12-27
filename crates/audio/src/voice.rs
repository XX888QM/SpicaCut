
use crate::decode;
use crate::dsp::{db_to_gain, gain_to_db, limit, rms, to_mono, Biquad};
use crate::stretch::pitch_shift;
use crate::{Reporter, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Voice {
    Girl,
    Child,
    Uncle,
    OldMan,
    Whisper,
    Chipmunk,
    Monster,
    Robot,
    Alien,
    Shake,
    Phone,
    Walkie,
    Radio,
    Megaphone,
    Underwater,
    Ktv,
    Hall,
    Cave,
    Echo,
    Chorus,
    Enhance(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Rust,
    RustThenFfmpeg,
    Ffmpeg,
}

use Voice::*;

impl Voice {
    pub const ALL: [Voice; 20] =
        [Girl, Child, Uncle, OldMan, Whisper, Chipmunk, Monster, Robot, Alien, Shake, Phone, Walkie, Radio, Megaphone, Underwater, Ktv, Hall, Cave, Echo, Chorus];

    pub fn id(self) -> &'static str {
        self.info().0
    }
    pub fn name(self) -> &'static str {
        self.info().1
    }
    pub fn engine(self) -> Engine {
        match self {
            Alien => Engine::RustThenFfmpeg,
            Whisper | Robot | Walkie | Radio | Chorus => Engine::Ffmpeg,
            _ => Engine::Rust,
        }
    }
    pub fn from_id(id: &str) -> Option<Voice> {
        match id.split_once(':') {
            None if id == "enhance" => Some(Enhance(100)),
            Some(("enhance", n)) => n.parse().ok().filter(|n| (1..=100).contains(n)).map(Enhance),
            _ => Self::ALL.into_iter().find(|v| v.id() == id),
        }
    }
    pub fn key(self) -> String {
        match self {
            Enhance(p) if p < 100 => format!("enhance:{p}"),
            v => v.id().into(),
        }
    }

    fn info(self) -> (&'static str, &'static str) {
        match self {
            Girl => ("girl", "少女"),
            Child => ("child", "童声"),
            Uncle => ("uncle", "大叔"),
            OldMan => ("oldman", "老爷爷"),
            Whisper => ("whisper", "悄悄话"),
            Chipmunk => ("chipmunk", "花栗鼠"),
            Monster => ("monster", "怪兽"),
            Robot => ("robot", "机器人"),
            Alien => ("alien", "外星人"),
            Shake => ("shake", "发抖"),
            Phone => ("phone", "电话"),
            Walkie => ("walkie", "对讲机"),
            Radio => ("radio", "老收音机"),
            Megaphone => ("megaphone", "大喇叭"),
            Underwater => ("underwater", "水下"),
            Ktv => ("ktv", "KTV"),
            Hall => ("hall", "大礼堂"),
            Cave => ("cave", "山洞"),
            Echo => ("echo", "回声"),
            Chorus => ("chorus", "合唱"),
            Enhance(_) => ("enhance", "人声增强"),
        }
    }

    pub fn ffmpeg_af(self, rate: u32) -> Option<String> {
        Some(match self {
            Whisper => "afftfilt=real='hypot(re,im)*cos((random(0)*2-1)*2*PI)':imag='hypot(re,im)*sin((random(1)*2-1)*2*PI)':win_size=128:overlap=0.8,highpass=f=300".into(),
            Robot => "afftfilt=real='hypot(re,im)':imag='0':win_size=512:overlap=0.75,highpass=f=80".into(),
            Alien => "aeval='val(ch)*sin(2*PI*70*t)':c=same,flanger=depth=5:speed=0.7:regen=40".into(),
            Walkie => "highpass=f=600,lowpass=f=2600,acompressor=threshold=-30dB:ratio=10:makeup=6,acrusher=bits=7:mix=0.55:mode=log:aa=1,highpass=f=500,lowpass=f=3000".into(),
            Radio => format!("highpass=f=220,lowpass=f=4200,acompressor=threshold=-24dB:ratio=4:makeup=4,asoftclip=type=atan:threshold=0.7,vibrato=f=0.8:d=0.05[v];anoisesrc=c=pink:a=0.012:r={rate}[n];[v][n]amix=inputs=2:duration=first:normalize=0"),
            Chorus => "chorus=0.6:0.85:45|60|75:0.42|0.36|0.3:0.28|0.45|0.6:1.6|1.3|1.9".into(),
            _ => return None,
        })
    }
}

struct Chain<'a> {
    x: &'a mut Vec<f32>,
    ch: u16,
    rate: u32,
}

impl Chain<'_> {
    fn pitch(&mut self, f: f64) -> &mut Self {
        *self.x = pitch_shift(self.x, self.ch, self.rate, f);
        self
    }
    fn hp(&mut self, f: f64) -> &mut Self {
        Biquad::highpass(f, std::f64::consts::FRAC_1_SQRT_2, self.rate, self.ch).run(self.x);
        self
    }
    fn lp(&mut self, f: f64) -> &mut Self {
        Biquad::lowpass(f, std::f64::consts::FRAC_1_SQRT_2, self.rate, self.ch).run(self.x);
        self
    }
    fn eq(&mut self, f: f64, q: f64, db: f64) -> &mut Self {
        Biquad::peaking(f, q, db, self.rate, self.ch).run(self.x);
        self
    }
    fn bass(&mut self, db: f64, f: f64) -> &mut Self {
        Biquad::lowshelf(f, db, self.rate, self.ch).run(self.x);
        self
    }
    fn volume(&mut self, db: f64) -> &mut Self {
        let g = db_to_gain(db) as f32;
        self.x.iter_mut().for_each(|v| *v *= g);
        self
    }
    fn softclip(&mut self, t: f32) -> &mut Self {
        self.x.iter_mut().for_each(|v| *v = t * (*v / t).tanh());
        self
    }
    fn hardclip(&mut self, t: f32) -> &mut Self {
        self.x.iter_mut().for_each(|v| *v = v.clamp(-t, t));
        self
    }
    fn echo(&mut self, in_gain: f32, out_gain: f32, taps: &[(f64, f32)]) -> &mut Self {
        let ch = self.ch as usize;
        let src = self.x.clone();
        let taps: Vec<(usize, f32)> = taps.iter().map(|&(ms, d)| ((ms / 1000.0 * self.rate as f64).round() as usize * ch, d)).collect();
        for (i, v) in self.x.iter_mut().enumerate() {
            let mut s = src[i] * in_gain;
            for &(d, g) in &taps {
                if i >= d {
                    s += src[i - d] * g;
                }
            }
            *v = s * out_gain;
        }
        self
    }
    fn vibrato(&mut self, f: f64, d: f64) -> &mut Self {
        let ch = self.ch as usize;
        let src = self.x.clone();
        let frames = src.len() / ch;
        let width = d * 0.005 * self.rate as f64;
        for n in 0..frames {
            let delay = width * (0.5 + 0.5 * (2.0 * std::f64::consts::PI * f * n as f64 / self.rate as f64).sin());
            let p = n as f64 - delay;
            let (i, fr) = (p.floor(), (p - p.floor()) as f32);
            for c in 0..ch {
                let at = |k: f64| if k >= 0.0 { src[k as usize * ch + c] } else { 0.0 };
                self.x[n * ch + c] = at(i) * (1.0 - fr) + at(i + 1.0) * fr;
            }
        }
        self
    }
    fn tremolo(&mut self, f: f64, d: f64) -> &mut Self {
        let ch = self.ch as usize;
        let rate = self.rate as f64;
        for (n, fr) in self.x.chunks_mut(ch).enumerate() {
            let g = (1.0 - d * (0.5 + 0.5 * (2.0 * std::f64::consts::PI * f * n as f64 / rate).sin())) as f32;
            fr.iter_mut().for_each(|v| *v *= g);
        }
        self
    }
    fn compress(&mut self, thr_db: f64, ratio: f64, attack_ms: f64, release_ms: f64, makeup: f64) -> &mut Self {
        crate::dsp::compress(self.x, self.ch, self.rate, thr_db, ratio, attack_ms, release_ms, makeup);
        self
    }
}

fn rust_part(v: Voice, x: &mut Vec<f32>, ch: u16, rate: u32) {
    let mut c = Chain { x, ch, rate };
    match v {
        Girl => c.pitch(1.22).hp(140.0).eq(3500.0, 1.0, 3.0),
        Child => c.pitch(1.4),
        Uncle => c.pitch(0.78),
        OldMan => c.pitch(0.88).vibrato(5.5, 0.22).tremolo(6.0, 0.35).hp(170.0).lp(4200.0),
        Chipmunk => c.pitch(1.8),
        Monster => c.pitch(0.58).bass(6.0, 120.0).softclip(0.6).echo(0.8, 0.7, &[(25.0, 0.35), (45.0, 0.25)]),
        Alien => c.pitch(1.12),
        Shake => c.vibrato(8.0, 0.5).tremolo(8.0, 0.7),
        Phone => c.hp(350.0).lp(3200.0).compress(-20.0, 4.0, 20.0, 250.0, 3.0),
        Megaphone => c.hp(500.0).lp(4500.0).volume(9.0).hardclip(0.5).eq(1800.0, 1.0, 6.0).echo(0.8, 0.6, &[(38.0, 0.3), (90.0, 0.18)]),
        Underwater => c.lp(520.0).lp(700.0).vibrato(1.6, 0.35).tremolo(2.3, 0.35).bass(4.0, 200.0),
        Ktv => c.eq(3200.0, 1.0, 3.0).compress(-22.0, 3.0, 20.0, 250.0, 3.0).echo(0.9, 0.75, &[(65.0, 0.32), (130.0, 0.24), (195.0, 0.17), (260.0, 0.11)]),
        Hall => c.echo(0.85, 0.75, &[(31.0, 0.42), (67.0, 0.36), (113.0, 0.3), (179.0, 0.24), (263.0, 0.18), (397.0, 0.12)]),
        Cave => c.lp(5500.0).echo(0.8, 0.8, &[(90.0, 0.55), (210.0, 0.45), (380.0, 0.36), (600.0, 0.28), (900.0, 0.2)]),
        Echo => c.echo(0.8, 0.88, &[(250.0, 0.4), (500.0, 0.25)]),
        Whisper | Robot | Walkie | Radio | Chorus | Enhance(_) => &mut c,
    };
}

fn env(x: &[f32], ch: u16, rate: u32) -> Vec<f32> {
    let step = (rate / 400) as usize;
    to_mono(x, ch).chunks_exact(step).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / step as f32).sqrt()).collect()
}

fn lag(a: &[f32], b: &[f32]) -> i64 {
    let (mut best, mut at) = (0f32, 0i64);
    let n = a.len().min(b.len()) as i64;
    for l in -60i64..=60 {
        let s: f32 = (60..(n - 60).max(60)).map(|i| a[i as usize] * b[(i + l) as usize]).sum();
        if s > best {
            (best, at) = (s, l);
        }
    }
    at
}

fn fit(y: &[f32], ch: usize, frames: usize, shift: i64) -> Vec<f32> {
    let mut out = vec![0f32; frames * ch];
    for f in 0..frames as i64 {
        let s = f + shift;
        if s >= 0 && ((s as usize + 1) * ch) <= y.len() {
            out[f as usize * ch..(f as usize + 1) * ch].copy_from_slice(&y[s as usize * ch..(s as usize + 1) * ch]);
        }
    }
    out
}

pub fn apply(v: Voice, x: &[f32], channels: u16, rate: u32, r: &Reporter) -> Result<Vec<f32>> {
    if let Enhance(p) = v {
        return crate::enhance::enhance(x, channels, rate, p as f64 / 100.0, r);
    }
    let ch = channels as usize;
    let frames = x.len() / ch;
    let mut y = x.to_vec();
    r.check()?;
    rust_part(v, &mut y, channels, rate);
    r.check()?;
    if let Some(af) = v.ffmpeg_af(rate) {
        let got = decode::filter(&y, channels, rate, &af)?;
        let l = lag(&env(&y, channels, rate), &env(&got, channels, rate));
        y = fit(&got, ch, frames, l * (rate / 400) as i64);
    }
    let gain = (rms(x) / rms(&y).max(1e-9)).clamp(0.25, 4.0) as f32;
    y.iter_mut().for_each(|s| *s *= gain);
    limit(&mut y, channels, rate, gain_to_db(0.95));
    Ok(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 名字不重样_id_对得上现版() {
        let ids: std::collections::HashSet<_> = Voice::ALL.iter().map(|v| v.id()).collect();
        let names: std::collections::HashSet<_> = Voice::ALL.iter().map(|v| v.name()).collect();
        assert_eq!(ids.len(), 20);
        assert_eq!(names.len(), 20);
        for v in Voice::ALL {
            assert_eq!(Voice::from_id(v.id()), Some(v));
            assert_eq!(v.ffmpeg_af(48_000).is_some(), v.engine() != Engine::Rust, "{v:?}");
        }
        assert_eq!(Voice::from_id("enhance"), Some(Voice::Enhance(100)));
        assert_eq!(Voice::from_id("enhance:40"), Some(Voice::Enhance(40)));
        for bad in ["enhance:0", "enhance:101", "enhance:x", "girl:50"] {
            assert_eq!(Voice::from_id(bad), None, "{bad}");
        }
        for v in [Voice::Enhance(100), Voice::Enhance(40), Voice::Robot] {
            assert_eq!(Voice::from_id(&v.key()), Some(v));
        }
        assert_eq!(Voice::Enhance(100).key(), "enhance");
    }
}
