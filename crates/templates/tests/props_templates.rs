
use serde_json::json;
use std::collections::BTreeMap;
use yunxin_templates::frame::{frame, Env, Layer};
use yunxin_templates::instance::{make_room, CAPTION_BAND};
use yunxin_templates::layout::{wrap_text, Approx, Ctx};
use yunxin_templates::make::{make, make_with, price_of, sets, split, Cue, Look, MakeInput, MakeMedia};
use yunxin_templates::source::{resolve, TemplateParams};
use yunxin_templates::*;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
}

const POOL: [&str; 14] = ["字", "中", "a", "Z", "0", "9", " ", "|", "€", "😀", "¥", "-", "元", "。"];

fn rand_text(r: &mut Rng, chars: usize) -> String {
    (0..chars).map(|_| *r.pick(&POOL)).collect()
}

fn us(s: f64) -> i64 {
    (s * 1e6).round() as i64
}

fn all() -> Vec<Template> {
    templates()
}

fn rand_media(r: &mut Rng, n: usize, video_p: f64) -> Vec<MediaIn> {
    (0..n)
        .map(|i| {
            let video = r.chance(video_p);
            let secs = if !video {
                None
            } else {
                match r.range(0, 5) {
                    0 => None,
                    1 => Some(0.0),
                    2 => Some(r.unit() * 5.0),
                    _ => Some(1.0 + r.unit() * 60.0),
                }
            };
            MediaIn { path: format!("m/{i}.{}", if video { "mp4" } else { "jpg" }), video, secs }
        })
        .collect()
}

fn valid_fill(r: &mut Rng, t: &Template) -> FillIn {
    let mut fill = FillIn::default();
    let n = r.range(0, t.slots.len() as i64 + 2) as usize;
    fill.media = rand_media(r, n, 0.3);
    for f in &t.fields {
        if r.chance(0.4) {
            let len = *r.pick(&[0, 1, f.max_len, f.max_len / 2, f.max_len.saturating_sub(1)]);
            fill.texts.insert(f.id.clone(), rand_text(r, len.min(f.max_len)));
        }
    }
    fill.theme = r.range(0, t.themes.len() as i64 - 1) as usize;
    let known: Vec<&String> = t.themes.iter().flat_map(|th| th.vars.keys()).collect();
    for _ in 0..r.range(0, 3) {
        let k = (*r.pick(&known)).clone();
        fill.vars.insert(k, format!("#{:06x}", r.next() % 0x1000000));
    }
    for _ in 0..r.range(0, 3) {
        let slot = r.range(0, t.slots.len() as i64 - 1) as usize;
        let edge = |r: &mut Rng| {
            let u = r.unit() as f32;
            *r.pick(&[0.0f32, 1.0, 0.5, u])
        };
        let zoom = {
            let u = 1.0 + 2.0 * r.unit() as f32;
            *r.pick(&[1.0f32, 3.0, u])
        };
        fill.frames.insert(
            slot,
            Framing { fit: if r.chance(0.5) { Fit::Cover } else { Fit::Contain }, x: edge(r), y: edge(r), zoom },
        );
    }
    for _ in 0..r.range(0, 3) {
        fill.hide.push(r.range(0, t.clips.len() as i64 - 1) as usize);
    }
    fill
}


#[test]
fn wrong_names_in_a_fill_always_fail_and_are_named() {
    let ts = all();
    let junk_keys = ["text", "medias", "file", "themes", "frame", "start", "hidden", "fil", "x", "路径", "p9.9", ""];
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let t = r.pick(&ts);
        let good = valid_fill(&mut r, t);
        let mut fill = serde_json::to_value(&good).unwrap();
        let (what, word): (&str, String) = match r.range(0, 7) {
            0 => {
                let k = format!("p{}.{}", r.range(10, 99), r.range(10, 99));
                fill["texts"][&k] = json!("字");
                ("字编号", k)
            }
            1 => {
                let n = r.range(t.themes.len() as i64, t.themes.len() as i64 + 50);
                fill["theme"] = json!(n);
                ("配色序号", "配色".into())
            }
            2 => {
                let k = format!("zz{}", r.range(0, 9999));
                fill["vars"][&k] = json!("#ff0000");
                ("变量名", k)
            }
            3 => {
                let n = r.range(t.slots.len() as i64, t.slots.len() as i64 + 30);
                fill["frames"][n.to_string()] = json!({ "zoom": 1.5 });
                ("取景空位", format!("第 {n} 格"))
            }
            4 => {
                let n = r.range(t.clips.len() as i64, t.clips.len() as i64 + 30);
                let hide = fill.get("hide").cloned().unwrap_or(json!([]));
                let mut h = hide.as_array().unwrap().clone();
                h.push(json!(n));
                fill["hide"] = json!(h);
                ("藏层序号", format!("第 {n} 层"))
            }
            5 => {
                let k = format!("{}{}", r.pick(&junk_keys), r.range(0, 99));
                fill[&k] = json!(1);
                ("多余的键", k)
            }
            6 => {
                let k = format!("{}{}", r.pick(&junk_keys), r.range(0, 99));
                fill["media"] = json!([{ "path": "a.jpg", &k: 1 }]);
                ("素材里多余的键", k)
            }
            _ => {
                let k = format!("{}{}", r.pick(&junk_keys), r.range(0, 99));
                let slot = r.range(0, t.slots.len() as i64 - 1);
                fill["frames"][slot.to_string()] = json!({ &k: 1 });
                ("取景里多余的键", k)
            }
        };
        let params = json!({ "fill": fill });
        let outcome: Result<Instance, String> = if seed % 12 == 0 {
            resolve(&t.id, &params).map(|x| x.1)
        } else {
            serde_json::from_value::<FillIn>(params["fill"].clone()).map_err(|e| e.to_string()).and_then(|f| t.instantiate(&f))
        };
        let e = outcome.err().unwrap_or_else(|| panic!("seed {seed} {}：{what}「{word}」该报错却通过了：{params}", t.id));
        assert!(e.contains(&word), "seed {seed} {}：{what}报错没点名「{word}」：{e}", t.id);
        t.instantiate(&good).unwrap_or_else(|e| panic!("seed {seed} {}：对的填写被拒：{e} {good:?}", t.id));
    }
}

#[test]
fn unknown_keys_in_params_fail_for_every_template_kind() {
    let ids: Vec<String> = template_specs().into_iter().map(|s| s.id).filter(|id| !id.starts_with("make:")).collect();
    assert_eq!(ids.len(), 30);
    let mut ids = ids;
    ids.extend(text_templates().into_iter().map(|t| format!("text:{}", t.id)));
    for (n, id) in ids.iter().enumerate() {
        for k in ["secz", "capton", "wides", "makes", "fills"] {
            let e = resolve(id, &json!({ k: 1 })).err().unwrap_or_else(|| panic!("{id} 多写 {k} 该报错"));
            assert!(e.contains(k), "{id} {k}：{e}");
        }
        resolve(id, &json!({})).unwrap_or_else(|e| panic!("{n} {id}：{e}"));
    }
}

#[test]
fn text_length_limit_counts_characters_and_never_truncates() {
    for t in all() {
        for f in &t.fields {
            for unit in ["字", "a", "😀", "中a"] {
                let n = f.max_len;
                let ok: String = unit.chars().cycle().take(n).collect();
                assert_eq!(ok.chars().count(), n);
                let mut fill = FillIn::default();
                fill.texts.insert(f.id.clone(), ok.clone());
                let inst = t.instantiate(&fill).unwrap_or_else(|e| panic!("{} {}：正好 {n} 字被拒：{e}", t.id, f.id));
                let all = serde_json::to_string(&inst.clips).unwrap();
                let esc = serde_json::to_string(&ok).unwrap();
                assert!(all.contains(&esc[1..esc.len() - 1]), "{} {}：{n} 字的内容没原样放进去", t.id, f.id);
                let too: String = unit.chars().cycle().take(n + 1).collect();
                fill.texts.insert(f.id.clone(), too);
                let e = t.instantiate(&fill).err().unwrap_or_else(|| panic!("{} {}：超 1 个字该报错", t.id, f.id));
                assert!(e.contains("最多"), "{e}");
            }
        }
    }
}

