use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use yunxin_core::keyframe::{Ease, Prop};
use yunxin_core::*;
use yunxin_migrate::convert::{convert, Imported, MediaInfo, Options};
use yunxin_migrate::css;
use yunxin_migrate::film::parse_film;
use yunxin_migrate::report::{Level, Report};
use yunxin_migrate::style::{self, Base, TimeMap};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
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
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn uni(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.f()
    }
    fn dec(&mut self, lo: f64, hi: f64) -> f64 {
        (self.uni(lo, hi) * 100.0).round() / 100.0
    }
    fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
    fn shuffle<T>(&mut self, xs: &mut [T]) {
        for i in (1..xs.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            xs.swap(i, j);
        }
    }
}

const STAGE: (f64, f64) = (1080.0, 1920.0);
const MEDIA: (f64, f64) = (1920.0, 1080.0);

fn probe_fixed(_: &Path) -> Option<MediaInfo> {
    Some(MediaInfo { duration: Some(60.0), size: Some(MEDIA) })
}

fn film_html(css_text: &str, sections: &str) -> String {
    format!(r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=1080, height=1920"><style>{css_text}</style></head><body>{sections}</body></html>"#)
}

fn import_in(dir: &Path, html: &str) -> Imported {
    let film = parse_film(html);
    let opts = Options { draft_dir: dir.to_path_buf(), out_dir: dir.to_path_buf(), ..Default::default() };
    let mut probe = probe_fixed;
    convert(&film, &opts, &mut probe)
}

fn import(html: &str) -> Imported {
    import_in(Path::new("/yx-no-such-draft-dir"), html)
}

fn tmp(tag: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("props-interop-migrate-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn all_clips(p: &Project) -> Vec<&Clip> {
    p.tracks.iter().flat_map(|t| &t.clips).collect()
}

fn core_accepts(p: &Project) -> std::result::Result<(), String> {
    Project::from_json(&p.to_json()).map(|_| ()).map_err(|e| e.message)
}

fn lost(rep: &Report) -> Vec<String> {
    rep.items.iter().filter(|i| i.level == Level::丢失).map(|i| i.msg.clone()).collect()
}

fn look_of(css_text: &str) -> (Visual, Crop, Report) {
    let decls = css::parse_decls(css_text);
    let mut rep = Report::default();
    let placed = style::placement(&decls, STAGE, Some(MEDIA), false, "t", &mut rep);
    let (v, c) = style::look(&decls, &placed, STAGE, "t", &mut rep);
    (v, c, rep)
}

fn hue180(d: f64) -> f64 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn import_dir(dir: &Path) -> Imported {
    let film = parse_film(&std::fs::read_to_string(dir.join("film.html")).unwrap());
    let opts = Options { draft_dir: dir.to_path_buf(), out_dir: dir.to_path_buf(), ..Default::default() };
    let mut probe = |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some((320.0, 240.0)) });
    convert(&film, &opts, &mut probe)
}

fn made_sets(p: &Project) -> Vec<String> {
    all_clips(p).iter().filter_map(|c| match &c.source { Source::Template { template, .. } if template.starts_with("make:") => Some(template.clone()), _ => None }).collect()
}

struct Tok {
    name: &'static str,
    text: String,
    val: f64,
}

fn rand_tok(r: &mut Rng, name: &'static str) -> Tok {
    let (text, val) = match name {
        "blur" => {
            let px = r.dec(-5.0, 60.0);
            (format!("blur({px}px)"), px)
        }
        "hue-rotate" => match r.range(0, 2) {
            0 => {
                let d = r.dec(-720.0, 720.0);
                (format!("hue-rotate({d}deg)"), d)
            }
            1 => {
                let t = r.dec(-2.0, 2.0);
                (format!("hue-rotate({t}turn)"), t * 360.0)
            }
            _ => {
                let d = r.range(-720, 720) as f64;
                (format!("hue-rotate({d})"), d)
            }
        },
        _ => {
            let x = match r.range(0, 5) {
                0 => 1.0,
                1 => 0.0,
                _ => r.dec(-0.3, 3.0),
            };
            if r.chance(0.4) {
                (format!("{name}({}%)", (x * 100.0).round()), (x * 100.0).round() / 100.0)
            } else {
                (format!("{name}({x})"), x)
            }
        }
    };
    Tok { name, text, val }
}

#[test]
fn filter_functions_land_in_adjust_fields() {
    const NAMES: [&str; 5] = ["blur", "hue-rotate", "grayscale", "invert", "brightness"];
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 6);
        let toks: Vec<Tok> = (0..n).map(|_| { let k = r.range(0, 4) as usize; rand_tok(&mut r, NAMES[k]) }).collect();
        let text = toks.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
        let (v, _, rep) = look_of(&format!("filter: {text}"));
        let last = |name: &str| toks.iter().rev().find(|t| t.name == name).map(|t| t.val);
        let a = &v.adjust;
        let ctx = format!("seed {seed}: filter: {text}");
        assert_eq!(a.blur, last("blur").map_or(0.0, |x| x.max(0.0)), "{ctx}");
        assert!(close(a.hue, last("hue-rotate").map_or(0.0, hue180), 1e-9), "{ctx}: hue {}", a.hue);
        assert!((-180.0..180.0).contains(&a.hue), "{ctx}: hue {} 不在 [-180,180)", a.hue);
        assert_eq!(a.grayscale, last("grayscale").map_or(0.0, |x| x.clamp(0.0, 1.0)), "{ctx}");
        assert_eq!(a.invert, last("invert").map_or(0.0, |x| x.clamp(0.0, 1.0)), "{ctx}");
        assert!(close(a.brightness, last("brightness").map_or(0.0, |x| (x - 1.0).clamp(-1.0, 1.0)), 1e-12), "{ctx}: brightness {}", a.brightness);
        assert!(v.legacy_filter.is_empty() && v.effects.is_empty(), "{ctx}: legacy={:?} effects={:?}", v.legacy_filter, v.effects);
        assert!(lost(&rep).is_empty(), "{ctx}: {:?}", rep.items);
    }
}

#[test]
fn unparseable_filter_tokens_are_always_reported() {
    let numeric = ["brightness", "contrast", "saturate", "grayscale", "invert", "sepia"];
    let alien = ["url", "opacity", "foo", "drop_shadow", "Blur"];
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let (tok, needle) = match r.range(0, 3) {
            0 => {
                let n = *r.pick(&numeric);
                (format!("{n}(abc)"), format!("filter: {n}(abc)"))
            }
            1 => {
                let n = *r.pick(&alien);
                (format!("{n}(1)"), format!("{n}()"))
            }
            2 => ("hue-rotate(zzz)".to_string(), "hue-rotate(zzz)".to_string()),
            _ => ("blur(10em)".to_string(), "blur(10em)".to_string()),
        };
        let (v, _, rep) = look_of(&format!("filter: {tok}"));
        let l = lost(&rep);
        assert!(l.iter().any(|m| m.contains(&needle)), "seed {seed}: filter: {tok} 没带过来却没在报告里点名：{:?}", rep.items);
        assert_eq!(v.adjust, Adjust::default(), "seed {seed}: filter: {tok} 不该改任何调节字段");
        assert!(v.legacy_filter.is_empty() && v.effects.is_empty(), "seed {seed}: {tok}");
    }
}

#[test]
fn animated_filter_variables_become_same_named_keyframes() {
    let sheet_props: [(&str, Prop); 7] = [("--fx-blur", Prop::Blur), ("--fx-hue", Prop::Hue), ("--fx-grayscale", Prop::Grayscale), ("--fx-invert", Prop::Invert), ("--fx-brightness", Prop::Brightness), ("--fx-contrast", Prop::Contrast), ("--fx-saturate", Prop::Saturation)];
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let (css_name, prop) = *r.pick(&sheet_props);
        let pcts = [0u32, 25, 50, 75, 100];
        let mut chosen: Vec<u32> = pcts.iter().copied().filter(|_| r.chance(0.7)).collect();
        if chosen.len() < 2 {
            chosen = vec![0, 100];
        }
        let mut vals = Vec::new();
        let mut body = String::new();
        for p in &chosen {
            let (text, val) = match prop {
                Prop::Blur => {
                    let x = r.dec(-3.0, 40.0);
                    (format!("{x}px"), x.max(0.0))
                }
                Prop::Hue => {
                    let d = r.dec(-500.0, 500.0);
                    (format!("{d}deg"), hue180(d))
                }
                Prop::Grayscale | Prop::Invert => {
                    let x = r.dec(-0.5, 1.7);
                    (format!("{x}"), x.clamp(0.0, 1.0))
                }
                _ => {
                    let x = r.dec(0.0, 3.0);
                    (format!("{x}"), x)
                }
            };
            vals.push(val);
            body.push_str(&format!("{p}% {{ {css_name}: {text} }} "));
        }
        let sheet = css::parse_sheet(&format!("@keyframes k {{ {body} }}"));
        let decls = css::parse_decls("animation: k 1s linear both");
        let mut base = Base { x: 0.0, y: 0.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, adjust: Adjust::default() };
        base.adjust.brightness = r.dec(-0.5, 0.5);
        base.adjust.contrast = r.dec(-0.5, 0.5);
        base.adjust.saturation = r.dec(-0.5, 0.5);
        let tm = TimeMap { src_in: 0.0, src_out: 2.0, speed: 1.0, reverse: false, len: 2.0 };
        let mut rep = Report::default();
        let keys = style::motion_keys(&decls, &sheet, &base, &tm, STAGE, "t", &mut rep);
        let ks = keys.get(&prop).unwrap_or_else(|| panic!("seed {seed}: {css_name} 没变成 {prop:?} 关键帧：{:?}", rep.items));
        for (p, val) in chosen.iter().zip(&vals) {
            let want = match prop {
                Prop::Brightness => (base.adjust.brightness + val - 1.0).clamp(-1.0, 1.0),
                Prop::Contrast => (base.adjust.contrast + val - 1.0).clamp(-1.0, 1.0),
                Prop::Saturation => (base.adjust.saturation + val - 1.0).clamp(-1.0, 1.0),
                _ => *val,
            };
            let at = secs(*p as f64 / 100.0);
            let k = ks.iter().find(|k| k.at == at).unwrap_or_else(|| panic!("seed {seed}: {css_name} {p}% 处没有关键帧：{ks:?}"));
            assert!(close(k.value, want, 1e-9), "seed {seed}: {css_name} {p}% 应为 {want}，实为 {}", k.value);
            assert_eq!(k.ease, Ease::Linear, "seed {seed}");
        }
        assert!(lost(&rep).is_empty(), "seed {seed}: {:?}", rep.items);
    }
}

#[test]
fn glow_becomes_white_text_shadow_or_reported_approximation() {
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed);
        let radius = r.range(1, 120) as f64;
        let size = if r.chance(0.15) { r.dec(0.2, 1.5) } else { r.range(8, 300) as f64 };
        let html = film_html(
            &format!(".glow {{ filter: drop-shadow(0 0 {radius}px rgb(255 255 255 / .85)); }}"),
            &format!(
                r#"<section><iframe id="w" class="glow" src="assets/saved/openfilm/text-1.html#t=0,2" overrides='[{{"at":"h1","text":"开业","style":{{"fontSize":"{size}px"}}}}]'></iframe></section><section><img id="p" class="glow" src="assets/p.png#t=0,2"></section>"#
            ),
        );
        let imp = import(&html);
        let clips = all_clips(&imp.project);
        let t = clips.iter().find_map(|c| match &c.source { Source::Text(t) => Some(t), _ => None }).unwrap_or_else(|| panic!("seed {seed}: 没有文字片段"));
        let sh = t.style.shadows.last().unwrap_or_else(|| panic!("seed {seed}: 文字没有阴影（发光丢了）"));
        assert_eq!((sh.color.0, sh.x, sh.y), ([255, 255, 255, 0xD9], 0.0, 0.0), "seed {seed}");
        assert!(close(sh.blur, radius / size.max(1.0), 1e-12), "seed {seed}: R={radius} size={size} blur={}", sh.blur);
        assert!(clips.iter().all(|c| c.visual.adjust.glow == 0.0 && c.visual.effects.is_empty()), "seed {seed}");
        assert!(imp.report.items.iter().any(|i| i.level == Level::近似 && i.msg == "外沿白光没带过来"), "seed {seed}: {:?}", imp.report.items);
    }
}

#[test]
fn embedded_web_pages_are_dropped_and_named_never_blank_clips() {
    let tenth = |n: i64| if n % 10 == 0 { format!("{}", n / 10) } else { format!("{}.{}", n / 10, n % 10) };
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let at10 = r.range(0, 900);
        let len10 = r.range(10, 400);
        let (src, what) = match r.range(0, 3) {
            0 => (format!("assets/page{}/p-{}.html", r.range(0, 9), r.range(0, 99)), "网页页面"),
            1 => ("sub/film.html".to_string(), "嵌套的子草稿"),
            2 => ("assets/saved/openfilm/text-9.html".to_string(), "网页页面"),
            _ => (format!("plain-{seed}.html"), "网页页面"),
        };
        let id = format!("pg{seed}");
        let html = film_html(
            "",
            &format!(
                r#"<section><iframe id="{id}" src="{src}#t=0,{}" at="{}"></iframe></section><section><img id="keep" src="a.png#t=0,2"></section>"#,
                len10 as f64 / 10.0,
                at10 as f64 / 10.0
            ),
        );
        let imp = import(&html);
        let p = &imp.project;
        let want = format!("没带过来：{what}『{id}』（第 {} 秒起，长 {} 秒）", tenth(at10), tenth(len10));
        assert!(lost(&imp.report).iter().any(|m| *m == want), "seed {seed}: 缺少「{want}」：{:?}", imp.report.items);
        let clips = all_clips(p);
        assert!(clips.iter().all(|c| c.name != id && !matches!(&c.source, Source::Template { .. } | Source::Compound { .. })), "seed {seed}: 网页页面不该变成片段：{clips:?}");
        assert!(clips.iter().any(|c| c.name == "keep"), "seed {seed}: 别的片段被一起丢了");
        assert_eq!(imp.report.clips, clips.len(), "seed {seed}: 报告里的片段数跟实际不符");
        core_accepts(p).unwrap_or_else(|e| panic!("seed {seed}: core 不认：{e}"));
    }
}

