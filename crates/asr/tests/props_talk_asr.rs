
use asr::align::{by_pauses, fill, segments, spread, times_of, words_of_grid, Token};
use asr::text::{hotwords, pair, tokens_of};
use asr::voice::{levels, measure, read_wav, write_wav, Voice, RATE};
use asr::{chars_of_transcript, Job};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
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
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
    fn chance(&mut self, n: i64) -> bool {
        self.range(0, n - 1) == 0
    }
}

const POOL: &str = "我们你他这那个就是然后呃嗯额啊今天车租一二三四五六七八九十块不对说错了的好";
fn han(r: &mut Rng) -> String {
    let p: Vec<char> = POOL.chars().collect();
    r.pick(&p).to_string()
}
fn ms(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
fn tmp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-asr-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}


fn gen_table(r: &mut Rng, n: usize) -> (serde_json::Map<String, serde_json::Value>, Vec<String>) {
    let mut m = serde_json::Map::new();
    let mut tos = vec![];
    for i in 0..n {
        let sfx = if n >= 95 { i.to_string() } else { String::new() };
        let key = format!("错{i}{}", han(r));
        let to = match r.range(0, 9) {
            0 => serde_json::json!(r.range(0, 9)),
            1 => serde_json::json!(""),
            2 => serde_json::json!("  "),
            3 => serde_json::json!(format!("{},{}{sfx}", han(r), han(r))),
            4 => serde_json::json!(format!(" {}{sfx} ", han(r))),
            _ => serde_json::json!(format!("{}{}{sfx}", han(r), han(r))),
        };
        if let Some(s) = to.as_str() {
            tos.push(s.to_string());
        }
        m.insert(key, to);
    }
    (m, tos)
}

fn check_hot(hot: &str, tos: &[String], tag: &str) {
    let mut want: Vec<String> = vec![];
    for t in tos {
        let w = t.replace(',', "").trim().to_string();
        if !w.is_empty() && !want.contains(&w) {
            want.push(w);
        }
    }
    want.truncate(100);
    let got: Vec<&str> = if hot.is_empty() { vec![] } else { hot.split(',').collect() };
    assert_eq!(got, want.iter().map(String::as_str).collect::<Vec<_>>(), "{tag}: hot={hot:?}");
}

#[test]
fn hotwords_are_the_table_targets_deduped_and_comma_free() {
    let d = tmp_dir("hot");
    let f = d.join("w.json");
    for seed in 1..=600u64 {
        let mut r = Rng::new(seed);
        let n = if seed % 25 == 0 { r.range(95, 260) } else { r.range(0, 12) } as usize;
        let (m, tos) = gen_table(&mut r, n);
        std::fs::write(&f, serde_json::Value::Object(m).to_string()).unwrap();
        check_hot(&hotwords(&f), &tos, &format!("seed {seed}"));
    }
    std::fs::write(&f, "[1,2]").unwrap();
    assert_eq!(hotwords(&f), "");
    std::fs::write(&f, "坏的").unwrap();
    assert_eq!(hotwords(&f), "");
    assert_eq!(hotwords(&d.join("没有.json")), "");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn hotwords_follow_the_table_after_it_is_replaced_and_grown() {
    let d = tmp_dir("hot2");
    let f = d.join("w.json");
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let n1 = r.range(0, 6) as usize;
        let (m1, _) = gen_table(&mut r, n1);
        std::fs::write(&f, serde_json::Value::Object(m1).to_string()).unwrap();
        let _ = hotwords(&f);
        let n2 = r.range(0, 6) as usize;
        let (mut m2, mut tos2) = gen_table(&mut r, n2);
        std::fs::write(&f, serde_json::Value::Object(m2.clone()).to_string()).unwrap();
        check_hot(&hotwords(&f), &tos2, &format!("seed {seed} 换表后"));
        let fresh = format!("新店名{seed}");
        m2.insert("新错".into(), serde_json::json!(fresh.clone()));
        tos2.push(fresh.clone());
        std::fs::write(&f, serde_json::Value::Object(m2).to_string()).unwrap();
        let hot = hotwords(&f);
        check_hot(&hot, &tos2, &format!("seed {seed} 加词后"));
        assert!(hot.split(',').any(|w| w == fresh), "seed {seed}: 换表后新加的词没进热词 {hot:?}");
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn the_word_that_must_be_heard_right_is_always_in_the_first_hundred() {
    let d = tmp_dir("hot3");
    let f = d.join("w.json");
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let mut m = serde_json::Map::new();
        m.insert("云新".into(), serde_json::json!("云鑫"));
        for i in 0..r.range(0, 300) {
            m.insert(format!("k{i}"), serde_json::json!(format!("词{i}")));
        }
        std::fs::write(&f, serde_json::Value::Object(m).to_string()).unwrap();
        let hot = hotwords(&f);
        assert!(hot.split(',').next() == Some("云鑫") && hot.split(',').count() <= 100, "seed {seed}");
    }
    std::fs::remove_dir_all(&d).ok();
}



fn tokens_oracle(s: &str) -> Vec<(String, String)> {
    const QUOTES: &str = "“”\"‘’'「」『』《》〈〉()（）[]【】";
    let mut out: Vec<(String, String)> = vec![];
    let mut in_run = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if ('\u{4e00}'..='\u{9fff}').contains(&c) {
                out.push((c.to_string(), String::new()));
                in_run = false;
            } else if in_run {
                out.last_mut().unwrap().0.push(c);
            } else {
                out.push((c.to_string(), String::new()));
                in_run = true;
            }
        } else {
            in_run = false;
            if c.is_whitespace() {
                continue;
            }
            if let Some(l) = out.last_mut() {
                if l.1.is_empty() && !QUOTES.contains(c) {
                    l.1 = c.to_string();
                }
            }
        }
    }
    out
}