#[test]
fn framing_ranges_are_enforced_at_both_edges() {
    let t = templates().into_iter().find(|t| t.id == "burn").unwrap();
    let try_it = |f: Framing| t.instantiate(&FillIn { frames: BTreeMap::from([(0, f)]), ..Default::default() });
    let inside = [0.0f32, 1.0, 0.5, 0.001, 0.999];
    let outside = [-0.0001f32, 1.0001, -1.0, 2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    for &x in &inside {
        for &y in &inside {
            for zoom in [1.0f32, 3.0, 2.0, 1.0001, 2.9999] {
                try_it(Framing { x, y, zoom, ..Default::default() }).unwrap_or_else(|e| panic!("x {x} y {y} zoom {zoom} 该收：{e}"));
            }
        }
    }
    for &bad in &outside {
        assert!(try_it(Framing { x: bad, ..Default::default() }).is_err(), "x {bad} 该拒");
        assert!(try_it(Framing { y: bad, ..Default::default() }).is_err(), "y {bad} 该拒");
    }
    for zoom in [0.0f32, 0.9999, 0.5, -1.0, 3.0001, 4.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(try_it(Framing { zoom, ..Default::default() }).is_err(), "zoom {zoom} 该拒");
    }
}

#[test]
fn valid_fills_always_instantiate_and_match_the_fill() {
    let ts = all();
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed ^ 0xABCD);
        let t = r.pick(&ts);
        let fill = valid_fill(&mut r, t);
        let inst = t.instantiate(&fill).unwrap_or_else(|e| panic!("seed {seed} {}：合法填写被拒：{e}\n{fill:?}", t.id));
        let again = t.instantiate(&fill).unwrap();
        assert_eq!(inst, again, "seed {seed} {}：同一份填写套两次不一样", t.id);
        for (k, v) in &fill.vars {
            assert_eq!(inst.vars.get(k), Some(v), "seed {seed} {}：改的变量 {k} 没生效", t.id);
        }
        for (k, v) in &t.themes[fill.theme].vars {
            if !fill.vars.contains_key(k) {
                assert_eq!(inst.vars.get(k), Some(v), "seed {seed} {}：配色里的 {k} 丢了", t.id);
            }
        }
        let want: Vec<&str> = t.clips.iter().enumerate().filter(|(i, _)| !fill.hide.contains(i)).map(|(_, c)| c.name.as_str()).collect();
        let got: Vec<&str> = inst.clips.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(got, want, "seed {seed} {}：藏层后剩下的不对 hide={:?}", t.id, fill.hide);
        assert_eq!(inst.slot_media.len(), t.slots.len());
        for (i, m) in inst.slot_media.iter().enumerate() {
            let want = (!fill.media.is_empty()).then(|| fill.media[i % fill.media.len()].clone());
            assert_eq!(m, &want, "seed {seed} {}：第 {i} 个空位素材不对", t.id);
        }
        for c in &inst.clips {
            if let PlacedBody::Media { slot, path, video, .. } = &c.body {
                let m = inst.slot_media[*slot].as_ref();
                assert_eq!(path.as_deref(), m.map(|m| m.path.as_str()), "seed {seed} {}：框的路径跟素材表不一致", t.id);
                assert_eq!(*video, m.is_some_and(|m| m.video), "seed {seed} {}：框的视频标记不一致", t.id);
            }
        }
        assert_eq!(inst.duration, us(t.beats * inst.beat));
        let kept: Vec<&Clip> = t.clips.iter().enumerate().filter(|(i, _)| !fill.hide.contains(i)).map(|(_, c)| c).collect();
        for (c, src) in inst.clips.iter().zip(kept) {
            assert_eq!((c.start, c.dur, c.track), (us(src.start * inst.beat), us(src.beats * inst.beat), src.track), "seed {seed} {}：{} 时间换算不对", t.id, c.name);
            assert!(c.start >= 0 && c.dur > 0, "seed {seed} {}：{} 起点或长度不对", t.id, c.name);
            assert!(c.start + c.dur <= inst.duration + us(1e-3 * inst.beat) + 2, "seed {seed} {}：{} 结束 {} 超出总长 {}", t.id, c.name, c.start + c.dur, inst.duration);
        }
        assert_eq!(inst.frames, fill.frames);
        assert!(inst.starts.is_empty());
    }
}

#[test]
fn fill_instance_and_params_survive_json_round_trip() {
    let ts = all();
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed ^ 0x77);
        let t = r.pick(&ts);
        let mut fill = valid_fill(&mut r, t);
        if r.chance(0.5) && !fill.media.is_empty() {
            fill.media[0] = MediaIn { path: "v.mp4".into(), video: true, secs: Some(600.0) };
            let need = t.slots[0].beats * t.beat_secs(&fill) * t.slots[0].speed;
            fill.starts.insert(0, r.unit() * (600.0 - need).max(0.0));
        }
        let back: FillIn = serde_json::from_str(&serde_json::to_string(&fill).unwrap()).unwrap();
        assert!(same_json(&serde_json::to_value(&back).unwrap(), &serde_json::to_value(&fill).unwrap()), "seed {seed} {}：填写写出再读回来变了\n{fill:?}\n{back:?}", t.id);
        let inst = t.instantiate(&fill).unwrap_or_else(|e| panic!("seed {seed} {}：{e}", t.id));
        let back: Instance = serde_json::from_str(&serde_json::to_string(&inst).unwrap()).unwrap();
        assert!(same_json(&serde_json::to_value(&back).unwrap(), &serde_json::to_value(&inst).unwrap()), "seed {seed} {}：套好的片子写出再读回来变了", t.id);
        let p = TemplateParams { fill, captions: r.chance(0.5), secs: r.chance(0.5).then_some(3.5), ..Default::default() };
        let back: TemplateParams = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
        assert_eq!(back, p, "seed {seed}：草稿参数写出再读回来变了");
    }
}

fn same_json(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value::*;
    match (a, b) {
        (Number(x), Number(y)) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 1e-9 * x.as_f64().unwrap().abs().max(1.0),
        (Array(x), Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_json(p, q)),
        (Object(x), Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_json(v, w))),
        _ => a == b,
    }
}


#[test]
fn starts_accepted_exactly_when_playback_stays_inside_the_video() {
    let ts: Vec<Template> = all().into_iter().filter(|t| !t.slots.is_empty()).collect();
    let (mut accepted, mut rejected) = (0, 0);
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed ^ 0x5151);
        let t = r.pick(&ts);
        let slot = r.range(0, t.slots.len() as i64 - 1) as usize;
        let n = r.range(0, 4) as usize;
        let mut media = rand_media(&mut r, n, 0.8);
        let len = media.get(slot % n.max(1)).and_then(|m| m.secs).unwrap_or(10.0);
        if r.chance(0.3) && !media.is_empty() {
            let k = slot % media.len();
            media[k].video = true;
            media[k].secs = Some(len);
        }
        let beat = t.beat_secs(&FillIn { media: media.clone(), ..Default::default() });
        let need = t.slots[slot].beats * beat * t.slots[slot].speed;
        let from = match r.range(0, 9) {
            0 => 0.0,
            1 => len - need,
            2 => len - need + 0.0009,
            3 => len - need + 0.0021,
            4 => len,
            5 => -0.5,
            6 => r.unit() * len.max(1.0),
            7 => f64::NAN,
            8 => f64::INFINITY,
            _ => (len - need - r.unit()).max(0.0),
        };
        let fill = FillIn { media: media.clone(), starts: BTreeMap::from([(slot, from)]), ..Default::default() };
        let m = (!media.is_empty()).then(|| &media[slot % media.len()]);
        let known = m.and_then(|m| m.secs).filter(|l| *l > 0.0);
        let expect = m.is_some_and(|m| m.video) && from.is_finite() && from >= 0.0 && known.is_some_and(|l| from < l && from + need <= l + 1e-3);
        let got = t.instantiate(&fill);
        assert_eq!(got.is_ok(), expect, "seed {seed} {} 空位{slot}：起点 {from} 要放 {need} 视频 {:?} → {:?}", t.id, m, got.as_ref().err());
        if let Ok(inst) = got {
            accepted += 1;
            assert_eq!(inst.starts.get(&slot), Some(&us(from)), "seed {seed}：记下的起点不对");
            assert!(from + need <= known.unwrap() + 1e-3 + 1e-9, "seed {seed}：播放越过了视频末尾");
            let earlier = FillIn { starts: BTreeMap::from([(slot, from / 2.0)]), ..fill.clone() };
            assert!(t.instantiate(&earlier).is_ok(), "seed {seed}：起点 {from} 能收，{} 却不收", from / 2.0);
        } else {
            rejected += 1;
        }
    }
    assert!(accepted > 300 && rejected > 300, "生成器偏了：收 {accepted} 拒 {rejected}");
}

#[test]
fn promo_video_start_covers_the_offer_and_price_pages() {
    let params = |secs: f64, from: f64| json!({
        "make": { "set": "promo", "theme": "", "input": {
            "texts": { "title": "开业大酬宾", "now": "398" },
            "photos": [{ "path": "cover.jpg" }, { "path": "offer.mp4", "video": true, "secs": secs }],
            "offers": ["新客首租八折", "满三天送一天"]
        } },
        "fill": { "starts": { "1": from } }
    });
    for from in [6.0, 2.602] {
        assert!(resolve("make:promo", &params(10.0, from)).is_err(), "不能从第 {from} 秒连续播放 7.4 秒");
    }
    for (secs, from) in [(10.0, 2.6), (3.7, 0.0), (4.0, 0.0)] {
        let (tpl, inst) = resolve("make:promo", &params(secs, from)).unwrap();
        let slot = &tpl.slots[1];
        assert_eq!(inst.starts[&1], us(from));
        assert_eq!(slot.start, 3.2);
        assert!((slot.beats - 7.4).abs() < 1e-6);
        assert!((from + slot.beats * slot.speed - secs).abs() < 1e-6);
    }
}

#[test]
fn unset_starts_change_nothing_and_set_starts_only_add_starts() {
    let ts = all();
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed ^ 0x99);
        let t = r.pick(&ts);
        let mut fill = valid_fill(&mut r, t);
        fill.media = vec![MediaIn { path: "v.mp4".into(), video: true, secs: Some(900.0) }];
        let plain = t.instantiate(&fill).unwrap();
        let with_empty = t.instantiate(&FillIn { starts: BTreeMap::new(), ..fill.clone() }).unwrap();
        assert_eq!(serde_json::to_string(&plain).unwrap(), serde_json::to_string(&with_empty).unwrap());
        assert!(!serde_json::to_string(&plain).unwrap().contains("\"starts\""), "seed {seed}：没设起点却写出了 starts");
        let mut set = fill.clone();
        let slot = r.range(0, t.slots.len() as i64 - 1) as usize;
        let need = t.slots[slot].beats * t.beat_secs(&set) * t.slots[slot].speed;
        set.starts.insert(slot, r.unit() * (900.0 - need).max(0.0));
        let some = t.instantiate(&set).unwrap_or_else(|e| panic!("seed {seed} {}：{e}", t.id));
        assert_eq!(Instance { starts: BTreeMap::new(), ..some.clone() }, plain, "seed {seed} {}：设了起点却改了别的", t.id);
        assert_eq!(some.starts.len(), 1);
    }
}

#[test]
fn beat_follows_the_first_video_only_for_talk_templates() {
    for t in all() {
        for seed in 1..=40u64 {
            let mut r = Rng::new(seed);
            let secs = [None, Some(0.0), Some(-3.0), Some(1.0 + r.unit() * 100.0)][(seed % 4) as usize];
            let fill = FillIn { media: vec![MediaIn { path: "v.mp4".into(), video: r.chance(0.7), secs }], ..Default::default() };
            let beat = t.beat_secs(&fill);
            let inst = t.instantiate(&fill).unwrap();
            if t.talk && secs.is_some_and(|s| s > 0.0) {
                assert!((beat - secs.unwrap() / t.beats).abs() < 1e-12, "{}：口播一拍不对", t.id);
                assert!((inst.duration as f64 - secs.unwrap() * 1e6).abs() <= 1.0, "{}：口播总长 {} 不等于视频 {secs:?}", t.id, inst.duration);
            } else {
                assert_eq!(beat, t.music.beat, "{}：不是口播的模板一拍几秒变了", t.id);
            }
        }
    }
}