#[test]
fn make_page_with_wrong_fingerprint_is_never_swapped_for_a_template() {
    let base = tmp("make-fp");
    let mut checked = 0;
    for name in ["make/talk", "make/product", "make/car", "make/promo", "make/promo-voice"] {
        let src = fixture(name);
        let pages: Vec<String> = std::fs::read_dir(src.join("assets/云鑫/模板")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(pages.len() >= 4, "样例草稿的镜头页不够：{pages:?}");
        let clean = import_dir(&src);
        assert!(!made_sets(&clean.project).is_empty() && lost(&clean.report).is_empty(), "{name}: 原样草稿应整套换成模板片段、什么都不丢：{:?}", clean.report.items);
        for (i, page) in pages.iter().enumerate() {
            let dir = base.join(format!("{}-{i}", name.replace('/', "-")));
            copy_dir(&src, &dir);
            let file = dir.join("assets/云鑫/模板").join(page);
            let mut text = std::fs::read_to_string(&file).unwrap();
            text.push_str("\n<!-- 被改过 -->");
            std::fs::write(&file, text).unwrap();
            let label = page.rsplit_once('-').unwrap().0;
            let imp = import_dir(&dir);
            let l = lost(&imp.report);
            assert!(l.iter().any(|m| m.contains(&format!("『{label}』网页文件改过"))), "{name} / {page}：指纹对不上却没说为什么没换：{l:?}");
            assert!(l.iter().any(|m| m.starts_with(&format!("没带过来：网页页面『{label}』"))), "{name} / {page}：这一页该走“没带过来”：{l:?}");
            assert!(all_clips(&imp.project).iter().all(|c| !matches!(&c.source, Source::Template { template, .. } if template.starts_with("page:"))), "{name} / {page}：不许留空白网页片段");
            core_accepts(&imp.project).unwrap();
            checked += 1;
        }
    }
    assert!(checked >= 25, "只查了 {checked} 页");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn colour_filters_with_contrast_saturate_or_sepia_keep_css_order_in_legacy_filter() {
    const NAMES: [&str; 8] = ["brightness", "contrast", "saturate", "grayscale", "invert", "sepia", "hue-rotate", "blur"];
    let mut with_legacy = 0;
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 7);
        let toks: Vec<Tok> = (0..n).map(|_| { let k = r.range(0, 7) as usize; rand_tok(&mut r, NAMES[k]) }).collect();
        let text = toks.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
        let (v, _, rep) = look_of(&format!("filter: {text}"));
        let ctx = format!("seed {seed}: filter: {text}");
        let odd = toks.iter().any(|t| ((t.name == "contrast" || t.name == "saturate") && t.val.max(0.0) != 1.0) || (t.name == "sepia" && t.val.max(0.0) > 0.0));
        let blur = toks.iter().rev().find(|t| t.name == "blur").map_or(0.0, |t| t.val.max(0.0));
        assert_eq!(v.adjust.blur, blur, "{ctx}");
        assert!(lost(&rep).is_empty(), "{ctx}: {:?}", rep.items);
        if odd {
            with_legacy += 1;
            let want: Vec<(String, f64)> = toks.iter().filter(|t| t.name != "blur").map(|t| (t.name.to_string(), if t.name == "hue-rotate" { t.val } else { t.val.max(0.0) })).collect();
            assert_eq!(v.legacy_filter.len(), want.len(), "{ctx}: {:?}", v.legacy_filter);
            for (g, w) in v.legacy_filter.iter().zip(&want) {
                assert!(g.0 == w.0 && close(g.1, w.1, 1e-12), "{ctx}: 旧版滤镜 {g:?} 应为 {w:?}");
            }
            let a = &v.adjust;
            assert_eq!((a.brightness, a.contrast, a.saturation, a.hue, a.grayscale, a.invert), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0), "{ctx}: 颜色项不许在调节里再写一遍");
            assert!(rep.items.iter().any(|i| i.level == Level::说明 && i.msg.contains("旧版滤镜")), "{ctx}");
        } else {
            assert!(v.legacy_filter.is_empty(), "{ctx}: {:?}", v.legacy_filter);
        }
        let probe = Clip::new("c".into(), Source::Image { path: "a.png".into() }, 0, 0, 1_000_000);
        let mut c = probe;
        c.visual = v;
        let mut t = Track::new("tz".into(), TrackKind::Video);
        t.clips.push(c);
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.tracks.push(t);
        core_accepts(&p).unwrap_or_else(|e| panic!("{ctx}: core 不认旧版滤镜：{e}"));
    }
    assert!(with_legacy > 1000, "生成器没覆盖到旧版滤镜这一支：{with_legacy}");
}

fn build_symlink_world(r: &mut Rng, tag: &str) -> (PathBuf, PathBuf, Vec<PathBuf>) {
    let base = tmp(tag);
    let real_parent = base.join(format!("真的 {}", r.range(0, 9)));
    let draft_real = real_parent.join("旧 草稿");
    for f in ["assets/a.mp4", "assets/vo.wav", "assets/orig.wav", "assets/b.png", "looks/a.cube"] {
        let p = draft_real.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
    }
    let depth = r.range(0, 2);
    let mut parent = real_parent.clone();
    let mut links = Vec::new();
    for i in 0..depth {
        let l = base.join(format!("链接{i} 盘"));
        std::os::unix::fs::symlink(&parent, &l).unwrap();
        links.push(l.clone());
        parent = l;
    }
    (base, parent.join("旧 草稿"), links)
}