#[test]
fn tokens_of_loses_no_letter_and_hangs_one_punct_on_the_previous_token() {
    let alpha: Vec<char> = "我们好a b3，。 、“”（）?!".chars().collect();
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 24);
        let s: String = (0..n).map(|_| *r.pick(&alpha)).collect();
        let toks = tokens_of(&s);
        let want: String = s.chars().filter(|c| c.is_alphanumeric()).collect();
        let got: String = toks.iter().map(|t| t.0.as_str()).collect();
        assert_eq!(got, want, "seed {seed}: {s:?}");
        assert_eq!(toks, tokens_oracle(&s), "seed {seed}: {s:?}");
        for t in &toks {
            assert!(!t.0.is_empty() && t.1.chars().count() <= 1 && !t.1.chars().any(char::is_alphanumeric), "seed {seed}: {t:?}");
        }
    }
}

fn edit_distance(a: &[String], b: &[String]) -> usize {
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i][j] = if i == 0 || j == 0 { i + j } else { (d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1])).min(d[i - 1][j] + 1).min(d[i][j - 1] + 1) };
        }
    }
    d[a.len()][b.len()]
}

#[test]
fn pair_is_an_order_keeping_minimum_edit_alignment() {
    let alpha = ["甲", "乙", "丙"];
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let a: Vec<String> = (0..r.range(0, 9)).map(|_| r.pick(&alpha).to_string()).collect();
        let b: Vec<String> = (0..r.range(0, 9)).map(|_| r.pick(&alpha).to_string()).collect();
        let p = pair(&a, &b);
        assert_eq!(p.len(), a.len());
        let js: Vec<usize> = p.iter().flatten().copied().collect();
        assert!(js.windows(2).all(|w| w[0] < w[1]) && js.iter().all(|&j| j < b.len()), "seed {seed}: {p:?}");
        let subs = p.iter().enumerate().filter(|(i, j)| j.is_some_and(|j| a[*i] != b[j])).count();
        assert_eq!(subs + (a.len() - js.len()) + (b.len() - js.len()), edit_distance(&a, &b), "seed {seed}: a={a:?} b={b:?} -> {p:?}");
        assert!(pair(&a, &a).iter().enumerate().all(|(i, j)| *j == Some(i)), "seed {seed}");
        assert!(pair(&a, &Vec::<String>::new()).iter().all(Option::is_none));
    }
}