#[test]
fn framing_place_keeps_aspect_covers_or_contains_and_scales_linearly() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let b = [r.range(-500, 500) as f32, r.range(-500, 500) as f32, (1.0 + r.unit() * 2000.0) as f32, (1.0 + r.unit() * 2000.0) as f32];
        let (iw, ih) = ((1.0 + r.unit() * 8000.0) as f32, (1.0 + r.unit() * 8000.0) as f32);
        let f = Framing { fit: if r.chance(0.5) { Fit::Cover } else { Fit::Contain }, x: *[0.0f32, 1.0, 0.5, r.unit() as f32].get(r.range(0, 3) as usize).unwrap(), y: *[0.0f32, 1.0, 0.5, r.unit() as f32].get(r.range(0, 3) as usize).unwrap(), zoom: *[1.0f32, 3.0, 1.0 + 2.0 * r.unit() as f32].get(r.range(0, 2) as usize).unwrap() };
        let p = f.place(b, iw, ih);
        let eps = 1e-3 * (b[2].max(b[3]).max(p[2]).max(p[3]));
        assert!(p[2] > 0.0 && p[3] > 0.0, "seed {seed}：{b:?} {iw}x{ih} {f:?} → {p:?}");
        assert!(((p[2] / p[3]) / (iw / ih) - 1.0).abs() < 1e-3, "seed {seed}：比例变了 {b:?} {iw}x{ih} {f:?} → {p:?}");
        let one = Framing { zoom: 1.0, ..f }.place(b, iw, ih);
        assert!(((p[2] / one[2]) - f.zoom).abs() < 1e-3 * f.zoom, "seed {seed}：放大不是线性的");
        match f.fit {
            Fit::Cover if f.zoom >= 1.0 => {
                assert!(p[0] <= b[0] + eps && p[0] + p[2] >= b[0] + b[2] - eps && p[1] <= b[1] + eps && p[1] + p[3] >= b[1] + b[3] - eps, "seed {seed}：铺满没盖住框 {b:?} {iw}x{ih} {f:?} → {p:?}");
            }
            Fit::Contain => {
                assert!(one[2] <= b[2] + eps && one[3] <= b[3] + eps, "seed {seed}：整张放进却出了框 {b:?} {iw}x{ih} → {one:?}");
                assert!((one[2] - b[2]).abs() < eps || (one[3] - b[3]).abs() < eps, "seed {seed}：整张放进却没贴住框的一条边");
            }
            _ => {}
        }
        if f.x == 0.0 {
            assert!((p[0] - b[0]).abs() < eps, "seed {seed}：x=0 没贴左边");
        }
        if f.x == 1.0 {
            assert!((p[0] + p[2] - (b[0] + b[2])).abs() < eps, "seed {seed}：x=1 没贴右边");
        }
        if f.y == 0.0 {
            assert!((p[1] - b[1]).abs() < eps, "seed {seed}：y=0 没贴上边");
        }
        if f.y == 1.0 {
            assert!((p[1] + p[3] - (b[1] + b[3])).abs() < eps, "seed {seed}：y=1 没贴下边");
        }
    }
}


#[test]
fn template_specs_agree_with_the_templates_they_describe() {
    let specs = template_specs();
    let ids: std::collections::BTreeSet<&String> = specs.iter().map(|s| &s.id).collect();
    assert_eq!(ids.len(), specs.len(), "清单里编号有重复");
    assert_eq!(specs.len(), 34);
    for s in &specs {
        let fids: std::collections::BTreeSet<&String> = s.fields.iter().map(|f| &f.id).collect();
        assert_eq!(fids.len(), s.fields.len(), "{}：字段编号重复", s.id);
        assert!(!s.themes.is_empty() && !s.name.is_empty(), "{}", s.id);
        if let Some(m) = s.make {
            assert_eq!(s.id, format!("make:{m}"));
            assert!(s.slots.is_empty() && s.secs.is_none());
            for th in &s.themes {
                let c = th.color.as_deref().unwrap_or_else(|| panic!("{} {}：配色没有主色", s.id, th.name));
                assert!(c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|c| c.is_ascii_hexdigit()), "{} {c}", s.id);
                assert!(th.id.is_some());
            }
            for f in &s.fields {
                assert!(["text", "lines", "photos", "photo", "times"].contains(&f.kind.unwrap()), "{} {}", s.id, f.id);
                assert_eq!(f.lines, matches!(f.kind, Some("lines") | Some("times")));
                assert!(f.max_len.is_none());
            }
        }
    }
    for t in all() {
        let s = specs.iter().find(|s| s.id == t.id).unwrap_or_else(|| panic!("清单里没有 {}", t.id));
        assert_eq!(s.slots.len(), t.slots.len(), "{}", t.id);
        for (i, (sp, sl)) in s.slots.iter().zip(&t.slots).enumerate() {
            assert!((sp.secs - sl.beats * t.music.beat).abs() < 6e-4, "{} 空位 {i} 秒数", t.id);
            assert_eq!(sp.kind, if t.talk && i == 0 { "video" } else { "any" });
        }
        assert_eq!(s.fields.len(), t.fields.len());
        for (sf, f) in s.fields.iter().zip(&t.fields) {
            assert_eq!((&sf.id, sf.max_len, &sf.default), (&f.id, Some(f.max_len), &f.default));
            assert!(sf.default.chars().count() <= f.max_len, "{} {}：默认字比上限还长", t.id, f.id);
        }
        assert_eq!(s.themes.len(), t.themes.len());
        for (st, th) in s.themes.iter().zip(&t.themes) {
            assert_eq!((&st.name, &st.color), (&th.name, &th.vars.get("a").cloned()), "{} 配色清单跟模板不一致", t.id);
        }
        assert!((s.secs.unwrap() - t.beats * t.music.beat).abs() < 6e-4);
        assert_eq!(s.talk, t.talk);
        let mut fill = FillIn { theme: t.themes.len() - 1, ..Default::default() };
        for f in &s.fields {
            fill.texts.insert(f.id.clone(), f.default.clone());
        }
        t.instantiate(&fill).unwrap_or_else(|e| panic!("{}：照清单填套不上：{e}", t.id));
    }
    for s in sets() {
        for (tid, _) in &s.themes {
            let input = MakeInput { texts: BTreeMap::from([("name".to_string(), "测试车".to_string()), ("title".to_string(), "标题".to_string())]), from: 0.0, to: 10.0, ..Default::default() };
            let m = make(s.id, tid, &input).unwrap_or_else(|e| panic!("{} {tid}：{e}", s.id));
            assert_eq!(m.template.themes[0].vars.get("acc").map(|s| s.to_lowercase()), yunxin_templates::make::theme_color(s.id, tid), "{} {tid}：片子主色跟清单不一致", s.id);
        }
    }
}


fn rand_input(r: &mut Rng, set: &str) -> MakeInput {
    let mut texts = BTreeMap::new();
    for k in ["name", "tagline", "slogan", "price", "priceNote", "note", "cta", "shop", "brand", "phone", "address", "closing", "title", "sub", "was", "now", "deadline", "button", "person", "role"] {
        if r.chance(0.45) {
            let len = *r.pick(&[1usize, 2, 5, 12, 40]);
            let mut s = rand_text(r, len);
            if r.chance(0.2) {
                s = format!("{}{}", r.pick(&["398", "39.9元/盒", "¥198-298 元起", "12月31日", "  "]), s);
            }
            texts.insert(k.to_string(), s);
        }
    }
    if r.chance(0.8) {
        texts.insert(if set == "promo" || set == "talk" { "title" } else { "name" }.to_string(), format!("标{}", rand_text(r, 3)));
    }
    let photo = |r: &mut Rng| MakeMedia {
        path: format!("p/{}.jpg", r.range(0, 99)),
        video: r.chance(0.3),
        secs: *r.pick(&[0.0, 0.5, 1.4, 3.0, 12.0, 90.0]),
        width: *r.pick(&[0u32, 723, 1920, 1080]),
        height: *r.pick(&[0u32, 1085, 1080, 1920]),
    };
    let np = r.range(0, 12) as usize;
    let photos: Vec<MakeMedia> = (0..np).map(|_| photo(r)).collect();
    let logo = r.chance(0.2).then(|| MakeMedia { video: false, ..photo(r) });
    let list = |r: &mut Rng, n: i64| {
        let mut v = Vec::new();
        for _ in 0..r.range(0, n) {
            let l = r.range(0, 8) as usize;
            let extra = if r.chance(0.4) { "|说明" } else { "" };
            v.push(format!("{}{}", rand_text(r, l), extra));
        }
        v
    };
    let points = list(r, 20);
    let offers = list(r, 8);
    let from = *r.pick(&[0.0, 2.0, 13.5]);
    let to = from + *r.pick(&[1.0, 2.0, 8.0, 30.0, 120.0]);
    let cue = |r: &mut Rng| Cue { at: from + r.unit() * (to - from) * *r.pick(&[1.0, 0.5, 1.2]) - if r.chance(0.1) { 0.0 } else { 0.0 }, text: { let l = r.range(0, 6) as usize; rand_text(r, l) }, sub: rand_text(r, 2) };
    let keywords = (0..r.range(0, 4)).map(|_| cue(r)).collect();
    let chapters = (0..r.range(0, 4)).map(|_| cue(r)).collect();
    MakeInput { texts, photos, logo, points, offers, keywords, chapters, from, to, tail: r.chance(0.3).then(|| to + r.unit() * 3.0), bar: *r.pick(&[None, Some(true), Some(false)]), end: *r.pick(&[None, Some(true), Some(false)]) }
}

fn media_slots(n: &yunxin_templates::model::Node, out: &mut Vec<usize>) {
    if let yunxin_templates::model::Kind::Media { slot, .. } = n.kind {
        out.push(slot);
    }
    for c in &n.children {
        media_slots(c, out);
    }
}