#[test]
fn asset_paths_always_resolve_even_when_draft_is_behind_symlinks() {
    let html = film_html(
        "",
        r#"<section><img id="p" src="assets/b.png#t=0,2" style="--of-lut: url(looks/a.cube)"></section><section><video id="v" src="assets/a.mp4#t=0,3"></video><audio id="vo" src="assets/vo.wav#t=0,3" data-yx-mode="denoise" data-yx-src="assets/orig.wav"></audio></section>"#,
    );
    let film = parse_film(&html);
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let (base, draft, links) = build_symlink_world(&mut r, &format!("link{seed}"));
        std::fs::write(draft.join("film.html"), &html).unwrap();
        let out = match r.range(0, 4) {
            0 => base.join("新/草稿"),
            1 => links.last().cloned().unwrap_or_else(|| base.clone()).join("新草稿"),
            2 => draft.clone(),
            3 => links.first().cloned().unwrap_or_else(|| draft.parent().unwrap().to_path_buf()).join("旧 草稿"),
            _ => std::fs::canonicalize(&draft).unwrap(),
        };
        let absolute = r.chance(0.3);
        let opts = Options { draft_dir: draft.clone(), out_dir: out.clone(), absolute };
        let mut probe = probe_fixed;
        let p = convert(&film, &opts, &mut probe).project;
        std::fs::create_dir_all(&out).unwrap();
        let same_dir = std::fs::canonicalize(&out).unwrap() == std::fs::canonicalize(&draft).unwrap();
        let mut found: Vec<(String, String)> = Vec::new();
        for c in all_clips(&p) {
            if let Some(path) = c.source.path() {
                let orig = match (&c.source, c.name.as_str()) {
                    (_, "vo") => "assets/orig.wav".to_string(),
                    (_, "p") => "assets/b.png".to_string(),
                    _ => "assets/a.mp4".to_string(),
                };
                found.push((path.to_string(), orig));
            }
            if let Some(l) = &c.visual.lut {
                found.push((l.clone(), "looks/a.cube".to_string()));
            }
        }
        assert_eq!(found.len(), 4, "seed {seed}: {found:?}");
        for (path, orig) in found {
            let want_rel = same_dir && !absolute;
            assert_eq!(Path::new(&path).is_absolute(), !want_rel, "seed {seed}: draft={} out={} absolute={absolute} path={path}", draft.display(), out.display());
            let got = std::fs::canonicalize(out.join(&path)).unwrap_or_else(|e| panic!("seed {seed}: draft={} out={} 里的 {path} 找不到：{e}", draft.display(), out.display()));
            assert_eq!(got, std::fs::canonicalize(draft.join(&orig)).unwrap(), "seed {seed}: {path} 指到了别的文件");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}

fn import_cue_style(tag: &str, decls: &[String]) -> Imported {
    let dir = tmp(tag);
    let css_text = decls.join("; ");
    std::fs::write(dir.join("c.vtt"), format!("WEBVTT\n\nSTYLE\n::cue {{ {css_text} }}\n\nc1\n00:00:00.000 --> 00:00:02.000\n字\n")).unwrap();
    let film = parse_film(&film_html("", r#"<section><track kind="captions" src="c.vtt"></section>"#));
    let opts = Options { draft_dir: dir.clone(), out_dir: dir.clone(), ..Default::default() };
    let mut probe = probe_fixed;
    let imp = convert(&film, &opts, &mut probe);
    let _ = std::fs::remove_dir_all(&dir);
    imp
}

fn cue_text_style(imp: &Imported) -> TextStyle {
    imp.project.tracks.iter().find_map(|t| t.caption_style.as_ref()).expect("字幕轨没导进来").text.clone()
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[test]
fn caption_lengths_convert_the_same_in_every_writing_order() {
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed);
        let (size_txt, size) = match r.range(0, 3) {
            0 => {
                let n = r.range(12, 120) as f64;
                (format!("{n}px"), n)
            }
            1 => {
                let n = r.dec(3.0, 9.0);
                (format!("{n}vw"), n * 1080.0 / 100.0)
            }
            2 => {
                let n = r.dec(3.0, 9.0);
                (format!("{n}cqmin"), n * 1080.0 / 100.0)
            }
            _ => {
                let n = r.dec(3.0, 9.0);
                (format!("{n}cqw"), n * 1080.0 / 100.0)
            }
        };
        let colour = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
        let (ls_txt, ls) = if r.chance(0.5) {
            let x = r.dec(-5.0, 20.0);
            (format!("{x}px"), x / size)
        } else {
            let y = r.dec(-0.2, 0.5);
            (format!("{y}em"), y)
        };
        let (lh_txt, lh) = match r.range(0, 3) {
            0 => {
                let n = r.dec(0.8, 3.0);
                (format!("{n}"), n)
            }
            1 => {
                let p = r.range(80, 300) as f64;
                (format!("{p}%"), p / 100.0)
            }
            2 => {
                let x = r.range(10, 200) as f64;
                (format!("{x}px"), x / size)
            }
            _ => {
                let y = r.dec(0.8, 3.0);
                (format!("{y}em"), y)
            }
        };
        let w = r.range(1, 12) as f64;
        let stroke_colour = r.chance(0.5).then(|| [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8]);
        let mut shadows = Vec::new();
        let mut shadow_txt = Vec::new();
        for _ in 0..r.range(1, 2) {
            let (a, b, c) = (r.range(-10, 10) as f64, r.range(-10, 10) as f64, r.range(0, 20) as f64);
            let col = r.chance(0.6).then(|| [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8]);
            shadow_txt.push(format!("{a}px {b}px {c}px{}", col.map_or(String::new(), |c| format!(" {}", hex(c)))));
            shadows.push((a / size, b / size, c / size, col.unwrap_or(colour)));
        }
        let shorthand = r.chance(0.3);
        let mut decls: Vec<String> = vec![format!("color: {}", hex(colour)), format!("letter-spacing: {ls_txt}"), format!("-webkit-text-stroke: {w}px{}", stroke_colour.map_or(String::new(), |c| format!(" {}", hex(c)))), format!("text-shadow: {}", shadow_txt.join(", "))];
        if shorthand {
            decls.push(format!("font: 700 {size_txt}/{lh_txt} \"PingFang SC\", sans-serif"));
        } else {
            decls.push(format!("font-size: {size_txt}"));
            decls.push(format!("line-height: {lh_txt}"));
        }
        if r.chance(0.5) {
            decls.push("paint-order: stroke fill".to_string());
        }
        let canonical = import_cue_style(&format!("cue-a{seed}"), &decls);
        r.shuffle(&mut decls);
        let imp = import_cue_style(&format!("cue-b{seed}"), &decls);
        let t = cue_text_style(&imp);
        let ctx = format!("seed {seed}: {}", decls.join("; "));
        assert!(close(t.size, size, 1e-9), "{ctx}: 字号 {} 应为 {size}", t.size);
        assert!(close(t.letter_spacing, ls, 1e-9), "{ctx}: 字距 {} 应为 {ls}", t.letter_spacing);
        assert!(close(t.line_height, lh, 1e-9), "{ctx}: 行高 {} 应为 {lh}", t.line_height);
        assert_eq!(t.strokes.len(), 1, "{ctx}");
        assert_eq!(t.strokes[0].color.0, {
            let c = stroke_colour.unwrap_or(colour);
            [c[0], c[1], c[2], 255]
        }, "{ctx}");
        assert!(close(t.strokes[0].width, w / 2.0 / size, 1e-9), "{ctx}: 描边 {} 应为 {}", t.strokes[0].width, w / 2.0 / size);
        assert_eq!(t.shadows.len(), shadows.len(), "{ctx}: {:?}", t.shadows);
        for (g, (x, y, b, c)) in t.shadows.iter().zip(&shadows) {
            assert!(close(g.x, *x, 1e-9) && close(g.y, *y, 1e-9) && close(g.blur, *b, 1e-9), "{ctx}: 阴影 {g:?} 应为 ({x},{y},{b})");
            assert_eq!(g.color.0, [c[0], c[1], c[2], 255], "{ctx}");
        }
        assert_eq!(format!("{:?}", cue_text_style(&canonical)), format!("{t:?}"), "{ctx}: 书写顺序影响了结果");
        assert!(lost(&imp.report).is_empty(), "{ctx}: {:?}", imp.report.items);
    }
}

#[test]
fn caption_lengths_that_cannot_be_converted_are_reported_and_not_applied() {
    let bad_units = ["1rem", "2ch", "3vmin", "4vmax", "calc(1px + 2px)"];
    let def = CaptionStyle::default().text;
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let bad = *r.pick(&bad_units);
        let which = r.range(0, 3);
        let (decl, needle) = match which {
            0 => (format!("letter-spacing: {bad}"), format!("字幕字间距 {bad} 换算不了")),
            1 => (format!("line-height: {bad}"), format!("字幕行高 {bad} 换算不了")),
            2 => (format!("-webkit-text-stroke: {bad} #ff0000"), format!("字幕描边 {bad} #ff0000 换算不了")),
            _ => (format!("text-shadow: {bad} 2px 3px #000"), format!("字幕阴影 {bad} 2px 3px #000 换算不了")),
        };
        let mut decls = vec![decl, "font-size: 40px".to_string(), "color: #ffffff".to_string()];
        r.shuffle(&mut decls);
        let imp = import_cue_style(&format!("cue-bad{seed}"), &decls);
        let t = cue_text_style(&imp);
        let ctx = format!("seed {seed}: {}", decls.join("; "));
        assert!(lost(&imp.report).iter().any(|m| m.contains(&needle)), "{ctx}: 报告里没点名「{needle}」：{:?}", imp.report.items);
        assert_eq!(t.size, 40.0, "{ctx}");
        match which {
            0 => assert_eq!(t.letter_spacing, def.letter_spacing, "{ctx}"),
            1 => assert_eq!(t.line_height, def.line_height, "{ctx}"),
            2 => assert!(t.strokes.is_empty(), "{ctx}: {:?}", t.strokes),
            _ => assert!(t.shadows.is_empty(), "{ctx}: {:?}", t.shadows),
        }
    }
}

#[test]
fn caption_font_size_in_relative_units_is_reported_and_keeps_default() {
    let def = CaptionStyle::default().text;
    for seed in 1..=100u64 {
        let mut r = Rng::new(seed);
        let v = format!("{}{}", r.dec(0.5, 5.0), r.pick(&["em", "%", "rem", "ex"]));
        let imp = import_cue_style(&format!("cue-fs{seed}"), &[format!("font-size: {v}"), "letter-spacing: 1px".to_string()]);
        let t = cue_text_style(&imp);
        assert!(lost(&imp.report).iter().any(|m| m.contains(&format!("字幕字号 {v} 换算不了"))), "seed {seed}: {v}: {:?}", imp.report.items);
        assert_eq!(t.size, def.size, "seed {seed}: {v}");
        assert!(close(t.letter_spacing, 1.0 / def.size, 1e-9), "seed {seed}: 字号没换成就按默认字号折：{}", t.letter_spacing);
    }
}

const SOUP_SHEET: &str = "@keyframes k1 { from { opacity: 0 } to { opacity: 1 } } @keyframes k2 { 0% { scale: 1 } 50% { scale: 1.4; translate: 20px -10px } 100% { scale: 0; rotate: 45deg } } @keyframes k3 { from { --fx-blur: 0px } to { --fx-blur: 12px; --fx-hue: 720deg; --fx-brightness: 3 } } @keyframes k4 { from { translate: 0 0 } to { translate: 10vw 5vh } } @keyframes k5 { 30% { opacity: .5; animation-timing-function: ease-out } 80% { opacity: 2 } } @keyframes k6 { from { scale: -1 1 } to { scale: 2 } } .a { opacity: .8; filter: brightness(1.2) } #x3 { left: 10px; top: 20px } video { object-fit: cover }";

fn soup_style(r: &mut Rng, wild: bool) -> Vec<String> {
    let len_unit = |r: &mut Rng| match r.range(0, 5) {
        0 => format!("{}px", r.range(-300, 2400)),
        1 => format!("{}vw", r.range(-20, 150)),
        2 => format!("{}vh", r.range(-20, 150)),
        3 => format!("{}%", r.range(0, 100)),
        4 => "0".to_string(),
        _ => format!("{}px", r.dec(0.0, 900.0)),
    };
    let size_unit = |r: &mut Rng, wild: bool| match (wild, r.range(0, 3)) {
        (true, _) => len_unit(r),
        (_, 0) => format!("{}px", r.range(100, 2400)),
        (_, 1) => format!("{}vw", r.range(10, 150)),
        (_, 2) => format!("{}vh", r.range(10, 150)),
        _ => format!("{}px", r.dec(100.0, 900.0)),
    };
    let mut d: Vec<String> = Vec::new();
    for _ in 0..r.range(0, 7) {
        let one = match r.range(0, 19) {
            0 => format!("left: {}", len_unit(r)),
            1 => format!("top: {}", len_unit(r)),
            2 => format!("width: {}", size_unit(r, wild)),
            3 => format!("height: {}", size_unit(r, wild)),
            4 => format!("rotate: {}deg", r.range(-400, 400)),
            5 => format!("object-fit: {}", r.pick(&["cover", "contain", "fill", "none", "scale-down", "bogus"])),
            6 => format!("object-position: {}", r.pick(&["left top", "50% 20%", "right", "bottom", "100% 100%", "center", "10% 90%"])),
            7 => format!("opacity: {}", r.pick(&["0", ".5", "1", "1.5", "-0.3", "40%", "abc"])),
            8 => format!("mix-blend-mode: {}", r.pick(&["screen", "multiply", "plus-lighter", "hue", "weird"])),
            9 => format!("border-radius: {}", r.pick(&["8px", "50%", "0", "9999px", "10px 20px", "2rem"])),
            10 => format!("clip-path: {}", if wild { r.pick(&["inset(10% 5%)", "inset(60% 0 60% 0)", "inset(0 0 0 0 0)", "inset(10px 20px 30px 40px round 8px)", "circle(40% at 50% 50%)", "ellipse(30% 20% at 10% 10%)", "polygon(0 0, 1px 1px)", "inset(55% 55%)", "none"]) } else { r.pick(&["inset(10% 5%)", "inset(0 0 0 0 0)", "inset(10px 20px 30px 40px round 8px)", "circle(40% at 50% 50%)", "ellipse(30% 20% at 10% 10%)", "polygon(0 0, 1px 1px)", "none"]) }),
            11 => format!("filter: {}", r.pick(&["brightness(1.3) blur(4px)", "contrast(1.4) sepia(.5)", "hue-rotate(90deg) saturate(2)", "grayscale(1) invert(.5)", "drop-shadow(0 0 8px #fff)", "blur(3px) hue-rotate(-200deg)", "none", "saturate(abc)"])),
            12 => format!("animation: {}", r.pick(&["k1 1s ease both", "k2 2s linear 0.5s forwards", "k3 3s ease-in-out both", "k4 1s ease-out", "k5 4s linear reverse both", "k2 1s linear calc(var(--clip-length) - 0.6s) both", "k1 1s linear 2s infinite", "k6 1s steps(1, end) both", "k2 1s linear calc(var(--clip-length) - 9s) both", "nope 1s", "k1 1s k4 2s 1s"])),
            13 => format!("--of-lut: {}", r.pick(&["url(looks/a.cube)", "url(\"looks/b.cube\") url(c.cube)", "url(x.ctf)"])),
            14 => format!("--of-cutout: 1; --of-cutout-mode: {}; --of-cutout-key-tolerance: {}; --of-cutout-key-softness: {}; --of-cutout-despill: {}", r.range(0, 4), r.dec(-0.5, 2.0), r.dec(-0.5, 2.0), r.dec(-0.5, 2.0)),
            15 => format!("--of-beauty-smooth: {}; --of-beauty-slim: {}; --of-beauty-warm: {}; --of-beauty-chin: {}; --of-beauty-lip: {}; --of-beauty-lip-color: {}", r.dec(-0.5, 2.0), r.dec(-0.5, 2.0), r.dec(-2.0, 2.0), r.dec(-2.0, 2.0), r.dec(-0.5, 2.0), r.pick(&["#ff0066", "red", "bogus", "rgb(1,2,3)"])),
            16 => format!("--of-vision-bypass: {}", r.pick(&["0", "1"])),
            17 => format!("{}: 1", r.pick(&["transform", "position", "margin", "z-index"])),
            18 => format!("--of-cutout: {}", r.pick(&["0", "1"])),
            _ => format!("will-change: {}", r.pick(&["opacity", "transform"])),
        };
        d.push(one);
    }
    if !wild && d.iter().any(|x| x.starts_with("clip-path: inset")) {
        d.push("object-fit: fill".to_string());
    }
    d
}

#[derive(Clone)]
struct Spec {
    kind: &'static str,
    attrs: Vec<String>,
    style: Vec<String>,
}

impl Spec {
    fn html(&self) -> String {
        let st = if self.style.is_empty() { String::new() } else { format!(r#" style="{}""#, self.style.join("; ")) };
        format!("<{} {}{st}></{}>", self.kind, self.attrs.join(" "), self.kind)
    }
}

fn soup_clip(r: &mut Rng, n: usize, wild: bool) -> Spec {
    let kind = *r.pick(&["video", "video", "img", "audio", "iframe"]);
    let (a, b) = if wild {
        (*r.pick(&[0.0, 0.0, 1.0, 2.5, 10.0, 70.0, -1.0]), *r.pick(&[1.0, 3.0, 5.0, 12.5, 59.0, 80.0, 0.0, -2.0]))
    } else {
        (*r.pick(&[0.0, 0.0, 1.0, 2.5, 10.0, 30.0]), *r.pick(&[31.0, 33.0, 35.0, 50.0, 59.0, 60.0]))
    };
    let frag = match r.range(0, 5) {
        0 => String::new(),
        1 => format!("#t={a}"),
        _ => format!("#t={a},{b}"),
    };
    let ext = match kind {
        "video" => "mp4",
        "img" => "png",
        "audio" => "wav",
        _ => "html",
    };
    let src = if kind == "iframe" && r.chance(0.4) { format!("assets/saved/openfilm/text-{n}.html") } else { format!("assets/f{n}.{ext}") };
    let mut attrs = vec![format!(r#"id="x{n}""#), format!(r#"src="{src}{frag}""#)];
    if r.chance(0.8) {
        let at = if wild { *r.pick(&["0", "0", "1.5", "3", "7.25", "-1", "20", "abc"]) } else { *r.pick(&["0", "0", "1.5", "3", "7.25", "20"]) };
        attrs.push(format!(r#"at="{at}""#));
    }
    if r.chance(0.5) {
        let sp = if wild { *r.pick(&["1", "2", "0.5", "0", "-2", "500", "0.01", "3.3", "x"]) } else { *r.pick(&["1", "2", "0.5", "3.3", "4", "0.25"]) };
        attrs.push(format!(r#"speed="{sp}""#));
    }
    if r.chance(0.5) {
        attrs.push(format!(r#"volume="{}""#, r.pick(&["1", "0.5", "0", "-1", "50", "10", "abc"])));
    }
    for (name, p) in [("muted", 0.1), ("reverse", 0.15), ("disabled", 0.1)] {
        if r.chance(p) {
            attrs.push(name.to_string());
        }
    }
    if r.chance(0.3) {
        attrs.push(format!(r#"data-link="g{}""#, r.range(0, 2)));
    }
    if r.chance(0.2) {
        attrs.push(r#"data-yx-beats="0.5,1,2.5,3,200,-4""#.to_string());
    }
    if r.chance(0.4) {
        attrs.push(format!(r#"class="{}""#, r.pick(&["a", "a b", "zz"])));
    }
    let mut ov: Vec<String> = Vec::new();
    if r.chance(0.3) {
        ov.push(format!(r#"{{"fade":[{},{}]}}"#, r.pick(&["0", "0.5", "2", "100"]), r.pick(&["0", "0.7", "3", "100"])));
    }
    if r.chance(0.3) {
        let pts: Vec<String> = (0..r.range(1, 4)).map(|_| format!("[{},{}{}]", r.pick(&["0", "1", "1.5", "2", "30", "-1"]), r.pick(&["0", "0.5", "1", "3", "20"]), r.pick(&["", ",\"ease-in\"", ",\"ease-out\""]))).collect();
        ov.push(format!(r#"{{"volume":[{}]}}"#, pts.join(",")));
    }
    if kind == "iframe" && r.chance(0.5) {
        ov.push(format!(r#"{{"at":"h1","text":"字{n}","style":{{"fontSize":"{}px","color":"{}"}}}}"#, r.range(10, 200), r.pick(&["#fff", "red", "nope"])));
    }
    if !ov.is_empty() {
        attrs.push(format!(r#"overrides='[{}]'"#, ov.join(",")));
    }
    Spec { kind, attrs, style: soup_style(r, wild) }
}

fn soup_specs(r: &mut Rng, wild: bool) -> Vec<(String, Vec<Spec>)> {
    let mut n = 0;
    (0..r.range(1, 4))
        .map(|_| {
            let flags = format!("{}{}{}", if r.chance(0.1) { " hidden" } else { "" }, if r.chance(0.1) { " muted" } else { "" }, if r.chance(0.1) { " locked" } else { "" });
            let clips = (0..r.range(0, 5)).map(|_| { n += 1; soup_clip(r, n, wild) }).collect();
            (flags, clips)
        })
        .collect()
}

fn soup_render(specs: &[(String, Vec<Spec>)]) -> String {
    let body: String = specs.iter().map(|(f, cs)| format!("<section{f}>{}</section>", cs.iter().map(Spec::html).collect::<String>())).collect();
    film_html(SOUP_SHEET, &body)
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn visible_rect(v: &Visual, crop: &Crop, media: (f64, f64)) -> Rect {
    let c = (STAGE.0 / media.0).min(STAGE.1 / media.1);
    let (w, h) = (media.0 * c * v.transform.scale_x, media.1 * c * v.transform.scale_y);
    let (cx, cy) = (STAGE.0 / 2.0 + v.transform.x, STAGE.1 / 2.0 + v.transform.y);
    Rect { x0: cx - w / 2.0 + crop.left * w, x1: cx + w / 2.0 - crop.right * w, y0: cy - h / 2.0 + crop.top * h, y1: cy + h / 2.0 - crop.bottom * h }
}

fn rect_close(a: Rect, b: Rect, what: &str) {
    for (n, x, y) in [("左", a.x0, b.x0), ("上", a.y0, b.y0), ("右", a.x1, b.x1), ("下", a.y1, b.y1)] {
        assert!(close(x, y, 1e-9), "{what}: {n}边 {x} 应为 {y}");
    }
}

struct Boxy {
    left: f64,
    top: f64,
    w: f64,
    h: f64,
    media: (f64, f64),
}

fn rand_box(r: &mut Rng) -> Boxy {
    Boxy { left: r.range(-400, 1200) as f64, top: r.range(-400, 2000) as f64, w: r.range(20, 1500) as f64, h: r.range(20, 2500) as f64, media: (r.range(100, 4000) as f64, r.range(100, 4000) as f64) }
}

fn box_css(b: &Boxy, fit: &str, extra: &str) -> String {
    format!("left: {}px; top: {}px; width: {}px; height: {}px; object-fit: {fit}; {extra}", b.left, b.top, b.w, b.h)
}

fn look_with_media(css_text: &str, media: (f64, f64)) -> (Visual, Crop, Report) {
    let decls = css::parse_decls(css_text);
    let mut rep = Report::default();
    let placed = style::placement(&decls, STAGE, Some(media), false, "t", &mut rep);
    let (v, c) = style::look(&decls, &placed, STAGE, "t", &mut rep);
    (v, c, rep)
}

#[test]
fn placed_picture_covers_exactly_the_css_box_for_fill_and_cover_and_fits_inside_it_for_contain() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let b = rand_box(&mut r);
        let fit = *r.pick(&["fill", "cover", "contain"]);
        let (pos, px, py) = *r.pick(&[
            ("", 0.5, 0.5), ("object-position: left top", 0.0, 0.0), ("object-position: 100% 100%", 1.0, 1.0),
            ("object-position: 20% 80%", 0.2, 0.8), ("object-position: right", 1.0, 0.5), ("object-position: bottom", 0.5, 1.0),
        ]);
        let (v, crop, rep) = look_with_media(&box_css(&b, fit, pos), b.media);
        let got = visible_rect(&v, &crop, b.media);
        let ctx = format!("seed {seed}: {} media={:?}", box_css(&b, fit, pos), b.media);
        let boxr = Rect { x0: b.left, y0: b.top, x1: b.left + b.w, y1: b.top + b.h };
        match fit {
            "contain" => {
                let k = (b.w / b.media.0).min(b.h / b.media.1);
                let (pw, ph) = (b.media.0 * k, b.media.1 * k);
                let (x0, y0) = (b.left + (b.w - pw) * px, b.top + (b.h - ph) * py);
                rect_close(got, Rect { x0, x1: x0 + pw, y0, y1: y0 + ph }, &ctx);
            }
            _ => rect_close(got, boxr, &ctx),
        }
        assert!(v.transform.scale_x > 0.0 && v.transform.scale_y > 0.0, "{ctx}");
        assert!((0.0..1.0).contains(&crop.left) && (0.0..1.0).contains(&crop.right) && (0.0..1.0).contains(&crop.top) && (0.0..1.0).contains(&crop.bottom), "{ctx}: {crop:?}");
        assert!(crop.left + crop.right < 1.0 && crop.top + crop.bottom < 1.0, "{ctx}");
        assert!(lost(&rep).is_empty(), "{ctx}: {:?}", rep.items);
    }
}

fn check_inset_matches_css(fit: &str) {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let b = rand_box(&mut r);
        let (t, rt, bt, l) = (r.range(0, 40), r.range(0, 40), r.range(0, 40), r.range(0, 40));
        let extra = format!("clip-path: inset({t}% {rt}% {bt}% {l}%)");
        let (v, crop, _) = look_with_media(&box_css(&b, fit, &extra), b.media);
        let got = visible_rect(&v, &crop, b.media);
        let clip = Rect { x0: b.left + b.w * l as f64 / 100.0, y0: b.top + b.h * t as f64 / 100.0, x1: b.left + b.w * (1.0 - rt as f64 / 100.0), y1: b.top + b.h * (1.0 - bt as f64 / 100.0) };
        let want = if fit == "contain" {
            let k = (b.w / b.media.0).min(b.h / b.media.1);
            let (pw, ph) = (b.media.0 * k, b.media.1 * k);
            let (cx, cy) = (b.left + b.w / 2.0, b.top + b.h / 2.0);
            Rect { x0: clip.x0.max(cx - pw / 2.0), y0: clip.y0.max(cy - ph / 2.0), x1: clip.x1.min(cx + pw / 2.0), y1: clip.y1.min(cy + ph / 2.0) }
        } else {
            clip
        };
        rect_close(got, want, &format!("seed {seed}: {} media={:?}", box_css(&b, fit, &extra), b.media));
    }
}

#[test]
fn clip_path_inset_cuts_the_same_part_of_the_box_as_css_when_picture_fills_box() {
    check_inset_matches_css("fill");
}

#[test]
fn clip_path_inset_cuts_the_same_part_of_the_box_as_css_with_cover() {
    check_inset_matches_css("cover");
}

#[test]
fn clip_path_inset_cuts_the_same_part_of_the_box_as_css_with_contain() {
    check_inset_matches_css("contain");
}

#[test]
fn contain_inset_uses_the_padding_on_each_side_of_the_positioned_image() {
    for (pos, vertical, horizontal, lo, hi) in [
        ("left top", "25% 0 0 0", "0 0 0 25%", 25.0, 50.0),
        ("right bottom", "0 0 25% 0", "0 25% 0 0", 50.0, 75.0),
        ("center", "25% 0", "0 25%", 25.0, 75.0),
        ("20% 20%", "25% 0", "0 25%", 25.0, 60.0),
    ] {
        for (media, inset, want) in [
            ((100.0, 50.0), vertical, Rect { x0: 0.0, y0: lo, x1: 100.0, y1: hi }),
            ((50.0, 100.0), horizontal, Rect { x0: lo, y0: 0.0, x1: hi, y1: 100.0 }),
        ] {
            let css = format!("left: 0; top: 0; width: 100px; height: 100px; object-fit: contain; object-position: {pos}; clip-path: inset({inset})");
            let (v, crop, _) = look_with_media(&css, media);
            rect_close(visible_rect(&v, &crop, media), want, &css);
        }
    }
}

#[test]
fn inset_in_pixels_cuts_each_side_by_the_requested_distance() {
    for fit in ["fill", "cover"] {
        let (v, crop, _) = look_of(&format!("left: 0; top: 0; width: 400px; height: 200px; object-fit: {fit}; object-position: left top; clip-path: inset(10px)"));
        rect_close(visible_rect(&v, &crop, MEDIA), Rect { x0: 10.0, y0: 10.0, x1: 390.0, y1: 190.0 }, fit);
    }
}

fn ids_of(p: &Project) -> Vec<String> {
    let mut v: Vec<String> = p.tracks.iter().map(|t| t.id.0.clone()).collect();
    v.extend(all_clips(p).iter().map(|c| c.id.0.clone()));
    v.extend(p.markers.iter().map(|m| m.id.0.clone()));
    v.extend(all_clips(p).iter().filter_map(|c| c.link.as_ref().map(|l| l.0.clone())));
    v
}

#[test]
fn imported_drafts_are_valid_stable_and_nothing_vanishes_silently() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let specs = soup_specs(&mut r, false);
        let html = soup_render(&specs);
        let imp = import(&html);
        let p = &imp.project;
        let ctx = format!("seed {seed}");
        core_accepts(p).unwrap_or_else(|e| panic!("{ctx}: core 不认：{e}\n{html}"));
        let clips = all_clips(p);
        assert_eq!(imp.report.clips, clips.len(), "{ctx}: 报告里的片段数");
        assert_eq!(imp.report.tracks, p.tracks.len(), "{ctx}: 报告里的轨道数");
        let film_n: usize = specs.iter().map(|s| s.1.len()).sum();
        let dropped = imp.report.items.iter().filter(|i| i.level == Level::丢失 && (i.msg.contains("没导入") || i.msg.contains("没带过来：网页") || i.msg.contains("没带过来：嵌套"))).count();
        assert!(clips.len() <= film_n && film_n - clips.len() <= dropped, "{ctx}: 旧草稿 {film_n} 个片段，导进来 {}，报告里只交代了 {dropped} 个没导入的：{:?}", clips.len(), imp.report.items);
        assert_eq!(p.tracks.iter().filter(|t| t.main).count(), 1, "{ctx}: 必须正好一条主轨");
        let ids = ids_of(p);
        let mut own: Vec<&String> = p.tracks.iter().map(|t| &t.id.0).chain(clips.iter().map(|c| &c.id.0)).chain(p.markers.iter().map(|m| &m.id.0)).collect();
        own.sort();
        let n = own.len();
        own.dedup();
        assert_eq!(own.len(), n, "{ctx}: id 重复：{ids:?}");
        let top = ids.iter().filter_map(|i| i[1..].parse::<u64>().ok()).max().unwrap_or(0);
        assert!(p.next_id >= top, "{ctx}: next_id {} 比现有最大序号 {top} 小，新建东西会撞 id", p.next_id);
        let again = import(&html);
        assert_eq!(again.project.to_json(), p.to_json(), "{ctx}: 同一份旧草稿迁两遍结果不一样");
        assert_eq!(again.report.to_text("x"), imp.report.to_text("x"), "{ctx}: 两遍的报告不一样");
        let back = Project::from_json(&p.to_json()).unwrap();
        assert_eq!((back.tracks.len(), back.markers.len(), back.next_id), (p.tracks.len(), p.markers.len(), p.next_id), "{ctx}: 写出再读回，结构变了");
        for c in &clips {
            if let Source::Video { .. } | Source::Audio { .. } = c.source {
                if let Speed::Constant(s) = c.speed {
                    assert!((0.1..=100.0).contains(&s), "{ctx}: 倍速 {s}");
                }
            }
            assert!((0.0..=10.0).contains(&c.audio.volume), "{ctx}: 音量 {}", c.audio.volume);
        }
    }
}

#[test]
fn out_point_past_the_probed_media_length_still_gives_a_loadable_draft() {
    for seed in 1..=200u64 {
        let mut r = Rng::new(seed);
        let over = r.dec(0.001, 0.5);
        let out = 60.0 + over;
        let html = film_html("", &format!(r#"<section><video id="v" src="assets/a.mp4#t=0,{out}"></video></section>"#));
        let imp = import(&html);
        core_accepts(&imp.project).unwrap_or_else(|e| panic!("seed {seed}: 出点 {out} 超出素材长度 60 秒 {over} 秒：{e}；报告：{:?}", imp.report.items));
        assert_eq!(all_clips(&imp.project)[0].src_out, secs(60.0));
        if out > 60.0 {
            assert!(imp.report.items.iter().any(|i| i.level == Level::近似 && i.msg.contains("出点")));
        }
    }
}

#[test]
fn clipped_range_drives_beat_timing_and_fully_outside_ranges_are_reported() {
    let html = film_html("", r#"<section><video id="v" src="assets/a.mp4#t=58,62" speed="2" reverse data-yx-beats="58,59.5,60,61"></video><audio id="a" src="assets/a.wav#t=60,62"></audio></section>"#);
    let imp = import(&html);
    core_accepts(&imp.project).unwrap();
    let clips = all_clips(&imp.project);
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].len(), secs(1.0));
    let mut marks: Vec<_> = imp.project.markers.iter().map(|m| m.at).collect();
    marks.sort();
    assert_eq!(marks, [0, secs(0.25), secs(1.0)]);
    assert!(imp.report.items.iter().any(|i| i.level == Level::丢失 && i.who.contains("「a」") && i.msg.contains("没导入")));
}

#[test]
fn zero_sized_box_does_not_give_an_unloadable_draft() {
    let cases = ["width: 0", "height: 0", "width: 0; border-radius: 50%", "width: 0px; height: 300px", "height: 0; width: 140px"];
    for (i, st) in cases.iter().enumerate() {
        for tag in ["video", "img"] {
            let src = if tag == "video" { "assets/a.mp4#t=0,5" } else { "assets/a.png#t=0,5" };
            let imp = import(&film_html("", &format!(r#"<section><{tag} id="v" src="{src}" style="{st}"></{tag}></section>"#)));
            core_accepts(&imp.project).unwrap_or_else(|e| panic!("case {i} {tag} {st}：{e}；报告：{:?}", imp.report.items));
            assert_eq!(all_clips(&imp.project)[0].visual.opacity, 0.0);
        }
    }
}

#[test]
fn empty_boxes_and_empty_crops_stay_invisible_through_animations_and_keep_audio() {
    for st in ["width: 0", "clip-path: inset(55%)"] {
        let imp = import(&film_html(SOUP_SHEET, &format!(r#"<section><video id="v" src="assets/a.mp4#t=0,5" style="{st}; animation: k1 2s linear"></video></section>"#)));
        core_accepts(&imp.project).unwrap();
        let c = all_clips(&imp.project)[0];
        assert_eq!(c.visual.opacity, 0.0);
        assert!(!c.disabled && !c.audio.muted && c.audio.volume > 0.0);
        assert!(c.keyframes[&Prop::Opacity].iter().all(|k| k.value == 0.0));
    }
}

#[test]
fn valid_inset_on_a_cover_picture_never_makes_core_reject_the_draft() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let b = rand_box(&mut r);
        let (l, rt) = (r.range(0, 45), r.range(0, 45));
        let extra = format!("clip-path: inset(0 {rt}% 0 {l}%)");
        let css_text = box_css(&b, "cover", &extra);
        let html = film_html("", &format!(r#"<section><img id="v" src="assets/a.png#t=0,5" style="{css_text}"></section>"#));
        let imp = import_with_media(&html, b.media);
        core_accepts(&imp.project).unwrap_or_else(|e| panic!("seed {seed}: {css_text} media={:?}：{e}", b.media));
    }
}

fn import_with_media(html: &str, media: (f64, f64)) -> Imported {
    let film = parse_film(html);
    let dir = Path::new("/yx-no-such-draft-dir");
    let opts = Options { draft_dir: dir.to_path_buf(), out_dir: dir.to_path_buf(), ..Default::default() };
    let mut probe = move |_: &Path| Some(MediaInfo { duration: Some(60.0), size: Some(media) });
    convert(&film, &opts, &mut probe)
}

fn clip_html(tag: &str, src: &str, at: f64, speed: Option<f64>, volume: Option<f64>, muted: bool) -> String {
    let mut a = format!(r#"id="c" src="{src}" at="{at}""#);
    if let Some(s) = speed {
        a.push_str(&format!(r#" speed="{s}""#));
    }
    if let Some(v) = volume {
        a.push_str(&format!(r#" volume="{v}""#));
    }
    if muted {
        a.push_str(" muted");
    }
    format!("<{tag} {a}></{tag}>")
}

#[test]
fn speed_volume_and_in_out_convert_to_exact_clip_timing() {
    let speeds = [0.05, 0.1, 0.25, 0.5, 1.0, 1.5, 2.0, 3.3, 8.0, 50.0, 100.0, 250.0];
    let volumes = [0.0, 0.3, 1.0, 2.5, 10.0, 12.0, 400.0];
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let kind = *r.pick(&["video", "audio", "img"]);
        let a = r.dec(0.0, 20.0);
        let b = a + r.dec(0.05, 30.0);
        let at = r.dec(0.0, 50.0);
        let speed = r.chance(0.7).then(|| *r.pick(&speeds));
        let volume = r.chance(0.6).then(|| *r.pick(&volumes));
        let muted = r.chance(0.15);
        let (ext, frag) = match kind {
            "video" => ("mp4", format!("#t={a},{b}")),
            "audio" => ("wav", format!("#t={a},{b}")),
            _ => ("png", format!("#t=0,{b}")),
        };
        let html = film_html("", &format!("<section>{}</section>", clip_html(kind, &format!("assets/m.{ext}{frag}"), at, speed, volume, muted)));
        let imp = import(&html);
        let p = &imp.project;
        let clips = all_clips(p);
        let ctx = format!("seed {seed}: {kind} t={a},{b} at={at} speed={speed:?} volume={volume:?} muted={muted}");
        assert_eq!(clips.len(), 1, "{ctx}: {:?}", imp.report.items);
        let c = clips[0];
        let want_speed = if kind == "img" { 1.0 } else { speed.unwrap_or(1.0).clamp(0.1, 100.0) };
        if want_speed == 1.0 {
            assert_eq!(c.speed, Speed::default(), "{ctx}");
        } else {
            assert_eq!(c.speed, Speed::Constant(want_speed), "{ctx}");
        }
        let (want_in, want_out) = if kind == "img" { (0, secs(b)) } else { (secs(a), secs(b)) };
        assert_eq!((c.src_in, c.src_out), (want_in, want_out), "{ctx}");
        assert_eq!(c.start, secs(at), "{ctx}");
        let want_len = (b - if kind == "img" { 0.0 } else { a }) / want_speed;
        assert!((c.len() - secs(want_len)).abs() <= 3, "{ctx}: 长度 {} 应为 {}", c.len(), secs(want_len));
        let want_vol = if muted { 0.0 } else { volume.unwrap_or(1.0).clamp(0.0, 10.0) };
        assert_eq!(c.audio.volume, want_vol, "{ctx}");
        let clamped = kind != "img" && speed.is_some_and(|s| !(0.1..=100.0).contains(&s));
        let said = imp.report.items.iter().any(|i| i.level == Level::近似 && i.msg.contains("倍速"));
        assert_eq!(said, clamped, "{ctx}: 倍速被改了要说，没改不能乱说：{:?}", imp.report.items);
        core_accepts(p).unwrap_or_else(|e| panic!("{ctx}: core 不认：{e}"));
    }
}

#[test]
fn volume_points_become_sorted_unique_volume_keyframes_scaled_by_clip_volume() {
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 6);
        let mut times: Vec<i64> = (0..n).map(|_| r.range(0, 5000)).collect();
        times.sort();
        times.dedup();
        let base = *r.pick(&[1.0, 0.5, 2.0, 0.0, 10.0]);
        let mut pts: Vec<(f64, f64, &str)> = times.iter().map(|t| (*t as f64 / 100.0, r.dec(0.0, 8.0), *r.pick(&["", "ease-in", "ease-out", "ease-in-out", "bounce"]))).collect();
        r.shuffle(&mut pts);
        let pts_json: Vec<String> = pts.iter().map(|(t, v, e)| if e.is_empty() { format!("[{t},{v}]") } else { format!("[{t},{v},\"{e}\"]") }).collect();
        let html = film_html("", &format!(r#"<section><audio id="c" src="assets/m.wav#t=0,60" volume="{base}" overrides='[{{"volume":[{}]}}]'></audio></section>"#, pts_json.join(",")));
        let imp = import(&html);
        let c = all_clips(&imp.project)[0];
        let ks = c.keyframes.get(&Prop::Volume).unwrap_or_else(|| panic!("seed {seed}: 没有音量关键帧"));
        let ctx = format!("seed {seed}: base={base} pts={pts:?}");
        assert_eq!(ks.len(), pts.len(), "{ctx}");
        assert!(ks.windows(2).all(|w| w[0].at < w[1].at), "{ctx}: 时间没排好或有重复");
        let mut sorted = pts.clone();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (k, (t, v, e)) in ks.iter().zip(&sorted) {
            assert_eq!(k.at, secs(*t), "{ctx}");
            assert!(close(k.value, (base * v).clamp(0.0, 10.0), 1e-12), "{ctx}: {} 应为 {}", k.value, (base * v).clamp(0.0, 10.0));
            let want = match *e {
                "ease-in" => Ease::EaseIn,
                "ease-out" => Ease::EaseOut,
                "ease-in-out" => Ease::EaseInOut,
                _ => Ease::Linear,
            };
            assert_eq!(k.ease, want, "{ctx}");
        }
        assert!(ks.iter().all(|k| (0.0..=10.0).contains(&k.value)), "{ctx}");
    }
}

#[test]
fn volume_points_on_clips_without_sound_are_reported_not_kept() {
    for seed in 1..=100u64 {
        let mut r = Rng::new(seed);
        let tag = *r.pick(&["img", "iframe"]);
        let src = if tag == "img" { "assets/a.png#t=0,3".to_string() } else { "assets/saved/openfilm/text-1.html#t=0,3".to_string() };
        let ov = if tag == "img" { r#"[{"volume":[[0,1],[1,0.5]]}]"#.to_string() } else { r#"[{"volume":[[0,1],[1,0.5]]},{"at":"h1","text":"字"}]"#.to_string() };
        let imp = import(&film_html("", &format!(r#"<section><{tag} id="c" src="{src}" overrides='{ov}'></{tag}></section>"#)));
        let c = all_clips(&imp.project)[0];
        assert!(!c.keyframes.contains_key(&Prop::Volume), "seed {seed}");
        assert!(lost(&imp.report).iter().any(|m| m.contains("音量点没带过来")), "seed {seed}: {:?}", imp.report.items);
    }
}

#[test]
fn time_map_endpoints_match_clip_in_out_for_every_speed_and_direction() {
    for seed in 1..=5000u64 {
        let mut r = Rng::new(seed);
        let src_in = r.uni(0.0, 100.0);
        let len = r.uni(0.01, 60.0);
        let speed = r.uni(0.1, 100.0);
        let reverse = r.chance(0.5);
        let src_out = src_in + len * speed;
        let tm = TimeMap { src_in, src_out, speed, reverse, len };
        let (a, b) = (tm.src(0.0), tm.src(len));
        let (first, last) = if reverse { (src_out, src_in) } else { (src_in, src_out) };
        assert!(close(a, first, 1e-12) && close(b, last, 1e-9), "seed {seed}: in={src_in} out={src_out} speed={speed} reverse={reverse}: ({a},{b}) 应为 ({first},{last})");
        let t = r.uni(0.0, len);
        let m = tm.src(t);
        assert!(m >= src_in - 1e-6 && m <= src_out + 1e-6, "seed {seed}: 片段时间 {t} 对应的素材时间 {m} 跑出了入出点");
    }
}

fn motion_of(css_text: &str, anim: &str, tm: &TimeMap) -> (BTreeMap<Prop, Vec<yunxin_core::Keyframe>>, Report) {
    let sheet = css::parse_sheet(css_text);
    let decls = css::parse_decls(anim);
    let base = Base { x: 0.0, y: 0.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, adjust: Adjust::default() };
    let mut rep = Report::default();
    let keys = style::motion_keys(&decls, &sheet, &base, tm, STAGE, "t", &mut rep);
    (keys, rep)
}

#[test]
fn animation_keyframes_land_on_the_clip_time_mapped_to_source_time() {
    let eases: [(&str, Option<Ease>); 7] = [("linear", Some(Ease::Linear)), ("ease-in", Some(Ease::EaseIn)), ("ease-out", Some(Ease::EaseOut)), ("ease-in-out", Some(Ease::EaseInOut)), ("cubic-bezier(0.42, 0, 0.58, 1)", Some(Ease::EaseInOut)), ("step-end", Some(Ease::Hold)), ("ease", None)];
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let speed = *r.pick(&[1.0, 2.0, 0.5, 3.0, 0.25]);
        let src_in = r.dec(0.0, 20.0);
        let len = r.dec(1.0, 8.0);
        let reverse = r.chance(0.3);
        let tm = TimeMap { src_in, src_out: src_in + len * speed, speed, reverse, len };
        let dur = r.dec(0.1, 6.0);
        let delay = r.dec(0.0, len - 0.05).max(0.0);
        let (ease_txt, ease) = *r.pick(&eases);
        let (keys, rep) = motion_of("@keyframes k { from { opacity: 0 } to { opacity: 1 } }", &format!("animation: k {dur}s {ease_txt} {delay}s both"), &tm);
        let ks = keys.get(&Prop::Opacity).unwrap_or_else(|| panic!("seed {seed}: 没有不透明度关键帧"));
        let ctx = format!("seed {seed}: len={len} dur={dur} delay={delay} ease={ease_txt} speed={speed} reverse={reverse} in={src_in}: {ks:?}");
        assert!(ks.windows(2).all(|w| w[0].at < w[1].at), "{ctx}: 时间没排好");
        let at_of = |t: f64| secs(tm.src(t));
        assert!(ks.iter().any(|k| k.at == at_of(delay) && k.value == 0.0), "{ctx}: 开头那一帧不在 {delay} 秒对应的素材时间");
        if delay + dur <= len + 1e-6 {
            assert!(ks.iter().any(|k| k.at == at_of(delay + dur) && k.value == 1.0), "{ctx}: 结尾那一帧不在 {} 秒对应的素材时间", delay + dur);
        } else {
            let f = (len - delay) / dur;
            let k = ks.iter().find(|k| k.at == at_of(len)).unwrap_or_else(|| panic!("{ctx}: 超出片段长度的动画没在片段末尾截断"));
            assert!(close(k.value, f, 1e-9), "{ctx}: 截断处应为 {f}，实为 {}", k.value);
        }
        let (lo, hi) = (secs(src_in) - 1, secs(src_in + len * speed) + 1);
        assert!(ks.iter().all(|k| k.at >= lo && k.at <= hi), "{ctx}: 有关键帧跑出了片段的素材范围");
        assert!(ks.iter().all(|k| k.value.is_finite()), "{ctx}");
        let first = ks.iter().find(|k| k.at == at_of(delay)).unwrap();
        match ease {
            Some(e) => assert_eq!(first.ease, e, "{ctx}"),
            None => {
                assert_eq!(first.ease, Ease::EaseInOut, "{ctx}");
                assert!(rep.items.iter().any(|i| i.level == Level::近似 && i.msg.contains("缓动")), "{ctx}: 换了缓动要说：{:?}", rep.items);
            }
        }
    }
}

#[test]
fn translate_and_scale_animations_are_stacked_on_the_static_box() {
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let base = Base { x: r.uni(-500.0, 500.0), y: r.uni(-900.0, 900.0), sx: r.uni(0.2, 3.0), sy: r.uni(0.2, 3.0), rot: r.uni(-90.0, 90.0), opacity: r.f(), adjust: Adjust::default() };
        let tx = r.range(-300, 300);
        let vh = r.range(-20, 20);
        let sc = r.dec(0.1, 3.0);
        let rot = r.range(-300, 300);
        let sheet = css::parse_sheet(&format!("@keyframes k {{ from {{ translate: 0 0; scale: 1; rotate: 0deg; opacity: 1 }} to {{ translate: {tx}px {vh}vh; scale: {sc}; rotate: {rot}deg; opacity: 0.5 }} }}"));
        let decls = css::parse_decls("animation: k 1s linear both");
        let tm = TimeMap { src_in: 0.0, src_out: 2.0, speed: 1.0, reverse: false, len: 2.0 };
        let mut rep = Report::default();
        let keys = style::motion_keys(&decls, &sheet, &base, &tm, STAGE, "t", &mut rep);
        let end = |p: Prop| keys[&p].iter().find(|k| k.at == secs(1.0)).map(|k| k.value).unwrap_or_else(|| panic!("seed {seed}: {p:?} 没有 1 秒处的帧"));
        let start = |p: Prop| keys[&p].iter().find(|k| k.at == 0).map(|k| k.value).unwrap_or_else(|| panic!("seed {seed}: {p:?} 没有 0 秒处的帧"));
        let ctx = format!("seed {seed}");
        assert!(close(start(Prop::X), base.x, 1e-12) && close(start(Prop::Y), base.y, 1e-12), "{ctx}: 动画起点应是静态位置");
        assert!(close(end(Prop::X), base.x + tx as f64, 1e-12), "{ctx}: x");
        assert!(close(end(Prop::Y), base.y + vh as f64 * STAGE.1 / 100.0, 1e-9), "{ctx}: y 按舞台高度的百分比算");
        assert!(close(end(Prop::ScaleX), base.sx * sc, 1e-12) && close(end(Prop::ScaleY), base.sy * sc, 1e-12), "{ctx}: 缩放是在静态缩放上乘");
        assert!(close(end(Prop::Rotation), base.rot + rot as f64, 1e-12), "{ctx}: 旋转");
        assert!(close(end(Prop::Opacity), base.opacity * 0.5, 1e-12), "{ctx}: 不透明度");
        assert!(lost(&rep).is_empty(), "{ctx}: {:?}", rep.items);
    }
}

fn effect_params<'a>(v: &'a Visual, name: &str) -> Option<&'a BTreeMap<String, f64>> {
    v.effects.iter().find(|e| e.name == name).map(|e| &e.params)
}

fn param_range(effect: &str, key: &str) -> Option<(f64, f64)> {
    fields::EFFECTS.iter().find(|e| e.0 == effect).and_then(|e| e.2.iter().find(|p| p.0 == key)).map(|p| (p.2, p.3))
}

#[test]
fn green_screen_numbers_follow_the_documented_conversion() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let colour = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
        let mut decl = vec!["--of-cutout: 1".to_string(), "--of-cutout-mode: 3".to_string()];
        let want_colour = if r.chance(0.7) {
            decl.push(format!("--of-cutout-color: {}", hex(colour)));
            ((colour[0] as u32) << 16 | (colour[1] as u32) << 8 | colour[2] as u32) as f64
        } else {
            65280.0
        };
        let tol = r.chance(0.8).then(|| r.dec(-0.5, 2.0));
        let soft = r.chance(0.8).then(|| r.dec(-0.5, 2.0));
        let spill = r.chance(0.8).then(|| r.dec(-0.5, 2.0));
        for (k, v) in [("key-tolerance", tol), ("key-softness", soft), ("despill", spill)] {
            if let Some(v) = v {
                decl.push(format!("--of-cutout-{k}: {v}"));
            }
        }
        r.shuffle(&mut decl);
        let (v, _, rep) = look_of(&decl.join("; "));
        let ctx = format!("seed {seed}: {}", decl.join("; "));
        assert_eq!(v.effects.len(), 1, "{ctx}");
        let p = effect_params(&v, "chroma_key").unwrap_or_else(|| panic!("{ctx}: 绿幕没变成 chroma_key"));
        assert_eq!(p["color_rgb"], want_colour, "{ctx}");
        for (key, val, k) in [("tolerance", tol, 0.66), ("softness", soft, 1.0), ("spill", spill, 1.0)] {
            match val {
                Some(x) => assert!(close(p[key], (x * k).clamp(0.0, 1.0), 1e-12), "{ctx}: {key} {} 应为 {}", p[key], (x * k).clamp(0.0, 1.0)),
                None => assert!(!p.contains_key(key), "{ctx}: 没写 {key} 不该写进去"),
            }
        }
        for (key, val) in &*p {
            let (lo, hi) = param_range("chroma_key", key).unwrap_or_else(|| panic!("{ctx}: 新版绿幕没有参数 {key}"));
            assert!(*val >= lo && *val <= hi, "{ctx}: {key}={val} 超出 {lo}–{hi}");
        }
        assert!(lost(&rep).is_empty(), "{ctx}: {:?}", rep.items);
    }
}

#[test]
fn smart_cutout_modes_other_than_green_screen_become_cutout_with_clamped_softness() {
    for seed in 1..=1000u64 {
        let mut r = Rng::new(seed);
        let mode = *r.pick(&[0, 1, 2, 4]);
        let edge = r.chance(0.6).then(|| r.dec(-0.5, 1.8));
        let css_text = format!("--of-cutout: 1; --of-cutout-mode: {mode}{}", edge.map_or(String::new(), |e| format!("; --of-cutout-edge: {e}")));
        let (v, _, rep) = look_of(&css_text);
        let ctx = format!("seed {seed}: {css_text}");
        assert_eq!(v.effects.len(), 1, "{ctx}");
        assert!(effect_params(&v, "chroma_key").is_none(), "{ctx}");
        let p = effect_params(&v, "cutout").unwrap_or_else(|| panic!("{ctx}: 没变成 cutout"));
        assert_eq!(p["softness"], edge.map_or(0.3, |e| e.clamp(0.0, 1.0)), "{ctx}");
        assert!(rep.items.iter().any(|i| i.level == Level::近似 && i.msg.contains("重新算")), "{ctx}: {:?}", rep.items);
    }
}

#[test]
fn beauty_strengths_land_in_core_parameters_inside_their_ranges() {
    const KEYS: [&str; 19] = ["smooth", "light", "warm", "rosy", "detail", "even", "dark-circles", "eye-bright", "teeth", "slim", "jaw", "chin", "eyes", "nose", "lip", "blush", "shadow", "blemish", "highlights"];
    const RESHAPE: [&str; 5] = ["slim", "eyes", "jaw", "chin", "nose"];
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let mut decl = Vec::new();
        let mut set: Vec<(&str, f64)> = Vec::new();
        for k in KEYS {
            if r.chance(0.25) {
                let v = if r.chance(0.2) { 0.0 } else { r.dec(-1.6, 1.6) };
                decl.push(format!("--of-beauty-{k}: {v}"));
                set.retain(|x| x.0 != k);
                set.push((k, v));
            }
        }
        if r.chance(0.3) {
            decl.push(format!("--of-beauty-lip-color: {}", hex([r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8])));
        }
        if r.chance(0.3) {
            decl.push(format!("--of-beauty-texture: {}", r.dec(-0.5, 1.5)));
        }
        let (v, _, rep) = look_of(&decl.join("; "));
        let ctx = format!("seed {seed}: {}", decl.join("; "));
        let on: Vec<&(&str, f64)> = set.iter().filter(|x| x.1 != 0.0).collect();
        let target = |k: &str| -> (&str, String) {
            let key = k.replace('-', "_");
            if k == "light" {
                ("beauty", "whiten".to_string())
            } else if RESHAPE.contains(&k) {
                ("reshape", key)
            } else {
                ("beauty", key)
            }
        };
        let want_beauty = on.iter().any(|x| target(x.0).0 == "beauty");
        let want_reshape = on.iter().any(|x| target(x.0).0 == "reshape");
        assert_eq!(effect_params(&v, "beauty").is_some(), want_beauty, "{ctx}");
        assert_eq!(effect_params(&v, "reshape").is_some(), want_reshape, "{ctx}");
        for name in ["beauty", "reshape"] {
            let Some(p) = effect_params(&v, name) else { continue };
            let spec = fields::EFFECTS.iter().find(|e| e.0 == name).unwrap().2;
            assert_eq!(p.len(), spec.len(), "{ctx}: {name} 的参数要全写上（不写会按新版默认多出磨皮、美白）");
            for (key, val) in p {
                let (lo, hi) = param_range(name, key).unwrap_or_else(|| panic!("{ctx}: {name} 没有参数 {key}"));
                assert!(*val >= lo && *val <= hi, "{ctx}: {name}.{key}={val} 超出 {lo}–{hi}");
            }
            for x in &on {
                let (to, key) = target(x.0);
                if to == name {
                    let (lo, hi) = param_range(to, &key).unwrap();
                    assert_eq!(p[&key], x.1.clamp(lo, hi), "{ctx}: {name}.{key}");
                }
            }
            for sp in spec {
                let touched = on.iter().any(|x| { let (to, key) = target(x.0); to == name && key == sp.0 });
                if !touched && !sp.0.ends_with("_rgb") && sp.0 != "texture" {
                    assert_eq!(p[sp.0], 0.0, "{ctx}: 没写的 {name}.{} 要是 0", sp.0);
                }
            }
        }
        let needs_mesh = on.iter().any(|x| !["smooth", "light", "slim", "eyes"].contains(&x.0));
        assert_eq!(rep.items.iter().any(|i| i.msg.contains("478 点")), needs_mesh, "{ctx}: {:?}", rep.items);
        assert!(lost(&rep).is_empty(), "{ctx}: {:?}", rep.items);
    }
}

#[test]
fn vision_bypass_drops_cutout_and_beauty_and_says_so() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let on = r.chance(0.7);
        let css_text = format!("--of-vision-bypass: 1; --of-cutout: {}; --of-beauty-smooth: {}", u8::from(on), r.dec(0.1, 1.0));
        let (v, _, rep) = look_of(&css_text);
        assert!(v.effects.is_empty(), "seed {seed}: {css_text}");
        assert!(rep.items.iter().any(|i| i.msg.contains("--of-vision-bypass")), "seed {seed}: 要说清楚没带过来");
    }
}

const HSL_AT: [f64; 8] = [0.2, 0.28, 0.335, 0.42, 0.675, 0.83, 0.91, 0.972];

fn hsl_gap(i: usize, dir: f64) -> f64 {
    let b = HSL_AT[(i as i64 + dir as i64).rem_euclid(8) as usize];
    0.06f64.min(0.45 * ((((b - HSL_AT[i]) * dir) % 1.0 + 1.0) % 1.0))
}

fn ctf(inner: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ProcessList version=\"2.5\" id=\"c1\">\n{inner}</ProcessList>\n")
}

fn points_xml(tag: &str, pts: &[[f64; 2]]) -> String {
    let body: Vec<String> = pts.iter().map(|p| format!("{} {}", p[0], p[1])).collect();
    format!("<{tag}><ControlPoints>\n{}\n</ControlPoints></{tag}>\n", body.join("\n"))
}

fn carry_layer(dir: &Path, layer: &str, lut_decl: &str) -> (Visual, Report) {
    std::fs::create_dir_all(dir.join("looks")).unwrap();
    std::fs::write(dir.join("looks/shot-c1.ctf"), layer).unwrap();
    let style = css::parse_decls(lut_decl);
    let first = style_urls(lut_decl).into_iter().next();
    let mut vis = Visual { lut: first, ..Visual::default() };
    let mut rep = Report::default();
    yunxin_migrate::grade::carry(&style, dir, &mut vis, "c1", &mut rep);
    (vis, rep)
}

fn style_urls(decl: &str) -> Vec<String> {
    decl.split("url(").skip(1).filter_map(|x| x.split(')').next()).map(|x| x.to_string()).collect()
}

#[test]
fn hsl_sliders_survive_the_grade_layer_round_trip() {
    let dir = tmp("grade-hsl");
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let mut v = [[0.0f64; 3]; 8];
        for band in v.iter_mut() {
            for x in band.iter_mut() {
                if r.chance(0.4) {
                    *x = r.range(-1000, 1000) as f64 / 1000.0;
                }
            }
        }
        let mut xml = String::new();
        for (k, tag) in ["HueHue", "HueSat", "HueLum"].iter().enumerate() {
            let untouched = v.iter().all(|b| b[k] == 0.0);
            match (untouched, r.range(0, 2)) {
                (true, 0) => {}
                (true, 1) => {
                    let plain: Vec<[f64; 2]> = (0..6).map(|i| { let x = i as f64 / 5.0; if k == 0 { [x, x] } else { [x, 1.0] } }).collect();
                    xml.push_str(&points_xml(tag, &plain));
                }
                _ => {
                    let pts: Vec<[f64; 2]> = (0..8)
                        .map(|i| {
                            let s = v[i][k];
                            let y = match k {
                                0 => HSL_AT[i] + s * hsl_gap(i, if s < 0.0 { -1.0 } else { 1.0 }),
                                1 => 1.0 + s,
                                _ => 1.0 + s * 0.6,
                            };
                            [HSL_AT[i], y]
                        })
                        .collect();
                    xml.push_str(&points_xml(tag, &pts));
                }
            }
        }
        let layer = ctf(&format!("<GradingHueCurve name=\"hsl\">\n{xml}</GradingHueCurve>\n"));
        let (vis, rep) = carry_layer(&dir, &layer, "--of-lut: url(looks/shot-c1.ctf)");
        let bands = [&vis.hsl.red, &vis.hsl.orange, &vis.hsl.yellow, &vis.hsl.green, &vis.hsl.cyan, &vis.hsl.blue, &vis.hsl.purple, &vis.hsl.magenta];
        for (i, b) in bands.iter().enumerate() {
            let want = HslBand { hue: v[i][0], saturation: v[i][1], lightness: v[i][2] };
            assert!(close(b.hue, want.hue, 1e-9) && close(b.saturation, want.saturation, 1e-9) && close(b.lightness, want.lightness, 1e-9), "seed {seed}: 颜色 {i}: {b:?} 应为 {want:?}\n{layer}");
        }
        assert!(lost(&rep).is_empty(), "seed {seed}: {:?}", rep.items);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hsl_curves_not_written_by_the_slider_page_are_reported_and_left_plain() {
    let dir = tmp("grade-hsl-bad");
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let n = *r.pick(&[3usize, 7, 9, 8]);
        let mut pts: Vec<[f64; 2]> = (0..n).map(|i| [0.1 + i as f64 * 0.1, 1.0 + r.dec(0.1, 0.5)]).collect();
        if n == 8 {
            for (i, p) in pts.iter_mut().enumerate() {
                p[0] = HSL_AT[i] + 0.01;
            }
        }
        let layer = ctf(&format!("<GradingHueCurve name=\"hsl\">\n{}</GradingHueCurve>\n", points_xml("HueSat", &pts)));
        let (vis, rep) = carry_layer(&dir, &layer, "--of-lut: url(looks/shot-c1.ctf)");
        assert_eq!(vis.hsl, Hsl::default(), "seed {seed}: 点数、位置对不上就别瞎猜");
        assert!(lost(&rep).iter().any(|m| m.contains("HSL 不是现版 HSL 页的滑块写的")), "seed {seed}: {:?}", rep.items);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tone_zones_become_wheels_with_gain_minus_one_and_lost_zones_are_reported() {
    let dir = tmp("grade-tone");
    let five = |x: f64| (x * 1e5).round() / 1e5;
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let zone = |r: &mut Rng, name: &str, p: f64| -> Option<([f64; 3], f64, String)> {
            if !r.chance(p) {
                return None;
            }
            let pick = |r: &mut Rng| if r.chance(0.3) { 1.0 } else { five(r.uni(0.2, 1.8)) };
            let rgb = [pick(r), pick(r), pick(r)];
            let m = pick(r);
            Some((rgb, m, format!("<{name} rgb=\"{} {} {}\" master=\"{}\" start=\"0.5\" />\n", rgb[0], rgb[1], rgb[2], m)))
        };
        let sh = zone(&mut r, "Shadows", 0.8);
        let mid = zone(&mut r, "Midtones", 0.8);
        let hi = zone(&mut r, "Highlights", 0.8);
        let wh = zone(&mut r, "Whites", 0.4);
        let bl = zone(&mut r, "Blacks", 0.4);
        let sc = r.chance(0.3).then(|| if r.chance(0.5) { 1.0 } else { five(r.uni(0.5, 1.5)) });
        let mut xml = String::new();
        for z in [&sh, &mid, &hi, &wh, &bl].into_iter().flatten() {
            xml.push_str(&z.2);
        }
        if let Some(m) = sc {
            xml.push_str(&format!("<SContrast master=\"{m}\" />\n"));
        }
        let layer = ctf(&format!("<GradingTone name=\"adjust-tone\">\n{xml}</GradingTone>\n"));
        let (vis, rep) = carry_layer(&dir, &layer, "--of-lut: url(looks/shot-c1.ctf)");
        let ctx = format!("seed {seed}:\n{layer}");
        let want = |z: &Option<([f64; 3], f64, String)>| z.as_ref().map_or_else(Wheel::default, |z| Wheel { r: five(z.0[0] - 1.0), g: five(z.0[1] - 1.0), b: five(z.0[2] - 1.0), level: five(z.1 - 1.0) });
        assert_eq!(vis.wheels.shadows, want(&sh), "{ctx}");
        assert_eq!(vis.wheels.midtones, want(&mid), "{ctx}");
        assert_eq!(vis.wheels.highlights, want(&hi), "{ctx}");
        let off = |z: &Option<([f64; 3], f64, String)>| z.as_ref().is_some_and(|z| z.0.iter().chain([&z.1]).any(|x| (x - 1.0).abs() > 1e-6));
        let lost_two = off(&wh) || off(&bl) || sc.is_some_and(|m| (m - 1.0).abs() > 1e-6);
        assert_eq!(lost(&rep).iter().any(|m| m.contains("白色、黑色两档")), lost_two, "{ctx}: {:?}", rep.items);
        let said = rep.items.iter().any(|i| i.level == Level::说明 && i.msg.contains("色轮"));
        assert_eq!(said, off(&sh) || off(&mid) || off(&hi), "{ctx}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn curves_keep_their_points_exactly_and_identity_curves_vanish() {
    let dir = tmp("grade-curves");
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let mut xml = String::new();
        let mut want: BTreeMap<&str, Vec<[f64; 2]>> = BTreeMap::new();
        for tag in ["Master", "Red", "Green", "Blue"] {
            if !r.chance(0.6) {
                continue;
            }
            let n = r.range(2, 6) as usize;
            let mut xs: Vec<i64> = (0..n).map(|_| r.range(0, 1000)).collect();
            xs.sort();
            xs.dedup();
            let identity = r.chance(0.3);
            let pts: Vec<[f64; 2]> = xs.iter().map(|x| { let x = *x as f64 / 1000.0; [x, if identity { x } else { r.range(0, 1000) as f64 / 1000.0 }] }).collect();
            xml.push_str(&points_xml(tag, &pts));
            let plain = pts.iter().all(|p| p[0] == p[1]);
            want.insert(tag, if plain { Vec::new() } else { pts });
        }
        let slopes = r.chance(0.2);
        if slopes {
            xml.push_str("<Slopes>0 1</Slopes>\n");
        }
        let layer = ctf(&format!("<GradingRGBCurve name=\"curves\">\n{xml}</GradingRGBCurve>\n"));
        let (vis, rep) = carry_layer(&dir, &layer, "--of-lut: url(looks/shot-c1.ctf)");
        let got = [("Master", &vis.curves.master), ("Red", &vis.curves.red), ("Green", &vis.curves.green), ("Blue", &vis.curves.blue)];
        for (tag, g) in got {
            assert_eq!(g, want.get(tag).unwrap_or(&Vec::new()), "seed {seed}: {tag}\n{layer}");
        }
        assert_eq!(rep.items.iter().any(|i| i.level == Level::近似 && i.msg.contains("斜率")), slopes, "seed {seed}");
        assert!(lost(&rep).is_empty(), "seed {seed}: {:?}", rep.items);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lut_chain_picks_first_cube_and_reports_each_grade_step_that_cannot_come_over() {
    let dir = tmp("grade-lut");
    let pool = ["looks/in-rec709.ctf", "looks/in-sony-slog3.ctf", "looks/out-p3.ctf", "looks/filter-x.ctf", "looks/shot-c1.ctf", "looks/shot-gone.ctf", "looks/a.cube", "looks/b.cube"];
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 6) as usize;
        let urls: Vec<&str> = (0..n).map(|_| *r.pick(&pool)).collect();
        let decl = format!("--of-lut: {}", urls.iter().map(|u| format!("url({u})")).collect::<Vec<_>>().join(" "));
        let (vis, rep) = carry_layer(&dir, &ctf(""), &decl);
        let first = urls[0];
        let want = if first.ends_with(".ctf") { urls.iter().find(|u| u.ends_with(".cube")).map(|u| u.to_string()) } else { Some(first.to_string()) };
        assert_eq!(vis.lut, want, "seed {seed}: {decl}");
        let l = lost(&rep);
        for u in &urls {
            let name = u.rsplit('/').next().unwrap();
            let expect_msg = name.starts_with("in-") && name != "in-rec709.ctf" || name == "shot-gone.ctf";
            assert_eq!(l.iter().any(|m| m.contains(name)), expect_msg, "seed {seed}: {decl}: {name} {l:?}");
        }
        assert_eq!(l.len(), urls.iter().filter(|u| { let name = u.rsplit('/').next().unwrap(); name.starts_with("in-") && name != "in-rec709.ctf" || name == "shot-gone.ctf" }).collect::<std::collections::BTreeSet<_>>().len(), "seed {seed}: {decl}: {l:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn junk(r: &mut Rng, pieces: &[&str], n: usize) -> String {
    (0..n).map(|_| *r.pick(pieces)).collect()
}

const CSS_PIECES: [&str; 28] = ["a", "b", "1", "2.5", " ", "  ", "\n", "(", ")", ",", ";", ":", "'", "\"", "中", "文", "{", "}", "/*", "*/", "url(", "calc(", "var(--x, 3px)", "%", "px", "-", "#", "@keyframes"];

#[test]
fn split_top_is_lossless_for_any_text_and_respects_brackets_and_quotes() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let k = r.range(0, 24) as usize;
        let s = junk(&mut r, &CSS_PIECES, k);
        for sep in [',', ';', ' '] {
            let parts = css::split_top(&s, sep);
            assert_eq!(parts.join(&sep.to_string()), s, "seed {seed}: 以 {sep:?} 切开再拼回来不是原文");
            assert!(!parts.is_empty(), "seed {seed}");
        }
        let words = css::split_ws(&s);
        assert!(words.iter().all(|w| !w.is_empty()), "seed {seed}: 出现空的词 {words:?}");
        let rebuilt: String = words.concat();
        let squeezed: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        let inner_ws: String = rebuilt.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(inner_ws, squeezed, "seed {seed}: 去掉空白后内容应一样（切词不许丢字）");
    }
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 5) as usize;
        let items: Vec<String> = (0..n).map(|i| match r.range(0, 3) { 0 => format!("v{i}"), 1 => format!("f{i}(1, 2)"), 2 => format!("g{i}(a, (b, c))"), _ => format!("'q{i},x'") }).collect();
        for sep in [',', ';'] {
            let joined = items.join(&sep.to_string());
            let parts = css::split_top(&joined, sep);
            assert_eq!(parts, items.iter().map(String::as_str).collect::<Vec<_>>(), "seed {seed}: 括号、引号里的 {sep:?} 不能当分隔");
        }
        let toks: Vec<String> = items.iter().map(|x| x.replace(',', ",")).collect();
        let glued = toks.join(if r.chance(0.5) { " " } else { "\n  " });
        let got = css::split_ws(&glued);
        let want: Vec<String> = toks.iter().flat_map(|t| css::split_ws(t).into_iter().map(String::from).collect::<Vec<_>>()).collect();
        assert_eq!(got.iter().map(|s| s.to_string()).collect::<Vec<_>>(), want, "seed {seed}");
    }
}

#[test]
fn comments_are_removed_exactly_and_never_touch_other_text() {
    let alphabet = ["a", "b", " ", "中", "{", "}", ":", ";", "'", "\"", "(", ")", "\n", "*", "/"];
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let k = r.range(0, 20) as usize;
        let mut plain = junk(&mut r, &alphabet, k);
        plain = plain.replace("/*", "/ *").replace("*/", "* /");
        let chars: Vec<char> = plain.chars().collect();
        let cut = r.range(0, chars.len() as i64) as usize;
        let (a, b): (String, String) = (chars[..cut].iter().collect(), chars[cut..].iter().collect());
        let k = r.range(0, 6) as usize;
        let body = junk(&mut r, &["x", " ", "中", "\n", "*", "/", "{"], k).replace("*/", "* /");
        let with = format!("{a}/*{body}*/{b}");
        let joined = format!("{a}{b}");
        if joined.contains("/*") || a.ends_with('/') && body.starts_with('*') || (a.ends_with('/') && b.starts_with('*')) {
            continue;
        }
        assert_eq!(css::strip_comments(&with), joined, "seed {seed}: 去注释应只去掉 /*…*/");
        assert_eq!(css::strip_comments(&joined), joined, "seed {seed}: 没有注释的文字不许变");
        assert_eq!(css::strip_comments(&format!("{joined}/*没写完")), joined, "seed {seed}: 没写完的注释一直到结尾都算注释");
    }
}

#[test]
fn colours_parse_back_to_the_numbers_they_were_written_from() {
    for n in 0..4096u32 {
        let (r, g, b) = ((n >> 8) & 15, (n >> 4) & 15, n & 15);
        let upper = n % 2 == 0;
        let text = if upper { format!("#{r:X}{g:X}{b:X}") } else { format!("#{r:x}{g:x}{b:x}") };
        assert_eq!(css::parse_color(&text), Some([(r * 17) as u8, (g * 17) as u8, (b * 17) as u8, 255]), "{text}");
    }
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let c = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
        assert_eq!(css::parse_color(&format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])), Some([c[0], c[1], c[2], 255]), "seed {seed}");
        assert_eq!(css::parse_color(&format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3])), Some(c), "seed {seed}");
        assert_eq!(css::parse_color(&format!("rgb({}, {}, {})", c[0], c[1], c[2])), Some([c[0], c[1], c[2], 255]), "seed {seed}");
        assert_eq!(css::parse_color(&format!("rgb({} {} {})", c[0], c[1], c[2])), Some([c[0], c[1], c[2], 255]), "seed {seed}");
        let a = r.dec(-0.5, 1.5);
        let got = css::parse_color(&format!("rgba({}, {}, {}, {a})", c[0], c[1], c[2])).unwrap_or_else(|| panic!("seed {seed}: rgba 读不出"));
        assert_eq!(got[3], (a.clamp(0.0, 1.0) * 255.0).round() as u8, "seed {seed}: alpha {a}");
        let got = css::parse_color(&format!("rgb({} {} {} / {}%)", c[0], c[1], c[2], (a * 100.0).round())).unwrap_or_else(|| panic!("seed {seed}: 斜杠写法读不出"));
        assert_eq!(&got[..3], &c[..3], "seed {seed}");
        let (hi, lo) = (r.range(256, 900), r.range(-900, -1));
        assert_eq!(css::parse_color(&format!("rgb({hi}, {lo}, 7)")), Some([255, 0, 7, 255]), "seed {seed}: 超范围的通道要夹住");
        for bad in ["#12", "#12345", "#1234567", "#123456789", "#ggg", "#12 3", "rgb(1,2)", "rgb(a,b,c)", "", "notacolor"] {
            assert_eq!(css::parse_color(bad), None, "{bad}");
        }
    }
}

#[test]
fn lengths_times_angles_and_percentages_read_back_what_was_written() {
    for seed in 1..=5000u64 {
        let mut r = Rng::new(seed);
        let stage = (r.range(100, 4000) as f64, r.range(100, 4000) as f64);
        let x = r.dec(-3000.0, 3000.0);
        assert!(close(css::parse_len(&format!("{x}px"), stage).unwrap(), x, 1e-12), "seed {seed}");
        assert!(close(css::parse_len(&format!("{x} px"), stage).unwrap(), x, 1e-12), "seed {seed}");
        assert!(close(css::parse_len(&format!("{x}vw"), stage).unwrap(), x * stage.0 / 100.0, 1e-12), "seed {seed}");
        assert!(close(css::parse_len(&format!("{x}vh"), stage).unwrap(), x * stage.1 / 100.0, 1e-12), "seed {seed}");
        assert_eq!(css::parse_len("0", stage), Some(0.0));
        for bad in ["5", "5%", "5em", "px", "", "abc", "5pxx", "1 2px"] {
            assert_eq!(css::parse_len(bad, stage), None, "seed {seed}: {bad}");
        }
        assert!(close(css::parse_time(&format!("{x}s")).unwrap(), x, 1e-12), "seed {seed}");
        assert!(close(css::parse_time(&format!("{x}ms")).unwrap(), x / 1000.0, 1e-12), "seed {seed}");
        assert_eq!(css::parse_time(&format!("{x}")), None, "seed {seed}: 时间必须带单位");
        assert!(close(css::parse_angle(&format!("{x}deg")).unwrap(), x, 1e-12), "seed {seed}");
        assert!(close(css::parse_angle(&format!("{x}")).unwrap(), x, 1e-12), "seed {seed}: 纯数字当度");
        assert!(close(css::parse_angle(&format!("{x}turn")).unwrap(), x * 360.0, 1e-12), "seed {seed}");
        assert!(close(css::parse_angle(&format!("{x}rad")).unwrap(), x.to_degrees(), 1e-12), "seed {seed}");
        assert!(close(css::parse_num_pct(&format!("{x}%")).unwrap(), x / 100.0, 1e-12), "seed {seed}");
        assert!(close(css::parse_num_pct(&format!("{x}")).unwrap(), x, 1e-12), "seed {seed}");
    }
}

#[test]
fn css_number_readers_never_return_non_finite_numbers() {
    for text in ["infpx", "nanpx", "-infvw", "NaNvh", "infdeg", "nan", "inf%", "infms", "infs", "infturn", "1e308turn", "1e308rad", "1e308vw", "1e999px"] {
        let outs = [css::parse_len(text, STAGE), css::parse_time(text), css::parse_angle(text), css::parse_num_pct(text)];
        for o in outs.into_iter().flatten() {
            assert!(o.is_finite(), "{text} 被读成了 {o}");
        }
    }
}

#[test]
fn cascade_picks_highest_specificity_then_latest_rule_then_inline() {
    struct Sel(&'static str, Option<(&'static str, &'static [&'static str], Option<&'static str>)>);
    let pool = [
        Sel("*", Some(("", &[], None))),
        Sel("video", Some(("video", &[], None))),
        Sel("img", None),
        Sel(".c1", Some(("", &["c1"], None))),
        Sel(".c2", Some(("", &["c2"], None))),
        Sel(".nope", None),
        Sel("#x", Some(("", &[], Some("x")))),
        Sel("#y", None),
        Sel("video.c1", Some(("video", &["c1"], None))),
        Sel("video.c1.c2", Some(("video", &["c1", "c2"], None))),
        Sel("img.c1", None),
        Sel(".c1.c2#x", Some(("", &["c1", "c2"], Some("x")))),
        Sel("video#x", Some(("video", &[], Some("x")))),
    ];
    let complex = ["video .c1", "a > b", "video:hover", "[data-x]", "a + b"];
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 8);
        let mut rules = String::new();
        let mut best: Option<(u32, usize, i64)> = None;
        let mut want_complex: Vec<String> = Vec::new();
        for i in 0..n {
            let value = r.range(1, 99);
            if r.chance(0.2) {
                let c = *r.pick(&complex);
                rules.push_str(&format!("{c} {{ opacity: {value} }} "));
                if !want_complex.contains(&c.to_string()) {
                    want_complex.push(c.to_string());
                }
                continue;
            }
            let s = r.pick(&pool);
            rules.push_str(&format!("{} {{ opacity: {value} }} ", s.0));
            if let Some((tag, classes, id)) = s.1 {
                let spec = if tag.is_empty() { 0 } else { 1 } + 10 * classes.len() as u32 + if id.is_some() { 100 } else { 0 };
                let key = (spec, i as usize, value);
                if best.is_none_or(|b| (b.0, b.1) <= (key.0, key.1)) {
                    best = Some(key);
                }
            }
        }
        let inline = r.chance(0.3).then(|| r.range(100, 199));
        let style = inline.map_or(String::new(), |v| format!(r#" style="opacity: {v}""#));
        let film = parse_film(&film_html(&rules, &format!(r#"<section><video id="x" class="c1 c2" src="a.mp4#t=0,3"{style}></video></section>"#)));
        let (decls, complex_seen) = yunxin_migrate::film::computed_style(&film, &film.tracks[0].clips[0]);
        let got = css::last(&decls, "opacity").map(|v| v.parse::<i64>().unwrap());
        let want = inline.or(best.map(|b| b.2));
        assert_eq!(got, want, "seed {seed}: {rules} inline={inline:?}");
        let mut seen = complex_seen.clone();
        seen.sort();
        seen.dedup();
        let mut w = want_complex.clone();
        w.sort();
        assert_eq!(seen, w, "seed {seed}: 太复杂判断不了的选择器要交给报告：{rules}");
    }
}

#[test]
fn report_dedups_counts_and_prints_every_item() {
    let whos = ["", "片段「a」", "片段「b」"];
    let msgs = ["甲", "乙乙", "丙 丙丙"];
    let levels = [Level::近似, Level::丢失, Level::说明];
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let mut rep = Report::default();
        let mut model: Vec<(Level, &str, &str)> = Vec::new();
        for _ in 0..r.range(0, 14) {
            let (lv, who, msg) = (*r.pick(&levels), *r.pick(&whos), *r.pick(&msgs));
            rep.add(lv, who, msg);
            if !model.iter().any(|m| m.1 == who && m.2 == msg) {
                model.push((lv, who, msg));
            }
        }
        assert_eq!(rep.items.len(), model.len(), "seed {seed}");
        for (item, m) in rep.items.iter().zip(&model) {
            assert_eq!((item.level, item.who.as_str(), item.msg.as_str()), *m, "seed {seed}: 顺序按第一次出现排");
        }
        let n = |lv| model.iter().filter(|m| m.0 == lv).count();
        assert_eq!((rep.count(Level::丢失), rep.count(Level::近似), rep.count(Level::说明)), (n(Level::丢失), n(Level::近似), n(Level::说明)), "seed {seed}");
        let text = rep.to_text("草稿");
        assert!(text.contains(&format!("没带过来 {} 项，有变化 {} 项，说明 {} 项", n(Level::丢失), n(Level::近似), n(Level::说明))), "seed {seed}: {text}");
        for m in &model {
            let line = if m.1.is_empty() { format!("- {}", m.2) } else { format!("- {}：{}", m.1, m.2) };
            assert!(text.lines().any(|l| l == line), "seed {seed}: 缺 {line}\n{text}");
        }
        for (lv, title) in [(Level::丢失, "【没带过来的】"), (Level::近似, "【带过来但有变化的】"), (Level::说明, "【说明】")] {
            assert_eq!(text.contains(title), n(lv) > 0, "seed {seed}: {title}");
        }
    }
}

#[test]
fn non_finite_css_numbers_never_make_the_draft_unloadable() {
    for st in ["left: nanpx", "left: infpx", "width: infpx", "height: nanpx", "opacity: nan", "rotate: infdeg", "filter: blur(infpx)", "filter: hue-rotate(infdeg)", "border-radius: nanpx", "clip-path: inset(infpx)", "--of-beauty-smooth: nan"] {
        let html = film_html("", &format!(r#"<section><video id="v" src="assets/a.mp4#t=0,5" style="{st}"></video></section>"#));
        let imp = import(&html);
        core_accepts(&imp.project).unwrap_or_else(|e| panic!("{st}：{e}"));
    }
}

fn vtt_time(ms: i64) -> String {
    format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

#[test]
fn vtt_timestamps_and_cues_round_trip() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let ms = r.range(0, 400_000_000);
        let t = yunxin_migrate::vtt::parse_ts(&vtt_time(ms)).unwrap_or_else(|| panic!("seed {seed}: {}", vtt_time(ms)));
        assert!(close(t, ms as f64 / 1000.0, 1e-12), "seed {seed}: {}", vtt_time(ms));
        let short = format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000);
        assert!(close(yunxin_migrate::vtt::parse_ts(&short).unwrap(), ms as f64 / 1000.0, 1e-12), "seed {seed}: {short}");
        assert!(close(yunxin_migrate::vtt::parse_ts(&vtt_time(ms).replace('.', ",")).unwrap(), ms as f64 / 1000.0, 1e-12), "seed {seed}: 逗号写法");
        let n = r.range(0, 5);
        let mut file = String::from("WEBVTT\n\n");
        let mut cues = Vec::new();
        let mut at = r.range(0, 5000);
        for i in 0..n {
            let start = at + r.range(0, 3000);
            let end = start + r.range(1, 5000);
            at = end;
            let text = *r.pick(&["大家好", "a & b", "1 < 2", "三 分 钟", "x&nbsp;y"]);
            let words: Vec<(i64, &str)> = if r.chance(0.5) { vec![(start, "大"), (start + (end - start) / 2, "家")] } else { Vec::new() };
            let id = r.chance(0.5).then(|| format!("c{i}"));
            file.push_str(&id.as_ref().map_or(String::new(), |x| format!("{x}\n")));
            file.push_str(&format!("{} --> {}\n", vtt_time(start), vtt_time(end)));
            if words.is_empty() {
                file.push_str(&text.replace('&', "&amp;").replace('<', "&lt;"));
            } else {
                for (t, w) in &words {
                    file.push_str(&format!("<{}>{w}", vtt_time(*t)));
                }
            }
            file.push_str("\n\n");
            cues.push((id, start, end, text, words));
        }
        let v = yunxin_migrate::vtt::parse(&file);
        assert!(v.problems.is_empty(), "seed {seed}: {:?}\n{file}", v.problems);
        assert_eq!(v.cues.len(), cues.len(), "seed {seed}\n{file}");
        for (c, (id, start, end, text, words)) in v.cues.iter().zip(&cues) {
            assert_eq!(&c.id, id.as_deref().unwrap_or(""), "seed {seed}");
            assert!(close(c.start, *start as f64 / 1000.0, 1e-12) && close(c.end, *end as f64 / 1000.0, 1e-12), "seed {seed}");
            if words.is_empty() {
                assert_eq!(c.text, *text, "seed {seed}");
            } else {
                assert_eq!(c.text, "大家", "seed {seed}");
                assert_eq!(c.words.len(), words.len(), "seed {seed}");
                for (g, w) in c.words.iter().zip(words) {
                    assert!(close(g.0, w.0 as f64 / 1000.0, 1e-12) && g.1 == w.1, "seed {seed}");
                }
            }
        }
    }
}

#[test]
fn caption_cues_keep_text_order_and_never_overlap_on_the_track() {
    let dir = tmp("cues");
    for seed in 1..=600u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 8);
        let mut file = String::from("WEBVTT\n\n");
        let mut valid = 0;
        let mut invalid_texts = Vec::new();
        let mut cues: Vec<(i64, i64, String, Vec<i64>)> = Vec::new();
        for i in 0..n {
            let start = r.range(500, 30_000);
            let end = if r.chance(0.15) { start - r.range(0, 500) } else { start + r.range(1, 6000) };
            let text = format!("字幕{i}");
            let words: Vec<i64> = if end > start && r.chance(0.5) { let k = r.range(1, 3); let mut w: Vec<i64> = (0..k).map(|_| r.range(start, end)).collect(); w.sort(); w } else { Vec::new() };
            file.push_str(&format!("{} --> {}\n", vtt_time(start), vtt_time(end)));
            if words.is_empty() {
                file.push_str(&text);
            } else {
                for (j, t) in words.iter().enumerate() {
                    file.push_str(&format!("<{}>{}", vtt_time(*t), if j == 0 { text.clone() } else { "字".to_string() }));
                }
            }
            file.push_str("\n\n");
            if end > start {
                valid += 1;
            } else {
                invalid_texts.push(text.clone());
            }
            cues.push((start, end, text, words));
        }
        std::fs::write(dir.join("c.vtt"), &file).unwrap();
        let film = parse_film(&film_html("", r#"<section><track kind="captions" src="c.vtt"></section>"#));
        let opts = Options { draft_dir: dir.clone(), out_dir: dir.clone(), ..Default::default() };
        let mut probe = probe_fixed;
        let imp = convert(&film, &opts, &mut probe);
        let t = imp.project.tracks.iter().find(|t| t.kind == TrackKind::Caption).expect("字幕轨");
        let ctx = format!("seed {seed}:\n{file}");
        assert_eq!(t.clips.len(), valid, "{ctx}");
        assert!(t.clips.windows(2).all(|w| w[0].end() <= w[1].start), "{ctx}: 字幕重叠了");
        let texts: Vec<String> = t.clips.iter().map(|c| match &c.source { Source::Cue(q) => q.text.chars().take(3).collect::<String>(), _ => String::new() }).collect();
        let want: Vec<String> = cues.iter().filter(|c| c.1 > c.0).map(|c| c.2.clone()).collect();
        assert_eq!(texts, want, "{ctx}: 字幕的先后和内容要原样");
        for (c, w) in t.clips.iter().zip(cues.iter().filter(|c| c.1 > c.0)) {
            assert_eq!(c.src_out - c.src_in, secs((w.1 - w.0) as f64 / 1000.0), "{ctx}: 每条字幕的时长不许变");
            assert!(c.start >= secs(w.0 as f64 / 1000.0), "{ctx}: 只许往后推，不许提前");
            if let Source::Cue(q) = &c.source {
                let len = c.src_out - c.src_in;
                for (a, b) in q.words.iter().map(|x| (x.start, x.end)) {
                    assert!(0 <= a && a <= b && b <= len, "{ctx}: 逐字时间 ({a},{b}) 不在字幕长度 {len} 之内");
                }
            }
        }
        for text in &invalid_texts {
            assert!(lost(&imp.report).iter().any(|m| m.contains(text.as_str())), "{ctx}: 没导入的字幕「{text}」要在报告里点名");
        }
        core_accepts(&imp.project).unwrap_or_else(|e| panic!("{ctx}: {e}"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn caption_line_setting_maps_linearly_onto_the_stage_height() {
    let dir = tmp("cue-line");
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let (setting, frac) = match r.range(0, 2) {
            0 => {
                let p = r.range(-30, 130);
                (format!(" line:{p}%"), Some((p as f64 / 100.0).clamp(0.0, 1.0)))
            }
            1 => (String::new(), None),
            _ => ("  line:abc".to_string(), None),
        };
        std::fs::write(dir.join("c.vtt"), format!("WEBVTT\n\n00:00:00.000 --> 00:00:02.000{setting}\n字\n")).unwrap();
        let film = parse_film(&film_html("", r#"<section><track kind="captions" src="c.vtt"></section>"#));
        let opts = Options { draft_dir: dir.clone(), out_dir: dir.clone(), ..Default::default() };
        let mut probe = probe_fixed;
        let imp = convert(&film, &opts, &mut probe);
        let cs = imp.project.tracks.iter().find_map(|t| t.caption_style.as_ref()).unwrap();
        let want = match frac {
            Some(f) => (f - 0.5) * STAGE.1,
            None => 0.34 * STAGE.1,
        };
        assert!(close(cs.transform.y, want, 1e-9), "seed {seed}:{setting}: y={} 应为 {want}", cs.transform.y);
        assert!(cs.transform.y.abs() <= STAGE.1 / 2.0, "seed {seed}: 字幕不许放到画面外");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clips_on_one_old_track_keep_their_start_and_only_snap_forward_by_at_most_one_and_a_half_ms() {
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 6);
        let mut clips = Vec::new();
        let mut t = 0i64;
        let ordered = r.chance(0.5);
        for i in 0..n {
            let len = r.range(100, 5000);
            let start = if ordered { t + r.range(0, 800) } else { r.range(0, 12_000) };
            t = start + len;
            clips.push((i, start, len));
        }
        let html = film_html("", &format!("<section>{}</section>", clips.iter().map(|(i, s, l)| format!(r#"<video id="v{i}" src="assets/m.mp4#t=0,{}" at="{}"></video>"#, *l as f64 / 1000.0, *s as f64 / 1000.0)).collect::<String>()));
        let imp = import(&html);
        let p = &imp.project;
        let ctx = format!("seed {seed}: {clips:?}");
        assert_eq!(all_clips(p).len(), clips.len(), "{ctx}");
        for (i, s, _) in &clips {
            let c = all_clips(p).into_iter().find(|c| c.name == format!("v{i}")).unwrap();
            let d = c.start - secs(*s as f64 / 1000.0);
            assert!((0..=1500).contains(&d), "{ctx}: v{i} 的开始被挪了 {d} 微秒");
        }
        for tr in &p.tracks {
            assert!(tr.clips.windows(2).all(|w| w[0].end() <= w[1].start), "{ctx}: 同一条轨上重叠了");
        }
        if ordered {
            assert_eq!(p.tracks.iter().filter(|t| t.kind == TrackKind::Video).count(), 1, "{ctx}: 本来就不重叠的不许多开轨道");
            assert!(all_clips(p).iter().zip(&clips).all(|(c, (_, s, _))| c.start == secs(*s as f64 / 1000.0)), "{ctx}: 不重叠的片段开始时间要原样");
        }
    }
}

#[test]
fn leftover_attributes_names_and_link_groups_are_kept() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 5);
        let mut html = String::new();
        let mut want_left: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut links: Vec<(String, Option<String>, Option<String>)> = Vec::new();
        for i in 0..n {
            let mut attrs = format!(r#"id="v{i}" src="assets/m.mp4#t=0,2" at="{}""#, i * 3);
            let mut left = BTreeMap::new();
            for _ in 0..r.range(0, 3) {
                let k = format!("data-{}{}", r.pick(&["a", "bb", "x-y", "中"]), r.range(0, 3));
                if k.contains('中') {
                    continue;
                }
                let v = format!("{}{}", r.pick(&["值", "v ", "a_b", ""]), r.range(0, 99));
                if left.contains_key(&k) {
                    continue;
                }
                attrs.push_str(&format!(r#" {k}="{v}""#));
                left.insert(k, v);
            }
            let name = r.chance(0.5).then(|| format!("名{i}"));
            if let Some(nm) = &name {
                attrs.push_str(&format!(r#" data-name="{nm}""#));
            }
            let link = r.chance(0.5).then(|| format!("L{}", r.range(0, 2)));
            if let Some(l) = &link {
                attrs.push_str(&format!(r#" data-link="{l}""#));
            }
            html.push_str(&format!("<video {attrs}></video>"));
            if !left.is_empty() {
                want_left.insert(format!("v{i}"), left);
            }
            links.push((format!("v{i}"), name, link));
        }
        let imp = import(&film_html("", &format!("<section>{html}</section>")));
        let p = &imp.project;
        let ctx = format!("seed {seed}: {html}");
        let got: BTreeMap<String, BTreeMap<String, String>> = p.meta.get("migrate_leftover").map_or_else(BTreeMap::new, |j| serde_json::from_str(j).unwrap());
        assert_eq!(got, want_left, "{ctx}: 没有对应功能的属性要原样存进 meta");
        assert_eq!(p.meta.get("migrated_from").map(String::as_str), Some("film.html"), "{ctx}");
        for (id, name, link) in &links {
            let c = all_clips(p).into_iter().find(|c| c.name == name.clone().unwrap_or_else(|| id.clone())).unwrap_or_else(|| panic!("{ctx}: 找不到 {id}"));
            assert_eq!(c.link.is_some(), link.is_some(), "{ctx}");
        }
        for a in &links {
            for b in &links {
                if let (Some(la), Some(lb)) = (&a.2, &b.2) {
                    let ca = all_clips(p).into_iter().find(|c| c.name == a.1.clone().unwrap_or_else(|| a.0.clone())).unwrap();
                    let cb = all_clips(p).into_iter().find(|c| c.name == b.1.clone().unwrap_or_else(|| b.0.clone())).unwrap();
                    assert_eq!(ca.link == cb.link, la == lb, "{ctx}: 同一个 data-link 才是同一组");
                }
            }
        }
    }
}

#[test]
fn old_frame_rates_and_motion_blur_settings_convert_exactly_or_are_ignored() {
    const RATES: [(f64, u32, u32); 10] = [(23.976, 24000, 1001), (24.0, 24, 1), (25.0, 25, 1), (29.97, 30000, 1001), (30.0, 30, 1), (48.0, 48, 1), (50.0, 50, 1), (59.94, 60000, 1001), (60.0, 60, 1), (120.0, 120, 1)];
    let dir = tmp("settings");
    std::fs::create_dir_all(dir.join(".openfilm")).unwrap();
    let write = |json: &str| std::fs::write(dir.join(".openfilm/settings.json"), json).unwrap();
    for (rate, n, d) in RATES {
        for step in -9..=9 {
            let v = rate + step as f64 / 1000.0;
            write(&format!(r#"{{"fps": {v}}}"#));
            assert_eq!(yunxin_migrate::convert::old_fps(&dir), Some((rate, Fps::new(n, d))), "fps {v}");
        }
    }
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let v = r.dec(0.0, 200.0);
        write(&format!(r#"{{"fps": {v}}}"#));
        let want = RATES.iter().find(|x| (x.0 - v).abs() < 0.01);
        assert_eq!(yunxin_migrate::convert::old_fps(&dir).map(|x| x.0), want.map(|x| x.0), "seed {seed}: fps {v}");
    }
    for bad in [r#"{"fps": "30"}"#, r#"{"fps": null}"#, r#"{}"#, "not json", r#"{"fps": 29.9}"#, r#"{"fps": 31}"#] {
        write(bad);
        assert_eq!(yunxin_migrate::convert::old_fps(&dir), None, "{bad}");
    }
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let enabled = *r.pick(&["true", "false", "1", "\"true\"", "null"]);
        let samples = *r.pick(&["0", "1", "2", "8", "64", "65", "-3", "7.5", "\"8\""]);
        let shutter = *r.pick(&["0", "0.5", "1", "1.01", "-0.1", "0.25", "\"0.5\""]);
        write(&format!(r#"{{"motionBlur": {{"enabled": {enabled}, "samples": {samples}, "shutter": {shutter}}}}}"#));
        let ok_samples = samples.parse::<u64>().ok().filter(|s| (2..=64).contains(s));
        let ok_shutter = shutter.parse::<f64>().ok().filter(|s| (0.0..=1.0).contains(s));
        let want = (enabled == "true").then_some(()).and(ok_samples).zip(ok_shutter).map(|(a, b)| MotionBlur { samples: a as u32, shutter: b });
        assert_eq!(yunxin_migrate::convert::old_motion_blur(&dir), want, "seed {seed}: enabled={enabled} samples={samples} shutter={shutter}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn junk_input_never_makes_any_reader_panic() {
    let html_pieces = ["<", ">", "&", "&amp;", "\"", "'", "<section>", "</section>", "<video src=\"a.mp4#t=1,", "<img src=\"%E4%B8", "<iframe ", "overrides='[{\"at\"", "style=\"left:", "<style>", "</style>", "@keyframes k {", "}", "{", "中", "文", "\n", " ", "<track kind=captions src=c.vtt>", "<script>", "#t=,", "%", "%zz", "<audio", "-->", "0"];
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let k = r.range(0, 40) as usize;
        let body = junk(&mut r, &html_pieces, k);
        let html = format!("<html><head><meta name=\"viewport\" content=\"width=10, height=0\"></head><body>{body}</body></html>");
        let _ = import(&html);
        let _ = import(&body);
        let k = r.range(0, 30) as usize;
        let c = junk(&mut r, &CSS_PIECES, k);
        let sheet = css::parse_sheet(&c);
        let _ = css::parse_decls(&c);
        let _ = css::parse_color(&c);
        let _ = (css::parse_len(&c, STAGE), css::parse_time(&c), css::parse_angle(&c), css::parse_num_pct(&c));
        let _ = css::selector_matches(&c, "video", "x", &["a".to_string()]);
        let decls = css::parse_decls(&c);
        let mut rep = Report::default();
        let tm = TimeMap { src_in: 0.0, src_out: 2.0, speed: 1.0, reverse: false, len: 2.0 };
        let base = Base { x: 0.0, y: 0.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, adjust: Adjust::default() };
        let _ = style::motion_keys(&decls, &sheet, &base, &tm, STAGE, "t", &mut rep);
        let wide = css::parse_decls(&format!("left: {c}; width: {c}; height: {c}; filter: {c}; clip-path: {c}; border-radius: {c}; animation: {c}"));
        let placed = style::placement(&wide, STAGE, Some(MEDIA), false, "t", &mut rep);
        let _ = style::look(&wide, &placed, STAGE, "t", &mut rep);
        let _ = yunxin_migrate::vtt::parse(&format!("WEBVTT\n\n{c}\n\n{c} --> {c}\n{c}\n"));
        let _ = yunxin_migrate::vtt::parse(&body);
    }
}

fn check_beat_marks(reverse_clips: bool) {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let src_in = r.dec(0.0, 10.0);
        let src_out = ((src_in + r.dec(1.0, 20.0)) * 100.0).round() / 100.0;
        let speed = *r.pick(&[1.0, 2.0, 0.5, 4.0]);
        let reverse = reverse_clips;
        let at = r.dec(0.0, 30.0);
        let beats: Vec<f64> = (0..r.range(1, 6)).map(|_| r.dec(src_in - 2.0, src_out + 2.0).max(0.0)).collect();
        let list = beats.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",");
        let html = film_html("", &format!(r#"<section><video id="v" src="assets/m.mp4#t={src_in},{src_out}" at="{at}" speed="{speed}"{} data-yx-beats="{list}"></video></section>"#, if reverse { " reverse" } else { "" }));
        let imp = import(&html);
        let len = (src_out - src_in) / speed;
        let mut want: Vec<i64> = beats.iter().filter(|b| **b >= src_in && **b <= src_out).map(|b| secs(at + if reverse { (src_out - b) / speed } else { (b - src_in) / speed })).collect();
        want.sort();
        let mut got: Vec<i64> = imp.project.markers.iter().map(|m| m.at).collect();
        got.sort();
        let ctx = format!("seed {seed}: in={src_in} out={src_out} speed={speed} reverse={reverse} at={at} beats={beats:?} len={len}");
        assert_eq!(got.len(), want.len(), "{ctx}");
        for (g, w) in got.iter().zip(&want) {
            assert!((g - w).abs() <= 2, "{ctx}: 标记在 {g}，应在 {w}");
        }
    }
}

#[test]
fn beat_marks_land_on_the_moment_the_beat_plays_for_forward_clips_at_any_speed() {
    check_beat_marks(false);
}

#[test]
fn beat_marks_land_on_the_moment_the_beat_plays_for_reversed_clips() {
    check_beat_marks(true);
}

#[test]
fn style_properties_without_a_new_counterpart_are_named_in_the_report() {
    let unknown = ["z-index", "transform", "margin", "foo-bar", "box-shadow", "mask", "text-shadow", "position", "transition"];
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed);
        let k = *r.pick(&unknown);
        let (v, _, rep) = look_of(&format!("{k}: 1; opacity: 0.5"));
        assert!(lost(&rep).iter().any(|m| m.contains(&format!("样式 {k} 没带过来"))), "seed {seed}: {k}: {:?}", rep.items);
        assert_eq!(v.opacity, 0.5, "seed {seed}: 认得的照常带");
    }
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let (anim, needle) = match r.range(0, 2) {
            0 => ("animation: nope 1s".to_string(), "在样式里找不到 @keyframes".to_string()),
            1 => ("animation: k 1s linear infinite".to_string(), "重复播放".to_string()),
            _ => (format!("animation: k 1s linear {}", r.pick(&["alternate", "alternate-reverse"])), "方向只播一遍".to_string()),
        };
        let tm = TimeMap { src_in: 0.0, src_out: 3.0, speed: 1.0, reverse: false, len: 3.0 };
        let (keys, rep) = motion_of("@keyframes k { from { opacity: 0 } to { opacity: 1 } }", &anim, &tm);
        assert!(rep.items.iter().any(|i| i.msg.contains(&needle)), "seed {seed}: {anim}: {:?}", rep.items);
        if needle.contains("找不到") || needle.contains("重复") {
            assert!(keys.is_empty(), "seed {seed}: {anim} 不能留半截关键帧：{keys:?}");
        }
    }
}

#[test]
fn track_order_main_track_and_magnet_follow_the_old_draft() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 5) as usize;
        let explicit = r.chance(0.5).then(|| r.range(0, n as i64 - 1) as usize);
        let gap = r.chance(0.4);
        let mut html = String::new();
        for i in 0..n {
            let role = if explicit == Some(i) { r#" data-role="main""# } else { "" };
            let first_at = if i == explicit.unwrap_or(n - 1) && gap { "0.5" } else { "0" };
            html.push_str(&format!(r#"<section{role}><video id="a{i}" src="assets/m.mp4#t=0,2" at="{first_at}"></video><video id="b{i}" src="assets/m.mp4#t=0,2" at="{}"></video></section>"#, if gap && i == explicit.unwrap_or(n - 1) { "3.5" } else { "2" }));
        }
        let imp = import(&film_html("", &html));
        let p = &imp.project;
        let ctx = format!("seed {seed}: explicit={explicit:?} gap={gap}");
        let order: Vec<String> = p.tracks.iter().map(|t| t.clips[0].name.clone()).collect();
        let want: Vec<String> = (0..n).rev().map(|i| format!("a{i}")).collect();
        assert_eq!(order, want, "{ctx}: 旧草稿第一条在最上面，新草稿第 0 条在最下面，倒着放");
        let main = p.tracks.iter().find(|t| t.main).unwrap_or_else(|| panic!("{ctx}: 没有主轨"));
        assert_eq!(main.clips[0].name, format!("a{}", explicit.unwrap_or(n - 1)), "{ctx}: 主轨");
        assert_eq!(p.settings.magnet, !gap, "{ctx}: 主轨有空隙就得把磁吸关掉，不然一打开就被补上");
        assert_eq!(imp.report.items.iter().any(|i| i.msg.contains("磁吸")), gap, "{ctx}");
    }
}

#[test]
fn even_wild_input_keeps_the_report_counts_honest() {
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed);
        let specs = soup_specs(&mut r, true);
        let html = soup_render(&specs);
        let imp = import(&html);
        let p = &imp.project;
        let clips = all_clips(p);
        assert_eq!(imp.report.clips, clips.len(), "seed {seed}: 报告里的片段数\n{html}");
        assert_eq!(imp.report.tracks, p.tracks.len(), "seed {seed}: 报告里的轨道数");
        let film_n: usize = specs.iter().map(|s| s.1.len()).sum();
        let dropped = imp.report.items.iter().filter(|i| i.level == Level::丢失 && (i.msg.contains("没导入") || i.msg.contains("没带过来：网页") || i.msg.contains("没带过来：嵌套"))).count();
        assert!(clips.len() <= film_n && film_n - clips.len() <= dropped, "seed {seed}: 旧草稿 {film_n} 个片段，导进来 {}，报告里只交代了 {dropped} 个没导入的", clips.len());
        assert_eq!(p.tracks.iter().filter(|t| t.main).count(), 1, "seed {seed}");
    }
}