#[test]
fn segments_tile_the_audio_within_8_to_20_seconds() {
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed);
        let n = *r.pick(&[0usize, 1, 500, 1999, 2000, 2001, 2800, 4001, 6000]) + r.range(0, 300) as usize;
        let db: Vec<i8> = (0..n).map(|_| -(r.range(0, 100) as i8)).collect();
        let segs = segments(&db);
        assert!(!segs.is_empty(), "seed {seed}");
        assert_eq!(segs[0].0, 0.0);
        assert_eq!(segs.last().unwrap().1, n as f64 / 100.0, "seed {seed}");
        for (i, &(a, b)) in segs.iter().enumerate() {
            assert!(b - a <= 20.0 + 1e-9, "seed {seed}: 第 {i} 段 {} 秒", b - a);
            if i + 1 < segs.len() {
                assert!(b - a >= 8.0 - 1e-9, "seed {seed}: 第 {i} 段太短 {}", b - a);
                assert_eq!(segs[i + 1].0, b, "seed {seed}: 没接上");
            }
        }
    }
}

#[test]
fn segments_cut_where_it_is_quietest() {
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let n = r.range(2100, 9000) as usize;
        let mut db = vec![-20i8; n];
        for s in (900..n).step_by(500) {
            for x in db.iter_mut().skip(s).take(40) {
                *x = -90;
            }
        }
        let segs = segments(&db);
        for w in segs.windows(2) {
            let cut = (w[0].1 * 100.0).round() as usize;
            let near = db[cut.saturating_sub(15)..(cut + 15).min(n)].iter().any(|&d| d == -90);
            assert!(near, "seed {seed}: 切点 {cut} 不在静音坑边上");
        }
    }
}


fn grid(tiers: &[(&str, Vec<(String, f64, f64)>)]) -> String {
    let mut s = format!("File type = \"ooTextFile\"\nObject class = \"TextGrid\"\n\nxmin = 0\nxmax = 99\ntiers? <exists>\nsize = {}\nitem []:\n", tiers.len());
    for (i, (name, ivs)) in tiers.iter().enumerate() {
        s += &format!("    item [{}]:\n        class = \"IntervalTier\"\n        name = \"{name}\"\n        xmin = 0\n        xmax = 99\n        intervals: size = {}\n", i + 1, ivs.len());
        for (k, (t, a, b)) in ivs.iter().enumerate() {
            s += &format!("        intervals [{}]:\n            xmin = {a}\n            xmax = {b}\n            text = \"{}\"\n", k + 1, t.replace('"', "\"\""));
        }
    }
    s
}

#[test]
fn grid_reading_returns_the_words_tier_in_order_without_silence() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let mut t = 0.0;
        let mut ivs = vec![];
        let mut want = vec![];
        for _ in 0..r.range(0, 10) {
            let w = match r.range(0, 5) {
                0 => String::new(),
                1 => r.pick(&["sil", "<eps>", "SP", "spn", "<sil>"]).to_string(),
                2 => format!("{}\"{}", han(&mut r), han(&mut r)),
                _ => han(&mut r),
            };
            let (a, b) = (ms(t), ms(t + r.range(1, 80) as f64 / 100.0));
            t = b;
            let silent = w.trim().is_empty() || ["sil", "<eps>", "sp", "spn", "<sil>"].contains(&w.to_lowercase().as_str());
            if !silent {
                want.push((w.clone(), a, b));
            }
            ivs.push((w, a, b));
        }
        let phones = ("phones", vec![("j".to_string(), 0.0, 1.0)]);
        let words = ("words", ivs);
        let text = if r.chance(2) { grid(&[("phones", phones.1.clone()), words]) } else { grid(&[words, phones]) };
        assert_eq!(words_of_grid(&text), want, "seed {seed}\n{text}");
    }
    assert!(words_of_grid("").is_empty());
}