#[test]
fn make_never_panics_and_lays_out_a_consistent_timeline() {
    let names = ["product", "car", "promo", "talk"];
    let (mut ok, mut err) = (0, 0);
    for seed in 1..=100u64 {
        let mut r = Rng::new(seed);
        let set = *r.pick(&names);
        let input = rand_input(&mut r, set);
        let look = Look { wide: r.chance(0.3), captions: r.chance(0.5) };
        let theme = *r.pick(&["", "warm", "blue", "red", "nope"]);
        let res = std::panic::catch_unwind(|| make_with(set, theme, &input, look));
        let res = res.unwrap_or_else(|_| panic!("seed {seed}：{set} {look:?} 排镜头崩了 输入 {input:?}"));
        let m = match res {
            Ok(m) => m,
            Err(_) => {
                err += 1;
                continue;
            }
        };
        ok += 1;
        let t = &m.template;
        assert_eq!(m.shots.len(), t.clips.len(), "seed {seed} {set}：镜头名数量跟片段数不一样");
        assert!(!t.clips.is_empty());
        let mut end: f64 = 0.0;
        for c in &t.clips {
            assert!(c.beats > 0.0, "seed {seed} {set}：{} 长度 {} 不为正", c.name, c.beats);
            assert!(c.start >= -0.0015, "seed {seed} {set}：{} 起点 {} 是负的", c.name, c.start);
            end = end.max(c.start + c.beats);
        }
        assert!((t.beats - end).abs() < 0.0015, "seed {seed} {set}：总长 {} 不等于最晚结束 {end}", t.beats);
        for (i, a) in t.clips.iter().enumerate() {
            for b in &t.clips[i + 1..] {
                if a.track == b.track {
                    let overlap = (a.start + a.beats).min(b.start + b.beats) - a.start.max(b.start);
                    assert!(overlap <= 0.0016, "seed {seed} {set}：{} 和 {} 同在第 {} 轨重叠 {overlap}", a.name, b.name, a.track);
                }
            }
        }
        assert!(m.media.len() <= input.photos.len() + 1);
        assert_eq!(m.media.len(), input.photos.len() + input.logo.is_some() as usize, "seed {seed} {set}：素材表长度");
        let mut used = Vec::new();
        for c in &t.clips {
            if let Body::Layer { root } = &c.body {
                media_slots(root, &mut used);
            }
        }
        for s in &used {
            assert!(*s < m.media.len() && *s < t.slots.len(), "seed {seed} {set}：用到第 {s} 个素材，素材表 {} 空位 {}", m.media.len(), t.slots.len());
        }
        assert_eq!(t.slots.len(), used.iter().max().map_or(0, |k| k + 1), "seed {seed} {set}：空位数不是最大序号+1");
        for (i, s) in t.slots.iter().enumerate() {
            assert!((0.1..=1.0).contains(&s.speed), "seed {seed} {set}：空位 {i} 慢放 {}", s.speed);
            if used.contains(&i) {
                assert!(s.beats > 0.0 && s.start >= -0.0015 && s.start + s.beats <= t.beats + 0.0015, "seed {seed} {set}：空位 {i} 时间 {}+{}", s.start, s.beats);
            }
        }
        let inst = t.instantiate(&FillIn { media: m.media.clone(), ..Default::default() }).unwrap_or_else(|e| panic!("seed {seed} {set}：排好的片子套不上：{e}"));
        assert_eq!(inst.slot_media.len(), t.slots.len());
        assert_eq!(inst.duration, us(t.beats * inst.beat));
        let m2 = make_with(set, theme, &input, look).unwrap();
        assert_eq!(m2, m, "seed {seed} {set}：同样的输入排出来不一样");
        let p = TemplateParams { make: Some(yunxin_templates::source::MakeParams { set: set.into(), theme: theme.into(), input: input.clone() }), captions: look.captions, wide: look.wide, ..Default::default() };
        let back: TemplateParams = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
        assert_eq!(back, p, "seed {seed}：一键成片参数存盘读回来变了");
    }
    assert!(ok > 30 && err > 3, "生成器偏了：成 {ok} 败 {err}");
}

#[test]
fn make_rejects_missing_required_and_out_of_range_inputs() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let blank = *r.pick(&["", " ", "  \t", "　"]);
        let ws_only = |s: &str| s.trim().is_empty();
        for (set, key) in [("car", "name"), ("product", "name"), ("promo", "title")] {
            let input = MakeInput { texts: BTreeMap::from([(key.to_string(), blank.to_string())]), ..Default::default() };
            assert!(ws_only(blank));
            assert!(make(set, "", &input).is_err(), "seed {seed} {set}：必填项只有空白却排出来了");
        }
        let ok_input = MakeInput { texts: BTreeMap::from([("name".to_string(), "车".to_string()), ("title".to_string(), "标题".to_string())]), ..Default::default() };
        let mut bad = ok_input.clone();
        bad.logo = Some(MakeMedia { video: true, ..Default::default() });
        for set in ["car", "product", "promo"] {
            assert!(make(set, "", &bad).unwrap_err().contains("头像"), "{set}");
        }
        let from = r.unit() * 100.0;
        let short = r.unit() * 1.99;
        assert!(make("talk", "", &MakeInput { from, to: from + short, ..Default::default() }).is_err(), "seed {seed}：{short} 秒的口播该报错");
        let long = MakeInput { from, to: from + 2.0 + r.unit() * 100.0, ..Default::default() };
        assert!(make("talk", "", &long).is_ok(), "seed {seed}：{from}..{} 的口播空输入该排得出来", long.to);
        let to = long.to;
        let cue = |at: f64| vec![Cue { at, text: "重点".into(), sub: String::new() }];
        for (at, good) in [(from, true), (to - 0.31, true), (to - 0.3, false), (to, false), (to + 5.0, false), (from - 0.5, false), (from - 0.0005, true)] {
            let res = make("talk", "", &MakeInput { keywords: cue(at), ..long.clone() });
            assert_eq!(res.is_ok(), good, "seed {seed}：重点词在 {at}（视频 {from}..{to}）该{}：{:?}", if good { "收" } else { "拒" }, res.err());
            let res = make("talk", "", &MakeInput { chapters: cue(at), ..long.clone() });
            assert_eq!(res.is_ok(), good, "seed {seed}：章节在 {at}（视频 {from}..{to}）");
        }
    }
    assert!(make("nope", "", &MakeInput::default()).is_err());
    let input = MakeInput { texts: BTreeMap::from([("name".to_string(), "车".to_string())]), ..Default::default() };
    assert_eq!(make("car", "不存在", &input).unwrap(), make("car", "warm", &input).unwrap());
}

fn talk_input(r: &mut Rng, keywords: bool) -> (MakeInput, f64, f64) {
    let from = *r.pick(&[0.0, 2.0, 13.5]);
    let to = from + *r.pick(&[3.0, 8.0, 30.0, 120.0]);
    let n = if keywords { r.range(1, 4) } else { 0 };
    let keywords: Vec<Cue> = (0..n).map(|_| Cue { at: from + r.unit() * (to - from - 0.31), text: "重点".into(), sub: String::new() }).collect();
    let chapters: Vec<Cue> = (0..r.range(0, 3)).map(|_| Cue { at: from + r.unit() * (to - from - 0.31), text: "章".into(), sub: String::new() }).collect();
    let input = MakeInput {
        texts: BTreeMap::from([("title".to_string(), "大标题|副".to_string()), ("person".to_string(), "王".to_string())]),
        keywords,
        chapters,
        from,
        to,
        end: Some(false),
        ..Default::default()
    };
    (input, from, to)
}

#[test]
fn talk_title_name_and_bar_stay_inside_the_video() {
    for seed in 1..=600u64 {
        let mut r = Rng::new(seed ^ 0x3131);
        let (mut input, from, to) = talk_input(&mut r, false);
        if seed % 2 == 1 {
            input.texts.remove("person");
        }
        let Ok(m) = make("talk", "", &input) else { continue };
        let len = to - from;
        for c in &m.template.clips {
            assert!(c.start >= -0.0015 && c.start + c.beats <= len + 0.0015, "seed {seed}：{} 在视频 0–{len} 之外：{}–{}", c.name, c.start, c.start + c.beats);
        }
    }
}

#[test]
fn talk_keyword_pages_stay_inside_the_video() {
    for seed in 1..=600u64 {
        let mut r = Rng::new(seed ^ 0x3132);
        let (input, from, to) = talk_input(&mut r, true);
        let Ok(m) = make("talk", "", &input) else { continue };
        let len = to - from;
        for c in &m.template.clips {
            assert!(c.start >= -0.0015 && c.start + c.beats <= len + 0.0015, "seed {seed}：{} 在视频 0–{len} 之外：{}–{}（重点词 {:?}）", c.name, c.start, c.start + c.beats, input.keywords.iter().map(|k| k.at - from).collect::<Vec<_>>());
        }
    }
}

#[test]
fn talk_keyword_pages_start_at_their_cue_and_use_the_remaining_video_at_the_end() {
    let (mut pages, mut near_end, mut close_pairs, mut full_length) = (0, 0, 0, 0);
    for seed in 1..=2500u64 {
        let mut r = Rng::new(seed ^ 0x6B65);
        let from = *r.pick(&[0.0, 2.0, 13.5]);
        let len = *r.pick(&[2.0, 3.0, 8.0, 30.0, 120.0]);
        let to = from + len;
        let mut ats: Vec<f64> = Vec::new();
        for _ in 0..r.range(1, 4) {
            let last = ats.last().copied().unwrap_or(from);
            let at = match r.range(0, 7) {
                0 => from,
                1 => to - 0.301,
                2 => to - 0.6,
                3 => to - 0.61,
                4 => to - 2.6,
                5 => last + *r.pick(&[0.05, 0.59, 0.6, 0.61, 2.59, 2.6, 2.61]),
                _ => from + r.unit() * (len - 0.301),
            };
            if at >= from && at < to - 0.3005 {
                ats.push(at);
            }
        }
        ats.sort_by(|a, b| a.total_cmp(b));
        ats.dedup();
        let keywords: Vec<Cue> = ats.iter().enumerate().map(|(k, at)| Cue { at: *at, text: format!("重点{k}"), sub: String::new() }).collect();
        let input = MakeInput { keywords, from, to, bar: Some(false), end: Some(false), ..Default::default() };
        if ats.is_empty() {
            continue;
        }
        let m = make("talk", "", &input).unwrap_or_else(|e| panic!("seed {seed}：重点词都在视频里（{from}..{to}，{ats:?}）却排不出来：{e}"));
        let keys: Vec<&Clip> = m.template.clips.iter().filter(|c| c.name.starts_with("口播-重点")).collect();
        assert_eq!(keys.len(), ats.len(), "seed {seed}：{} 个重点词排出 {} 页（{from}..{to}，{ats:?}）", ats.len(), keys.len());
        for (k, at) in ats.iter().enumerate() {
            let c = keys.iter().find(|c| c.name == format!("口播-重点{}", k + 1)).unwrap_or_else(|| panic!("seed {seed}：没有第 {} 个重点词的页", k + 1));
            let what = format!("seed {seed}：视频 {from}..{to}，重点词在 {ats:?}，第 {} 页 {}–{}", k + 1, c.start, c.start + c.beats);
            let (start, end, t) = (c.start, c.start + c.beats, at - from);
            let until_next = ats.get(k + 1).map_or(len, |n| n - from) - t;
            let until_video_end = len - t;
            assert!((start - t).abs() <= 0.0015, "{what}：该从重点词那一刻（{t}）开始");
            let expected = until_next.clamp(0.6, 2.6).min(until_video_end);
            assert!((c.beats - expected).abs() <= 0.0015, "{what}：这一页应放 {expected} 秒");
            assert!(end <= len + 0.0015, "{what}：这一页不该伸出视频结尾（{len}）");
            if until_video_end < 0.6 {
                near_end += 1;
            }
            if until_next >= 0.6 {
                assert!(c.beats <= until_next + 0.0015, "{what}：离下一个重点词还有 {until_next} 秒，这一页不该盖到下一页");
            } else {
                close_pairs += 1;
            }
            if until_next >= 2.6 && until_video_end >= 2.6 {
                assert!((c.beats - 2.6).abs() <= 0.0015, "{what}：后面空着 2.6 秒以上，这一页该放满 2.6 秒");
                full_length += 1;
            }
            pages += 1;
        }
    }
    assert!(pages > 3000 && near_end > 100 && close_pairs > 200 && full_length > 500, "生成器偏了：{pages} 页，其中离结尾不足 0.6 秒的 {near_end} 页、离下一个不足 0.6 秒的 {close_pairs} 页、放满的 {full_length} 页");
}

#[test]
fn make_uses_at_most_the_documented_number_of_photos() {
    for seed in 1..=120u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 15) as usize;
        let photos: Vec<MakeMedia> = (0..n).map(|i| MakeMedia { path: format!("p{i}.jpg"), width: 100, height: 100, ..Default::default() }).collect();
        for (set, cap, key) in [("car", 9usize, "name"), ("product", 9, "name"), ("promo", 4, "title")] {
            let input = MakeInput { texts: BTreeMap::from([(key.to_string(), "名".to_string())]), photos: photos.clone(), offers: vec!["满百减十".to_string()], ..Default::default() };
            let m = make(set, "", &input).unwrap();
            let used = m.template.slots.iter().filter(|s| s.beats > 0.0).count();
            assert!(used <= cap.min(n.max(1)), "seed {seed} {set}：{n} 张只该用 {cap} 张，实际 {used}");
        }
    }
}


fn w05(s: &str) -> f32 {
    s.chars().map(|c| if c.is_ascii() { 0.5 } else { 1.0 }).sum()
}

fn rand_line(r: &mut Rng) -> String {
    const BITS: [&str; 26] = ["398", "39.9", "1,000", "2026", "元", "元/天", "公里", "个月", "天", " ", "款", "日租价", "现价", "汉兰达", "七座大空间", "，", "。", "abc", "A", "手", "工", "桂", "花", "糕", "好", "/"];
    (0..r.range(1, 14)).map(|_| *r.pick(&BITS)).collect()
}

#[test]
fn wrapping_neither_loses_nor_invents_characters() {
    for seed in 1..=8000u64 {
        let mut r = Rng::new(seed);
        let text = if r.chance(0.2) { format!("{}\n{}", rand_line(&mut r), rand_line(&mut r)) } else { rand_line(&mut r) };
        let room = 1.0 + r.unit() as f32 * 14.0;
        let (keep, balance) = (r.chance(0.5), r.chance(0.5));
        let lines = wrap_text(&text, room, keep, balance, &w05);
        let strip = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(strip(&lines.concat()), strip(&text), "seed {seed}：{text:?} room {room} keep {keep} balance {balance} → {lines:?}");
        assert!(!lines.is_empty(), "seed {seed}：{text:?} 折出 0 行");
        assert!(lines.len() >= text.split('\n').count(), "seed {seed}：{text:?} → {lines:?}");
    }
}

#[test]
fn wrapping_keeps_number_and_unit_together() {
    const UNITS: &str = "元角块毛天日月年号时分秒岁个次件斤克米折人位条张台辆套盒瓶袋箱间层楼期名度倍成万千百亿周";
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed ^ 0x4444);
        let text = rand_line(&mut r);
        if text.contains(" ，") || text.contains(" 。") || text.contains(" /") {
            continue;
        }
        let room = 2.0 + r.unit() as f32 * 12.0;
        let balance = r.chance(0.5);
        let lines = wrap_text(&text, room, true, balance, &w05);
        for i in 1..lines.len() {
            let first = lines[i].chars().next().unwrap_or(' ');
            let prev_digit = lines[i - 1].trim_end().ends_with(|c: char| c.is_ascii_digit());
            assert!(!(UNITS.contains(first) && prev_digit), "seed {seed}：{text:?} room {room} balance {balance} → {lines:?} 数字跟单位拆在两行");
            let prev: Vec<char> = lines[i - 1].trim_end().chars().collect();
            let digit_at = |k: usize| prev.len() > k && prev[prev.len() - 1 - k].is_ascii_digit();
            let tail2: String = prev.iter().rev().take(2).rev().collect();
            let near_number = digit_at(0) || (digit_at(1) && UNITS.contains(prev[prev.len() - 1])) || (digit_at(2) && ["公里", "公斤", "小时", "分钟", "平米", "千克", "毫升", "厘米", "千米", "万元", "周年", "个月", "星期"].contains(&tail2.as_str()));
            assert!(!(first == '/' && near_number), "seed {seed}：{text:?} room {room} → {lines:?} 斜杠到了行首");
            assert!(!"，。、：；！？".contains(first), "seed {seed}：{text:?} room {room} → {lines:?} 标点到了行首");
        }
    }
}

#[test]
fn wrapping_never_starts_a_line_with_punctuation_even_after_a_space() {
    for text in ["日租价  ，含税", "日租价　。含税", "日租价\t！含税"] {
        for keep in [true, false] {
            let lines = wrap_text(text, 2.0, keep, true, &w05);
            assert_eq!(lines.concat(), text);
            assert!(lines.iter().all(|l| !l.trim_start().starts_with(['，', '。', '！'])), "{lines:?}");
        }
    }
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed ^ 0x6161);
        let n = r.range(3, 14) as usize;
        let mut text: String = (0..n).map(|i| ["手", "工", "桂", "花", "糕", "好", "吃", "不", "贵"][(i * 5 + r.range(0, 2) as usize) % 9]).collect();
        let at = text.char_indices().nth(r.range(1, n as i64 - 1) as usize).unwrap().0;
        text.insert_str(at, " ，");
        let room = r.range(2, 10) as f32;
        let lines = wrap_text(&text, room, true, r.chance(0.5), &w05);
        for l in &lines[1.min(lines.len())..] {
            assert!(!l.starts_with(['，', '。', '、']), "seed {seed}：{text:?} room {room} → {lines:?} 标点到了行首");
        }
    }
}

#[test]
fn wrapping_never_leaves_a_single_character_last_line() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed ^ 0x2222);
        let n = r.range(2, 40) as usize;
        let text: String = (0..n).map(|i| ["手", "工", "桂", "花", "糕", "好", "吃", "不", "贵", "看", "车", "价"][(i * 7 + r.range(0, 3) as usize) % 12]).collect();
        let room = r.range(3, 14) as f32;
        let balance = r.chance(0.5);
        let lines = wrap_text(&text, room, true, balance, &w05);
        if lines.len() > 1 {
            let last = lines.last().unwrap();
            assert!(last.chars().count() >= 2, "seed {seed}：{text:?} room {room} balance {balance} → {lines:?} 末行只剩一个字");
        }
        for l in &lines {
            assert!(w05(l) <= room + 1e-4, "seed {seed}：{text:?} room {room} → {lines:?} 有一行 {l:?} 宽 {} 超出", w05(l));
        }
    }
}

#[test]
fn price_split_is_lossless_and_never_cuts_through_a_number() {
    const BITS: [&str; 20] = ["398", "39.9", "1,000", "0", "¥", "￥", " ", "元", "元/天", "起", "-", "~", "至", "面议", "x", "，", "198-298", "起租", "天", "."];
    for seed in 1..=20000u64 {
        let mut r = Rng::new(seed);
        let s: String = (0..r.range(0, 7)).map(|_| *r.pick(&BITS)).collect();
        let (a, b) = price_of(&s);
        let strip = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(strip(&format!("{a}{b}")), strip(&s), "seed {seed}：{s:?} → ({a:?}, {b:?}) 拼回去不是原文");
        assert!(!b.starts_with(char::is_whitespace), "seed {seed}：{s:?} 单位前面带着空白 {b:?}");
        if let Some(rest) = s.trim().strip_prefix(a.as_str()) {
            if a.ends_with(|c: char| c.is_ascii_digit()) {
                assert!(!rest.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == ','), "seed {seed}：{s:?} → ({a:?}, {b:?}) 数字被切断");
            }
        }
        let t = s.trim();
        let t2 = t.trim_start_matches(['¥', '￥']).trim_start();
        if t2.starts_with(|c: char| c.is_ascii_digit()) {
            assert!(a.chars().any(|c| c.is_ascii_digit()), "seed {seed}：{s:?} → ({a:?}, {b:?}) 前面没有数字");
        } else {
            assert_eq!((a.as_str(), b.as_str()), (t, ""), "seed {seed}：{s:?} 没有数字该整个当价格");
        }
    }
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let np = r.range(1, 4);
        let mut parts: Vec<String> = Vec::new();
        for _ in 0..np {
            let l = r.range(0, 4) as usize;
            parts.push(rand_text(&mut r, l).replace(['|', '｜'], ""));
        }
        let sep = *r.pick(&["|", "｜"]);
        let s = parts.join(sep);
        let (a, b) = split(&s);
        assert_eq!(a, parts[0].trim(), "seed {seed}：{s:?}");
        assert_eq!(b, parts[1..].join(" ").trim(), "seed {seed}：{s:?}");
    }
}