#[test]
fn times_of_gives_ordered_slots_inside_the_aligned_words() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let mut t = 0.0;
        let words: Vec<(String, f64, f64)> = (0..r.range(0, 8))
            .map(|_| {
                let w: String = (0..r.range(1, 3)).map(|_| han(&mut r)).collect();
                let s = t + r.range(0, 30) as f64 / 100.0;
                let e = s + r.range(0, 60) as f64 / 100.0;
                t = e;
                (w, s, e)
            })
            .collect();
        let texts: Vec<String> = (0..r.range(0, 10)).map(|_| han(&mut r)).collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let out = times_of(&refs, &words);
        assert_eq!(out.len(), texts.len());
        let lo = words.first().map_or(0.0, |w| w.1);
        let hi = words.last().map_or(0.0, |w| w.2);
        let mut last = f64::NEG_INFINITY;
        for t in out.iter().flatten() {
            assert!(t.1 - t.0 >= 0.05 - 1e-9 && t.0 >= lo - 1e-9 && t.1 <= hi + 1e-9, "seed {seed}: {t:?} 不在 [{lo},{hi}]");
            assert!(t.0 >= last - 1e-9, "seed {seed}: 时间倒退");
            last = t.0;
        }
    }
}

fn voice_with(spans: &[(f64, f64)], total: f64) -> Voice {
    let mut m = vec![-20i8; (total / 0.01) as usize + 1];
    for &(a, b) in spans {
        let (a, b) = (((a / 0.01).round() as usize).min(m.len()), ((b / 0.01).round() as usize).min(m.len()));
        if a < b {
            m[a..b].fill(20);
        }
    }
    Voice::new(m)
}

fn tokens_with_some_times(r: &mut Rng, n: usize, a: f64, b: f64) -> Vec<Token> {
    let step = (b - a) / (n.max(1) as f64);
    (0..n)
        .map(|i| {
            let text = if r.chance(4) { "abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij".to_string() } else { han(r) };
            let mut t = Token::new(&text, if r.chance(5) { "，" } else { "" });
            if r.chance(2) {
                t.s = ms(a + step * i as f64);
                t.e = ms(t.s + step * 0.8);
            }
            t
        })
        .collect()
}

#[test]
fn spread_gives_every_token_at_least_ten_milliseconds_even_in_a_tiny_window() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 10) as usize;
        let b = *r.pick(&[0.02f64, 0.05, 0.1, 0.2, 1.0, 5.0]);
        let mut toks: Vec<Token> = (0..n).map(|_| Token::new(&han(&mut r), "")).collect();
        let v = voice_with(&[], b + 1.0);
        spread(&mut toks, 0.0, b, &v);
        for (i, t) in toks.iter().enumerate() {
            assert!(t.s.is_finite() && t.e - t.s >= 0.01 - 1e-9, "seed {seed}: b={b} 第 {i} 个字只有 {} 秒 {toks:?}", t.e - t.s);
        }
    }
}

#[test]
fn fill_and_spread_time_every_token_and_lose_none() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 14) as usize;
        let (a, b) = (0.0, ms(r.range(1, 12) as f64 + 1.0));
        let mut toks = tokens_with_some_times(&mut r, n, a, b);
        let texts: Vec<String> = toks.iter().map(|t| t.t.clone()).collect();
        let spans: Vec<(f64, f64)> = (0..r.range(0, 6)).map(|i| (i as f64 * 1.7 + 0.2, i as f64 * 1.7 + 1.0)).collect();
        let v = voice_with(&spans, b + 1.0);
        fill(&mut toks, a, b, &v);
        assert_eq!(toks.iter().map(|t| t.t.clone()).collect::<Vec<_>>(), texts, "seed {seed}");
        for (i, t) in toks.iter().enumerate() {
            assert!(t.s.is_finite() && t.e.is_finite() && t.e > t.s, "seed {seed}: 第 {i} 个字没时间或为零 {toks:?}");
        }
        let mut sp = tokens_with_some_times(&mut r, n, a, b);
        spread(&mut sp, a, b, &v);
        assert!(sp.iter().all(|t| t.s.is_finite() && t.e > t.s), "seed {seed}: spread {sp:?}");
        assert!(sp.windows(2).all(|w| w[1].s >= w[0].s - 1e-9), "seed {seed}: spread 时间倒退");
    }
}