#[test]
fn every_template_with_slots_has_four_valid_placeholder_colors() {
    for t in all() {
        assert_eq!(t.placeholder.len(), 4, "{}：占位色不是 4 个，空位会画成黑块", t.id);
        for c in &t.placeholder {
            assert!(c.rgba().is_some_and(|p| p[3] == 255), "{}：占位色 {c:?} 不是不透明的合法颜色", t.id);
        }
        let inst = t.instantiate(&FillIn::default()).unwrap();
        let mut frames = 0;
        for c in &inst.clips {
            if let PlacedBody::Media { path, video, .. } = &c.body {
                assert!(path.is_none() && !*video, "{}：没给素材却有路径", t.id);
                frames += 1;
            }
        }
        assert!(frames > 0, "{}：没有照片框", t.id);
        assert!(inst.slot_media.iter().all(|m| m.is_none()));
    }
}

fn lowest(l: &Layer, m: &yunxin_templates::frame::Mat, op: f32, cut: f32, low: &mut f32) {
    let o = op * l.opacity;
    if o < 0.05 {
        return;
    }
    let mm = yunxin_templates::frame::mul(m, &l.m);
    if let yunxin_templates::frame::Content::Text(t) = &l.content {
        let [x, y, w, h] = t.area;
        for (a, b) in [(x, y + h), (x + w, y + h)] {
            *low = low.max((mm[1] * a + mm[3] * b + mm[5]).min(cut));
        }
    }
    let bottom = |r: [f32; 4]| [(r[0], r[1] + r[3]), (r[0] + r[2], r[1] + r[3])].iter().map(|(a, b)| mm[1] * a + mm[3] * b + mm[5]).fold(f32::MIN, f32::max);
    let mut cut = if l.clip_children { cut.min(bottom([0.0, 0.0, l.w, l.h])) } else { cut };
    if let Some(yunxin_templates::frame::Shape2::Rect { rect, .. }) = &l.clip {
        cut = cut.min(bottom(*rect));
    }
    for k in &l.kids {
        lowest(k, &mm, o, cut, low);
    }
}

fn lowest_in(inst: &Instance, stage: (f32, f32), times: &dyn Fn(f64) -> Vec<f64>) -> f32 {
    let env = Env { ctx: Ctx { stage, measure: &Approx, font: inst.vars.get("font").cloned().unwrap_or_else(|| "hei".into()) }, vars: &inst.vars };
    let mut low = 0.0f32;
    for c in &inst.clips {
        if let PlacedBody::Layer { root } | PlacedBody::Media { root, .. } = &c.body {
            let len = c.dur as f64 / 1e6;
            for at in times(len) {
                lowest(&frame(root, at, len, &env), &yunxin_templates::frame::IDENTITY, 1.0, f32::MAX, &mut low);
            }
        }
    }
    low
}

#[test]
fn caption_room_pushes_every_template_text_above_the_caption_band() {
    let ts = all();
    let at_eighths = |len: f64| (1..8).map(|k| len * k as f64 / 8.0).collect::<Vec<_>>();
    let mut shrunk = 0;
    for seed in 1..=260u64 {
        let mut r = Rng::new(seed ^ 0xCAFE);
        let t = r.pick(&ts);
        let mut fill = valid_fill(&mut r, t);
        fill.hide.clear();
        for _ in 0..r.range(0, 2) {
            fill.hide.push(r.range(0, t.clips.len() as i64 - 1) as usize);
        }
        let mut inst = t.instantiate(&fill).unwrap();
        let (before_len, before_dur, names) = (inst.clips.len(), inst.duration, inst.clips.iter().map(|c| (c.name.clone(), c.start, c.dur, c.track)).collect::<Vec<_>>());
        let stage = (t.stage.w, t.stage.h);
        let k = make_room(&mut inst, stage);
        assert!(k > 0.0 && k <= 1.0, "seed {seed} {}：缩放 {k} 不在 0–1", t.id);
        let band = stage.1 * CAPTION_BAND.0;
        let low = lowest_in(&inst, stage, &at_eighths);
        assert!(low <= band - 12.0 + 1.0, "seed {seed} {}：让位以后最低的字还到 {low}，字幕条从 {band} 开始（缩到 {k}）", t.id);
        assert_eq!((inst.clips.len(), inst.duration), (before_len, before_dur));
        assert_eq!(inst.clips.iter().map(|c| (c.name.clone(), c.start, c.dur, c.track)).collect::<Vec<_>>(), names, "seed {seed} {}：让位改了时间轴", t.id);
        if k < 1.0 {
            shrunk += 1;
        }
        let k2 = make_room(&mut inst, stage);
        assert!(k2 > 0.999, "seed {seed} {}：已经让开了的再让一次又缩了 {k2}", t.id);
    }
    assert!(shrunk > 20, "生成器偏了：只有 {shrunk} 次真缩了");
}

#[test]
fn make_with_captions_keeps_text_out_of_the_band_and_wide_or_talk_ignore_it() {
    let band = 1920.0 * CAPTION_BAND.0;
    let tenths = |len: f64| (0..(len * 10.0) as usize).map(|i| i as f64 / 10.0 + 0.05).collect::<Vec<_>>();
    let mut checked = 0;
    for seed in 1..=22u64 {
        let mut r = Rng::new(seed ^ 0xBEEF);
        let set = *r.pick(&["product", "car", "promo"]);
        let mut input = rand_input(&mut r, set);
        input.texts.insert(if set == "promo" { "title" } else { "name" }.to_string(), "名字".repeat(r.range(1, 4) as usize));
        let params = |captions: bool, wide: bool| json!({ "make": { "set": set, "theme": "", "input": input }, "captions": captions, "wide": wide });
        let Ok((tpl, inst)) = resolve(&format!("make:{set}"), &params(true, false)) else { continue };
        let low = lowest_in(&inst, (tpl.stage.w, tpl.stage.h), &tenths);
        assert!(low <= band + 1.5, "seed {seed} {set}：开字幕后字还到 {low}，字幕条从 {band} 开始 输入 {input:?}");
        checked += 1;
        let (_, a) = resolve(&format!("make:{set}"), &params(true, true)).unwrap();
        let (_, b) = resolve(&format!("make:{set}"), &params(false, true)).unwrap();
        assert_eq!(a, b, "seed {seed} {set}：横屏开字幕却变了");
    }
    assert!(checked > 8);
    for seed in 1..=10u64 {
        let mut r = Rng::new(seed);
        let input = rand_input(&mut r, "talk");
        let on = make_with("talk", "", &input, Look { wide: false, captions: true });
        let off = make_with("talk", "", &input, Look { wide: false, captions: false });
        assert_eq!(on, off, "seed {seed}：口播包装开字幕却变了");
    }
}

fn layer_has_text(l: &Layer) -> bool {
    matches!(l.content, yunxin_templates::frame::Content::Text(_)) || l.kids.iter().any(layer_has_text)
}

fn full_bleed_textless_blocks(l: &Layer, m: &yunxin_templates::frame::Mat, stage: (f32, f32), out: &mut Vec<String>) {
    use yunxin_templates::frame::Content;
    if l.opacity < 0.05 {
        return;
    }
    let mm = yunxin_templates::frame::mul(m, &l.m);
    if (!l.fills.is_empty() || matches!(l.content, Content::Media { .. })) && !layer_has_text(l) {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (x, y) in [(0.0, 0.0), (l.w, 0.0), (0.0, l.h), (l.w, l.h)] {
            let (px, py) = (mm[0] * x + mm[2] * y + mm[4], mm[1] * x + mm[3] * y + mm[5]);
            b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
        }
        let (w, h) = stage;
        let spans_width = b[0] <= w * 0.03 && b[2] >= w * 0.97;
        let touches_top_or_bottom = b[1] <= h * 0.03 || b[3] >= h * 0.97;
        let at_least_two_fifths_high = b[3] - b[1] >= h * 0.4;
        if spans_width && touches_top_or_bottom && at_least_two_fifths_high {
            let what = match &l.content {
                Content::Media { slot, .. } => format!("第 {slot} 格素材"),
                _ => format!("{:?}", l.fills.iter().map(|f| &f.paint).collect::<Vec<_>>()),
            };
            out.push(format!("{:?} {what}", b.map(|v| v.round() as i32)));
        }
    }
    for k in &l.kids {
        full_bleed_textless_blocks(k, &mm, stage, out);
    }
}

fn frames_per_clip_at_eighths(inst: &Instance, stage: (f32, f32)) -> Vec<(String, usize, Layer)> {
    let env = Env { ctx: Ctx { stage, measure: &Approx, font: inst.vars.get("font").cloned().unwrap_or_else(|| "hei".into()) }, vars: &inst.vars };
    let mut all = Vec::new();
    for c in &inst.clips {
        if let PlacedBody::Layer { root } | PlacedBody::Media { root, .. } = &c.body {
            let len = c.dur as f64 / 1e6;
            for k in 1..8 {
                all.push((c.name.clone(), k, frame(root, len * k as f64 / 8.0, len, &env)));
            }
        }
    }
    all
}

fn full_bleed_blocks_of(l: &Layer, stage: (f32, f32)) -> Vec<String> {
    let mut out = Vec::new();
    full_bleed_textless_blocks(l, &yunxin_templates::frame::IDENTITY, stage, &mut out);
    out.sort();
    out
}

#[test]
fn caption_room_never_shrinks_or_moves_full_bleed_textless_backdrops() {
    let ts = all();
    let salon = ts.iter().find(|t| t.id == "salon").unwrap();
    let stage = (salon.stage.w, salon.stage.h);
    let mut inst = salon.instantiate(&FillIn::default()).unwrap();
    let gradients_under_text = |inst: &Instance| frames_per_clip_at_eighths(inst, stage).iter().filter(|(name, _, _)| name == "文字·项目").flat_map(|(_, _, l)| full_bleed_blocks_of(l, stage)).filter(|s| s.starts_with("[0, 870, 1080, 1920]") && s.contains("Linear")).count();
    assert_eq!(gradients_under_text(&inst), 14, "变美前后两页「文字·项目」各 7 个时刻，字下面都该有那片从 870 到 1920 的黑渐变");
    let k = make_room(&mut inst, stage);
    assert!(k < 1.0, "变美前后默认的字本来就在字幕条以上？缩放 {k}");
    assert_eq!(gradients_under_text(&inst), 14, "变美前后开字幕：字下面那片灰渐变被缩了或挪了");

    let (mut shrunk, mut blocks, mut whole_clips) = (0, 0, 0);
    for seed in 1..=240u64 {
        let mut r = Rng::new(seed ^ 0xB019);
        let t = r.pick(&ts);
        let mut fill = valid_fill(&mut r, t);
        fill.hide.clear();
        for _ in 0..r.range(0, 2) {
            fill.hide.push(r.range(0, t.clips.len() as i64 - 1) as usize);
        }
        let mut inst = t.instantiate(&fill).unwrap();
        let stage = (t.stage.w, t.stage.h);
        let before = frames_per_clip_at_eighths(&inst, stage);
        let k = make_room(&mut inst, stage);
        let after = frames_per_clip_at_eighths(&inst, stage);
        assert_eq!(before.len(), after.len());
        for (i, (b, a)) in before.iter().zip(&after).enumerate() {
            let (was, now) = (full_bleed_blocks_of(&b.2, stage), full_bleed_blocks_of(&a.2, stage));
            assert_eq!(was, now, "seed {seed} {}（缩到 {k}）：片段「{}」第 {}/8 处铺满的没字的底，开字幕让位以后变了（该原样留着，只缩带字的）\n填写 {fill:?}", t.id, b.0, b.1);
            blocks += was.len();
            let middle = &before[i - (b.1 - 1) + 3].2;
            if !layer_has_text(middle) && !full_bleed_blocks_of(middle, stage).is_empty() {
                assert!(b.2 == a.2, "seed {seed} {}（缩到 {k}）：片段「{}」没有字、本身铺满画面，开字幕让位却动了它（第 {}/8 处）\n填写 {fill:?}", t.id, b.0, b.1);
                whole_clips += 1;
            }
        }
        if k < 1.0 {
            shrunk += 1;
        }
    }
    assert!(shrunk > 20 && blocks > 2000 && whole_clips > 500, "生成器偏了：真缩了 {shrunk} 次，看了 {blocks} 块铺满的底、{whole_clips} 帧没字的铺满片段");
}


fn dollar_vars(v: &serde_json::Value, out: &mut std::collections::BTreeSet<String>) {
    match v {
        serde_json::Value::String(s) => {
            if let Some(n) = s.strip_prefix('$') {
                if !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                    out.insert(n.to_string());
                }
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| dollar_vars(x, out)),
        serde_json::Value::Object(o) => o.values().for_each(|x| dollar_vars(x, out)),
        _ => {}
    }
}

#[test]
fn every_color_variable_a_template_uses_is_defined_in_every_theme() {
    for t in all() {
        let mut used = std::collections::BTreeSet::new();
        dollar_vars(&serde_json::to_value(&t.clips).unwrap(), &mut used);
        let first: Vec<&String> = t.themes[0].vars.keys().collect();
        for th in &t.themes {
            assert_eq!(th.vars.keys().collect::<Vec<_>>(), first, "{} 配色「{}」的变量名跟第一套不一样", t.id, th.name);
            for u in &used {
                assert!(th.vars.contains_key(u), "{} 配色「{}」没有定义 ${u}，画出来会是黑色", t.id, th.name);
            }
            for (k, v) in &th.vars {
                if k != "font" {
                    assert!(Color::hex(v).and_then(|c| c.rgba()).is_some(), "{} 配色「{}」的 {k} = {v} 不是合法颜色", t.id, th.name);
                }
            }
        }
    }
}

#[test]
fn gradient_stops_never_go_backwards_and_keep_their_count() {
    use yunxin_templates::frame::{paint, PaintR};
    use yunxin_templates::model::{Paint, Stop};
    let vars = BTreeMap::from([("a".to_string(), "#112233".to_string())]);
    let env = Env { ctx: Ctx { stage: (1080.0, 1920.0), measure: &Approx, font: "hei".into() }, vars: &vars };
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 6) as usize;
        let stops: Vec<Stop> = (0..n)
            .map(|_| Stop {
                color: if r.chance(0.3) { Color::Var("a".into()) } else { Color::Rgba([r.range(0, 255) as u8, 7, 9, 255]) },
                at: r.chance(0.6).then(|| if r.chance(0.5) { Len::pct(r.range(-20, 130) as f32) } else { Len::px(r.range(-300, 3000) as f32) }),
            })
            .collect();
        let (w, h) = (r.range(1, 2000) as f32, r.range(1, 2000) as f32);
        let p = match r.range(0, 2) {
            0 => Paint::Linear { angle: r.range(0, 360) as f32, stops: stops.clone(), repeat: r.chance(0.2) },
            1 => Paint::Radial { circle: r.chance(0.5), size: None, at: [Len::pct(50.0), Len::pct(50.0)], stops: stops.clone(), repeat: false },
            _ => Paint::Conic { from: 0.0, at: [Len::pct(50.0), Len::pct(50.0)], stops: stops.clone(), repeat: false },
        };
        let got = match paint(&env, &p, w, h, 40.0, &[0, 0, 0, 255]) {
            PaintR::Linear { stops, .. } | PaintR::Radial { stops, .. } | PaintR::Conic { stops, .. } => stops,
            PaintR::Solid(_) => panic!("渐变变成了纯色"),
        };
        assert_eq!(got.len(), n, "seed {seed}：色标个数变了");
        for k in 1..got.len() {
            assert!(got[k].0 >= got[k - 1].0, "seed {seed}：色标往回走了 {:?} 输入 {stops:?}", got.iter().map(|g| g.0).collect::<Vec<_>>());
        }
        if stops[0].at.is_none() {
            assert_eq!(got[0].0, 0.0, "seed {seed}：头一个色标没写位置该是 0");
        }
        for (g, s) in got.iter().zip(&stops) {
            let want = match &s.color {
                Color::Var(_) => [0x11, 0x22, 0x33, 255],
                Color::Rgba(c) => *c,
                Color::Current => [0, 0, 0, 255],
            };
            assert_eq!(g.1, want, "seed {seed}：色标颜色换错了");
            assert!(g.0.is_finite(), "seed {seed}：色标位置不是有限的数");
        }
    }
}