#[test]
fn by_pauses_never_loses_tokens_and_reports_a_short_reply_instead_of_panicking() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 10) as usize;
        let total = 6.0;
        let spans: Vec<(f64, f64)> = (0..r.range(0, 4)).map(|i| (i as f64 * 1.5 + 0.3, i as f64 * 1.5 + 1.0)).collect();
        let v = voice_with(&spans, total);
        let mut parts = vec![tokens_with_some_times(&mut r, n, 0.0, total)];
        for t in parts[0].iter_mut() {
            t.s = f64::NAN;
            t.e = f64::NAN;
        }
        let texts: Vec<String> = parts[0].iter().map(|t| t.t.clone()).collect();
        let reply_len = r.range(0, 3) as usize;
        let drop_one = r.chance(2);
        let called = std::cell::Cell::new(false);
        let res = by_pauses(&mut parts, &[(0.0, total)], &v, |islands| {
            called.set(true);
            let k = islands.len() - usize::from(drop_one && !islands.is_empty());
            Ok((0..k).map(|_| (0..reply_len).map(|i| texts[i.min(texts.len() - 1)].clone()).collect()).collect())
        });
        assert_eq!(parts[0].iter().map(|t| t.t.clone()).collect::<Vec<_>>(), texts, "seed {seed}");
        if called.get() {
            assert_eq!(res.is_err(), drop_one, "seed {seed}: {res:?}");
        } else {
            assert!(res.is_ok() && parts[0].iter().all(|t| t.s.is_nan()), "seed {seed}");
        }
    }
}


#[test]
fn cloud_words_become_ordered_chars_with_times_inside_their_word() {
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let mut t = 0;
        let mut words = vec![];
        let mut want = String::new();
        for _ in 0..r.range(0, 12) {
            let text = match r.range(0, 5) {
                0 => "iPhone15".to_string(),
                1 => "".to_string(),
                2 => (0..r.range(1, 4)).map(|_| han(&mut r)).collect(),
                _ => han(&mut r),
            };
            let punct = if r.chance(4) { *r.pick(&["，", "。", "?"]) } else { "" };
            let (b, e) = (t, t + r.range(50, 600));
            t = e + r.range(0, 200);
            want += &text;
            words.push(serde_json::json!({"begin_time": b, "end_time": e, "text": text, "punctuation": punct}));
        }
        let v = serde_json::json!({"transcripts": [{"sentences": [{"words": words}]}]});
        let chars = chars_of_transcript(&v);
        let got: String = chars.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(got, want, "seed {seed}: {v}");
        assert!(chars.iter().all(|c| !c.0.is_empty() && c.1 <= c.2 + 1e-9), "seed {seed}: {chars:?}");
        assert!(chars.windows(2).all(|w| w[0].2 <= w[1].1 + 0.0011 && w[0].1 <= w[1].1 + 1e-9), "seed {seed}: 时间倒退或叠在一起 {chars:?}");
        assert!(chars.iter().all(|c| c.3.chars().count() <= 1));
    }
    assert!(chars_of_transcript(&serde_json::json!({})).is_empty());
    assert!(chars_of_transcript(&serde_json::json!({"transcripts": [{"sentences": []}]})).is_empty());
}


fn gen_m(r: &mut Rng, n: usize) -> Vec<i8> {
    let mut m = vec![];
    let mut on = r.chance(2);
    while m.len() < n {
        for _ in 0..r.range(1, 40) {
            m.push(if on { r.range(1, 30) as i8 } else { -(r.range(0, 30) as i8) });
        }
        on = !on;
    }
    m.truncate(n);
    m
}

#[test]
fn voice_quiet_and_on_match_a_brute_force_scan() {
    const HOP: f64 = 0.01;
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 400) as usize;
        let v = Voice::new(gen_m(&mut r, n));
        let secs = n as f64 * HOP;
        let a = ms(r.range(-100, (secs * 1000.0) as i64 + 200) as f64 / 1000.0);
        let b = ms(a + r.range(-50, 1500) as f64 / 1000.0);
        let min = *r.pick(&[0.02, 0.06, 0.15]);
        let lo = ((a / HOP - 1e-6).ceil().max(0.0)) as usize;
        let hi = (((b / HOP + 1e-6).floor().max(0.0)) as usize).min(n);
        let mut want = vec![];
        let mut i = lo;
        while i < hi {
            if v.m[i] > 0 {
                i += 1;
                continue;
            }
            let s = i;
            while i < hi && v.m[i] <= 0 {
                i += 1;
            }
            if (i - s) as f64 * HOP >= min - 1e-9 {
                want.push((s as f64 * HOP, i as f64 * HOP));
            }
        }
        assert_eq!(v.quiet(a, b, min), want, "seed {seed}: a={a} b={b} min={min}");
        let from = (a / HOP).floor().max(0.0) as usize;
        let to = ((b / HOP).ceil().max(0.0) as usize).min(n);
        let cnt = (from..to).filter(|&i| v.m[i] > 0).count() as f64 * HOP;
        assert!((v.on(a, b) - cnt).abs() < 1e-9, "seed {seed}");
        assert!((v.seconds() - secs).abs() < 1e-9);
    }
}