#[test]
fn ascii_hex_colors_parse_to_exactly_their_digits_and_other_ascii_text_is_rejected_without_panicking() {
    let nib = |c: char| c.to_digit(16).unwrap() as u8;
    for n in 0..=0xffffu32 {
        for upper in [false, true] {
            let four = if upper { format!("{n:04X}") } else { format!("{n:04x}") };
            let d: Vec<u8> = four.chars().map(nib).collect();
            assert_eq!(Color::hex(&format!("#{four}")), Some(Color::Rgba([d[0] * 17, d[1] * 17, d[2] * 17, d[3] * 17])), "#{four}");
            if n <= 0xfff {
                let three = &four[1..];
                assert_eq!(Color::hex(&format!("#{three}")), Some(Color::Rgba([d[1] * 17, d[2] * 17, d[3] * 17, 255])), "#{three}");
            }
        }
    }
    const JUNK: [&str; 16] = ["#", "a", "F", "0", "9", "g", "G", " ", "-", "z", "x", "_", ".", "ff", "12", "\t"];
    let (mut read, mut refused) = (0, 0);
    for seed in 1..=40000u64 {
        let mut r = Rng::new(seed ^ 0xC010);
        let v = r.next();
        let (rgb, a) = ([(v >> 16) as u8, (v >> 8) as u8, v as u8], (v >> 24) as u8);
        let (six, eight) = (format!("{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]), format!("{:02x}{:02x}{:02x}{a:02x}", rgb[0], rgb[1], rgb[2]));
        assert_eq!(Color::hex(&format!("#{six}")), Some(Color::Rgba([rgb[0], rgb[1], rgb[2], 255])), "seed {seed}：#{six}");
        assert_eq!(Color::hex(&format!("#{}", six.to_uppercase())), Some(Color::Rgba([rgb[0], rgb[1], rgb[2], 255])), "seed {seed}：#{six} 大写");
        assert_eq!(Color::hex(&format!("#{eight}")), Some(Color::Rgba([rgb[0], rgb[1], rgb[2], a])), "seed {seed}：#{eight}");
        assert_eq!(Color::hex(&six), None, "seed {seed}：没有井号的 {six} 不该读得出");
        let text: String = (0..r.range(0, 9)).map(|_| *r.pick(&JUNK)).collect();
        let text = if r.chance(0.7) { format!("#{text}") } else { text };
        let got = std::panic::catch_unwind(|| Color::hex(&text)).unwrap_or_else(|_| panic!("seed {seed}：Color::hex({text:?}) 崩了"));
        let digits = text.strip_prefix('#').filter(|h| [3, 4, 6, 8].contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(got.is_some(), digits.is_some(), "seed {seed}：{text:?} 读成了 {got:?}（只有井号加 3、4、6、8 位十六进制才算颜色）");
        if got.is_some() {
            read += 1;
        } else {
            refused += 1;
        }
    }
    assert!(read > 300 && refused > 20000, "生成器偏了：乱字符串里读得出 {read} 个、读不出 {refused} 个");
}

#[test]
fn hex_color_refuses_plus_signs_between_the_digits() {
    for bad in ["#+1+2+3", "#+f+f+f+f", "#+a0000", "#00+a00"] {
        assert_eq!(Color::hex(bad), None, "{bad} 不是颜色");
    }
}

fn solid_colors_in(l: &Layer, out: &mut Vec<[u8; 4]>) {
    use yunxin_templates::frame::{Content, PaintR};
    let mut paint = |p: &PaintR| match p {
        PaintR::Solid(c) => out.push(*c),
        PaintR::Linear { stops, .. } | PaintR::Radial { stops, .. } | PaintR::Conic { stops, .. } => out.extend(stops.iter().map(|s| s.1)),
    };
    l.fills.iter().for_each(|f| paint(&f.paint));
    if let Content::Text(t) = &l.content {
        paint(&t.fill);
    }
    if let Some(b) = &l.border {
        out.push(b.color);
    }
    for k in &l.kids {
        solid_colors_in(k, out);
    }
}

fn colors_at_mid_clip(inst: &Instance, stage: (f32, f32)) -> Vec<[u8; 4]> {
    let env = Env { ctx: Ctx { stage, measure: &Approx, font: "hei".into() }, vars: &inst.vars };
    let mut out = Vec::new();
    for c in &inst.clips {
        if let PlacedBody::Layer { root } | PlacedBody::Media { root, .. } = &c.body {
            let len = c.dur as f64 / 1e6;
            solid_colors_in(&frame(root, len * 0.5, len, &env), &mut out);
        }
    }
    out
}

#[test]
fn an_overridden_color_variable_recolors_exactly_the_places_that_used_it_and_ascii_junk_values_never_crash_frame_building() {
    let ts = all();
    let (mut recolored, mut junk_accepted, mut junk_refused) = (0usize, 0, 0);
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed ^ 0xC0105);
        let t = r.pick(&ts);
        let stage = (t.stage.w, t.stage.h);
        let names: Vec<&String> = t.themes[0].vars.keys().filter(|k| *k != "font").collect();
        let name = (*r.pick(&names)).clone();
        let old = Color::hex(&t.themes[0].vars[&name]).and_then(|c| c.rgba()).unwrap();
        let v = r.next();
        let new = [(v >> 16) as u8 | 1, (v >> 8) as u8, v as u8, 255];
        let plain = t.instantiate(&FillIn::default()).unwrap();
        let fill = FillIn { vars: BTreeMap::from([(name.clone(), format!("#{:02x}{:02x}{:02x}", new[0], new[1], new[2]))]), ..Default::default() };
        let inst = t.instantiate(&fill).unwrap_or_else(|e| panic!("seed {seed} {}：合法颜色被拒：{e}", t.id));
        let (before, after) = (colors_at_mid_clip(&plain, stage), colors_at_mid_clip(&inst, stage));
        assert_eq!(before.len(), after.len(), "seed {seed} {}：改 {name} 的颜色，画面里的东西多了或少了", t.id);
        for (b, a) in before.iter().zip(&after) {
            if b != a {
                assert_eq!((b[..3].to_vec(), a[..3].to_vec(), a[3]), (old[..3].to_vec(), new[..3].to_vec(), b[3]), "seed {seed} {}：把 {name} 从 {old:?} 改成 {new:?}，却有一处从 {b:?} 变成了 {a:?}", t.id);
                recolored += 1;
            }
        }
        if !literal_or_shared(t, &name, old) {
            assert!(!after.iter().any(|c| c[..3] == old[..3]), "seed {seed} {}：把 {name} 改成 {new:?} 以后，画面里还有原来的 {old:?}（别的变量和写死的颜色都不是它）", t.id);
        }
        const JUNK: [&str; 12] = ["red", "#12", "", "#gggggg", "123456", "$a", "#12345678901", "#", " #fff", "#ff ff", "rgb(1,2,3)", "#00000"];
        let bad = *r.pick(&JUNK);
        let fill = FillIn { vars: BTreeMap::from([(name.clone(), bad.to_string())]), ..Default::default() };
        match t.instantiate(&fill) {
            Err(_) => junk_refused += 1,
            Ok(inst) => {
                junk_accepted += 1;
                let drawn = std::panic::catch_unwind(|| colors_at_mid_clip(&inst, stage));
                assert!(drawn.is_ok(), "seed {seed} {}：{name} 填「{bad}」套模板收下了，取帧却崩了", t.id);
            }
        }
    }
    assert!(recolored > 1000 && junk_accepted + junk_refused == 400, "生成器偏了：换了颜色的地方 {recolored} 处，乱填的收了 {junk_accepted} 个、拒了 {junk_refused} 个");
}

fn literal_or_shared(t: &Template, name: &str, old: [u8; 4]) -> bool {
    let hex = format!("#{:02x}{:02x}{:02x}", old[0], old[1], old[2]);
    let shared = t.themes[0].vars.iter().any(|(k, v)| k != name && Color::hex(v).and_then(|c| c.rgba()).is_some_and(|c| c[..3] == old[..3]));
    shared || serde_json::to_string(&t.clips).unwrap().to_lowercase().contains(&hex)
}

#[test]
fn color_variable_values_that_are_not_colors_are_rejected() {
    let t = templates().into_iter().find(|t| t.id == "road").unwrap();
    let font = FillIn { vars: BTreeMap::from([("font".to_string(), "hei".to_string())]), ..Default::default() };
    assert_eq!(t.instantiate(&font).unwrap().vars["font"], "hei");
    for bad in ["red", "#12", "", "#gggggg", "123456", "$a", "#12345678901"] {
        let fill = FillIn { vars: BTreeMap::from([("a".to_string(), bad.to_string())]), ..Default::default() };
        assert!(t.instantiate(&fill).is_err(), "主色填「{bad}」被收下了（画出来是黑色）");
    }
    for good in ["#abcdef", "#ABCDEF", "#abc", "#abcdef80"] {
        let fill = FillIn { vars: BTreeMap::from([("a".to_string(), good.to_string())]), ..Default::default() };
        assert!(t.instantiate(&fill).is_ok(), "主色填「{good}」该收");
    }
}

#[test]
fn hex_color_parsing_never_panics_on_any_text() {
    const BITS: [&str; 14] = ["#", "a", "F", "0", "9", "g", "中", "é", "😀", " ", "-", "#12", "ff", "\u{0}"];
    for seed in 1..=20000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 9);
        let s: String = (0..n).map(|_| *r.pick(&BITS)).collect();
        let s = if r.chance(0.7) { format!("#{s}") } else { s };
        let got = std::panic::catch_unwind(|| Color::hex(&s));
        let got = got.unwrap_or_else(|_| panic!("seed {seed}：Color::hex({s:?}) 崩了"));
        if got.is_some() {
            let h = &s[1..];
            assert!([3, 4, 6, 8].contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit()), "seed {seed}：{s:?} 不该读得出");
        }
    }
}

#[test]
fn a_user_color_variable_with_non_ascii_text_does_not_crash_frame_building() {
    let t = templates().into_iter().find(|t| t.id == "road").unwrap();
    for bad in ["#红", "#é#", "#红红", "#红红红"] {
        let fill = FillIn { vars: BTreeMap::from([("a".to_string(), bad.to_string())]), ..Default::default() };
        assert!(t.instantiate(&fill).is_err(), "主色填「{bad}」被收下了");
        let mut inst = t.instantiate(&FillIn::default()).unwrap();
        inst.vars.extend(fill.vars);
        let env = Env { ctx: Ctx { stage: (1080.0, 1920.0), measure: &Approx, font: "hei".into() }, vars: &inst.vars };
        for c in &inst.clips {
            if let PlacedBody::Layer { root } | PlacedBody::Media { root, .. } = &c.body {
                let len = c.dur as f64 / 1e6;
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| frame(root, len * 0.5, len, &env)));
                assert!(r.is_ok(), "主色填「{bad}」取帧崩了（片段 {}）", c.name);
            }
        }
    }
}


#[test]
fn length_text_round_trips_and_garbage_never_panics() {
    for seed in 1..=15000u64 {
        let mut r = Rng::new(seed);
        let mut comp = |r: &mut Rng| -> f32 {
            if r.chance(0.5) {
                0.0
            } else {
                *r.pick(&[1.0f32, -1.0, 0.5, -52.0, 100.0, 1080.0, 12345.678, -0.001, 0.0004, 33.333, 1.0e6])
            }
        };
        let l = Len { px: comp(&mut r), pct: comp(&mut r), em: comp(&mut r), vw: comp(&mut r), vh: comp(&mut r) };
        let text = l.to_string();
        let back: Len = text.parse().unwrap_or_else(|e| panic!("seed {seed}：{l:?} 写成「{text}」读不回来：{e}"));
        for (a, b, u) in [(l.px, back.px, "px"), (l.pct, back.pct, "%"), (l.em, back.em, "em"), (l.vw, back.vw, "vw"), (l.vh, back.vh, "vh")] {
            assert!((a - b).abs() <= 5.1e-4 + a.abs() * 1e-6, "seed {seed}：{l:?} 写成「{text}」读回来 {u} 变成 {b}");
        }
        let json = serde_json::to_string(&l).unwrap();
        let back: Len = serde_json::from_str(&json).unwrap_or_else(|e| panic!("seed {seed}：{l:?} 存成 {json} 读不回来：{e}"));
        assert!((back.px - l.px).abs() <= 5.1e-4 + l.px.abs() * 1e-6 && (back.pct - l.pct).abs() <= 5.1e-4 + l.pct.abs() * 1e-6, "seed {seed}：{json}");
        const BITS: [&str; 16] = ["1", "2", ".", "-", "+", "e", "px", "%", "em", "vw", "vh", "中", " ", "é", "9e", "--"];
        let n = r.range(0, 8);
        let junk: String = (0..n).map(|_| *r.pick(&BITS)).collect();
        let res = std::panic::catch_unwind(|| junk.parse::<Len>());
        assert!(res.is_ok(), "seed {seed}：读长度「{junk}」崩了");
    }
}