#[test]
fn measure_and_levels_have_the_documented_shape() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 4000) as usize;
        let amp = *r.pick(&[0.0f32, 0.001, 0.3, 1.0]);
        let x: Vec<f32> = (0..n).map(|i| if r.chance(3) { 0.0 } else { amp * ((i as f32) * 0.37).sin() }).collect();
        let (m, l) = (measure(&x), levels(&x));
        assert_eq!((m.len(), l.len()), (n / 160, n / 160), "seed {seed}");
        assert!(l.iter().all(|&d| (-120..=0).contains(&(d as i32))), "seed {seed}: {l:?}");
        assert!(m.iter().all(|&d| (-128..=60).contains(&(d as i32))));
    }
}

#[test]
fn wav_round_trip_is_within_one_step_and_clips_instead_of_wrapping() {
    let d = tmp_dir("wav");
    let f = d.join("a.wav");
    for seed in 1..=150u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 3000) as usize;
        let x: Vec<f32> = (0..n)
            .map(|i| match r.range(0, 9) {
                0 => 1.5,
                1 => -1.5,
                2 => 0.0,
                _ => ((i as f32) * 0.05).sin() * 0.9,
            })
            .collect();
        write_wav(&f, &x).unwrap();
        let y = read_wav(&f).unwrap();
        assert_eq!(y.len(), x.len(), "seed {seed}");
        for (a, b) in x.iter().zip(&y) {
            assert!((a.clamp(-1.0, 32767.0 / 32768.0) - b).abs() <= 1.0 / 32768.0 + 1e-7, "seed {seed}: {a} -> {b}");
        }
        assert_eq!(std::fs::metadata(&f).unwrap().len() as usize, 44 + 2 * n);
    }
    std::fs::remove_dir_all(&d).ok();
    let _ = RATE;
}

#[test]
fn damaged_wav_files_are_refused_or_read_but_never_crash() {
    let d = tmp_dir("wav2");
    let f = d.join("a.wav");
    let x: Vec<f32> = (0..800).map(|i| ((i as f32) * 0.1).sin() * 0.5).collect();
    write_wav(&f, &x).unwrap();
    let good = std::fs::read(&f).unwrap();
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let mut b = good.clone();
        match r.range(0, 3) {
            0 => b.truncate(r.range(0, good.len() as i64) as usize),
            1 => {
                for _ in 0..r.range(1, 4) {
                    let i = r.range(0, 43) as usize;
                    b[i] = r.next() as u8;
                }
            }
            2 => b = (0..r.range(0, 100)).map(|_| r.next() as u8).collect(),
            _ => {
                let i = r.range(40, 43) as usize;
                b[i..i + 1].copy_from_slice(&[0xff]);
            }
        }
        std::fs::write(&f, &b).unwrap();
        let _ = read_wav(&f);
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn cancelling_any_clone_of_a_job_cancels_all_of_them() {
    for n in 1..=8 {
        let jobs: Vec<Job> = std::iter::successors(Some(Job::new()), |j| Some(j.clone())).take(n).collect();
        assert!(jobs.iter().all(|j| !j.cancelled()));
        for k in 0..n {
            let again: Vec<Job> = std::iter::successors(Some(Job::new()), |j| Some(j.clone())).take(n).collect();
            again[k].cancel();
            assert!(again.iter().all(Job::cancelled), "n={n} k={k}");
            again[0].cancel();
        }
    }
}
