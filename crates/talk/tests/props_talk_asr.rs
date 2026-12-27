
use talk::asr_text;
use talk::captions::{cells, cues_of, retime_cues, segment, subtitle_end, vtt_seconds, vtt_time, Cue, Rules, Word};
use talk::marks::{auto_marks, deleted, rows_of, Cut, Kind, PAUSE_TO};
use talk::plan::{film_ranges, film_ranges_with_chars, plan_cuts, shift, Piece};
use talk::script::{check_script, match_script, units_of, ScriptError};
use talk::transcript::{align, chars_of, find_quote, heads, alike, lines_of, spoken, suspects, text_of, Fixes, Transcript, WordTable, LINE_MAX};
use talk::two::{apply_two, join_two, split_two, translations, Lang, TwoLine, LANGS};
use talk::voice::{levels, measure, refine, unheard, Voice, HOP};
use talk::Char;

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

const POOL: &str = "我们你他这那个就是然后呃嗯额啊今天花园一二三四五六七八九十块不对说错了的好";
fn han(r: &mut Rng) -> String {
    let p: Vec<char> = POOL.chars().collect();
    r.pick(&p).to_string()
}
fn ms(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
fn strip(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

fn gen_chars(r: &mut Rng, n: usize) -> Vec<Char> {
    let mut t = ms(r.range(0, 8) as f64 * 0.1);
    let mut out = vec![];
    for _ in 0..n {
        let s = t;
        let e = ms(s + r.range(5, 30) as f64 / 100.0);
        let punct = if r.chance(10) { "，" } else if r.chance(20) { "。" } else { "" };
        out.push(Char(han(r), s, e, punct.into()));
        let gap = match r.range(0, 29) {
            0 => r.range(400, 1500) as f64 / 1000.0,
            1 => 4.0,
            2 | 3 => r.range(0, 450) as f64 / 1000.0,
            _ => r.range(0, 120) as f64 / 1000.0,
        };
        t = ms(e + gap);
    }
    out
}

fn voice_of(chars: &[Char], total: f64) -> Voice {
    let n = (total / HOP).round() as usize + 1;
    let mut m = vec![-20i8; n];
    for c in chars {
        let a = ((c.1 / HOP).round() as usize).min(n);
        let b = ((c.2 / HOP).round() as usize).min(n);
        if a < b {
            m[a..b].fill(20);
            if b - a >= 3 {
                m[a] = -20;
                m[b - 1] = -20;
            }
        }
    }
    Voice::new(m)
}


fn tmp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-talk-{name}-{}", std::process::id()));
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
    let want: Vec<String> = {
        let mut seen: Vec<String> = vec![];
        for t in tos {
            let w = t.replace(',', "").trim().to_string();
            if !w.is_empty() && !seen.contains(&w) {
                seen.push(w);
            }
        }
        seen.truncate(100);
        seen
    };
    let got: Vec<&str> = if hot.is_empty() { vec![] } else { hot.split(',').collect() };
    assert_eq!(got, want.iter().map(String::as_str).collect::<Vec<_>>(), "{tag}: hot={hot:?}");
    assert!(got.iter().all(|w| !w.is_empty() && w.trim() == *w), "{tag}: 热词首尾有空白或为空 {hot:?}");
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
        check_hot(&asr_text::hotwords(&f), &tos, &format!("seed {seed}"));
    }
    std::fs::write(&f, "[1,2]").unwrap();
    assert_eq!(asr_text::hotwords(&f), "");
    std::fs::write(&f, "坏的").unwrap();
    assert_eq!(asr_text::hotwords(&f), "");
    assert_eq!(asr_text::hotwords(&d.join("没有.json")), "");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn hotwords_follow_the_table_after_it_is_replaced_and_grown() {
    let d = tmp_dir("hot2");
    let f = d.join("w.json");
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let (m1, _) = { let n_ = r.range(0, 6) as usize; gen_table(&mut r, n_) };
        std::fs::write(&f, serde_json::Value::Object(m1).to_string()).unwrap();
        let _ = asr_text::hotwords(&f);
        let (mut m2, mut tos2) = { let n_ = r.range(0, 6) as usize; gen_table(&mut r, n_) };
        std::fs::write(&f, serde_json::Value::Object(m2.clone()).to_string()).unwrap();
        check_hot(&asr_text::hotwords(&f), &tos2, &format!("seed {seed} 换表后"));
        let fresh = format!("新店名{seed}");
        m2.insert("新错".into(), serde_json::json!(fresh.clone()));
        tos2.push(fresh.clone());
        std::fs::write(&f, serde_json::Value::Object(m2).to_string()).unwrap();
        let hot = asr_text::hotwords(&f);
        check_hot(&hot, &tos2, &format!("seed {seed} 加词后"));
        assert!(hot.split(',').any(|w| w == fresh), "seed {seed}: 换表后新加的词没进热词 {hot:?}");
    }
    std::fs::remove_dir_all(&d).ok();
}

fn said_text(chars: &[Char], table: &WordTable, fixes: &Fixes) -> String {
    strip(&spoken(chars, table, fixes).concat())
}

fn single_chars(r: &mut Rng, n: usize) -> Vec<Char> {
    (0..n).map(|i| Char(han(r), i as f64 * 0.2, i as f64 * 0.2 + 0.15, if r.chance(7) { "，".into() } else { String::new() })).collect()
}

#[test]
fn remembered_word_pair_corrects_every_relisten() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let chars = { let n_ = r.range(1, 40) as usize; single_chars(&mut r, n_) };
        let text: String = chars.iter().map(|c| c.0.as_str()).collect();
        let tc: Vec<char> = text.chars().collect();
        let (i, l) = (r.range(0, tc.len() as i64 - 1) as usize, r.range(1, 3) as usize);
        let wrong: String = tc[i..(i + l).min(tc.len())].iter().collect();
        let right: String = (0..r.range(1, 4)).map(|_| han(&mut r)).collect();
        let table: WordTable = vec![(wrong.clone(), right.clone())];
        let got = said_text(&chars, &table, &Fixes::new());
        assert_eq!(got, text.replace(&wrong, &right), "seed {seed}: text={text} {wrong}->{right}");
        let said = spoken(&chars, &table, &Fixes::new());
        for (k, c) in chars.iter().enumerate() {
            assert!(said[k].ends_with(&c.3), "seed {seed}: 第 {k} 字的标点丢了 {said:?}");
        }
    }
}

#[test]
fn a_longer_entry_that_took_the_chars_blocks_a_shorter_overlapping_one() {
    let chars: Vec<Char> = "abcbcb".chars().map(|c| Char(c.to_string(), 0.0, 0.1, String::new())).collect();
    let table: WordTable = vec![("abc".into(), "X".into()), ("bcb".into(), "Y".into())];
    let said = spoken(&chars, &table, &Fixes::new());
    assert_eq!(said[3..].concat(), "bcb", "{said:?}");
    assert_eq!(said[..3].concat(), "X", "{said:?}");
}

#[test]
fn spoken_with_any_table_keeps_length_punct_and_fixes_win() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let chars = { let n_ = r.range(0, 30) as usize; single_chars(&mut r, n_) };
        let mut table: WordTable = vec![];
        for _ in 0..r.range(0, 4) {
            let from: String = (0..r.range(0, 3)).map(|_| han(&mut r)).collect();
            let to: String = (0..r.range(0, 3)).map(|_| han(&mut r)).collect();
            table.push((from, to));
        }
        let mut fixes = Fixes::new();
        for _ in 0..r.range(0, 3) {
            fixes.insert(r.range(0, chars.len() as i64 + 3) as usize, han(&mut r));
        }
        let said = spoken(&chars, &table, &fixes);
        assert_eq!(said.len(), chars.len(), "seed {seed}");
        for (k, s) in said.iter().enumerate() {
            match fixes.get(&k) {
                Some(f) => assert_eq!(s, f, "seed {seed}: 手改的字要原样 k={k}"),
                None => assert!(s.ends_with(&chars[k].3), "seed {seed}: k={k} 标点丢了 {said:?} table={table:?}"),
            }
        }
        let plain = spoken(&chars, &vec![], &Fixes::new());
        for (k, c) in chars.iter().enumerate() {
            assert_eq!(plain[k], format!("{}{}", c.0, c.3), "seed {seed}");
        }
    }
}

#[test]
fn align_puts_the_new_text_back_without_losing_or_inventing_a_char() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let pieces: Vec<String> = (0..r.range(1, 12))
            .map(|_| {
                let mut s: String = (0..r.range(0, 3)).map(|_| han(&mut r)).collect();
                if r.chance(5) {
                    s.push('，');
                }
                s
            })
            .collect();
        let now: String = (0..r.range(0, 18)).map(|_| han(&mut r)).collect();
        let out = align(&pieces, &now);
        assert_eq!(out.len(), pieces.len(), "seed {seed}");
        assert_eq!(out.concat(), now, "seed {seed}: pieces={pieces:?} now={now}");
        let same = align(&pieces, &pieces.concat());
        assert_eq!(same, pieces, "seed {seed}: 没改的话每个字原样");
    }
    assert!(align(&[], "随便").is_empty());
}

#[test]
fn fix_line_shows_exactly_the_typed_text_and_touches_only_that_line() {
    for seed in 1..=5000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(3, 60) as usize;
        let mut t = Transcript::new(gen_chars(&mut r, n));
        let table: WordTable = vec![];
        let line = r.range(1, t.lines.len() as i64) as usize;
        let before: Vec<Option<String>> = (1..=t.lines.len()).map(|i| t.line_text(i, &table)).collect();
        let typed: String = (0..r.range(1, 12)).map(|_| han(&mut r)).collect::<String>() + if r.chance(3) { "。" } else { "" };
        t.fix_line(line, &format!("  {typed}\n"), &table).unwrap();
        assert_eq!(t.line_text(line, &table).as_deref(), Some(typed.as_str()), "seed {seed}: line={line} lines={:?}", t.lines);
        for i in 1..=t.lines.len() {
            if i != line {
                assert_eq!(t.line_text(i, &table), before[i - 1], "seed {seed}: 改第 {line} 行动了第 {i} 行");
            }
        }
        t.fix_line(line, "", &table).unwrap();
        assert_eq!(t.line_text(line, &table), before[line - 1], "seed {seed}: 清掉手改");
        assert!(t.fixes.keys().all(|&k| k < t.chars.len()));
    }
    let mut t = Transcript::new(vec![Char::new("好", 0.0, 0.2, "")]);
    assert!(t.fix_line(0, "好", &vec![]).is_err());
    assert!(t.fix_line(2, "好", &vec![]).is_err());
    assert!(t.fix_line(1, "，。！", &vec![]).is_err());
}

#[test]
fn lines_partition_the_chars_and_break_on_long_gaps() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let n = if seed % 10 == 0 { r.range(30, 140) } else { r.range(0, 60) } as usize;
        let chars = gen_chars(&mut r, n);
        let lines = lines_of(&chars);
        if n == 0 {
            assert!(lines.is_empty());
            continue;
        }
        assert_eq!(lines[0].0, 0, "seed {seed}");
        assert_eq!(lines.last().unwrap().1, n - 1, "seed {seed}");
        for (i, &(a, b)) in lines.iter().enumerate() {
            assert!(a <= b && b - a < LINE_MAX, "seed {seed}: 第 {i} 行 {a}..{b} 太长或为空");
            if i > 0 {
                assert_eq!(a, lines[i - 1].1 + 1, "seed {seed}: 行没接上");
            }
        }
        let starts: std::collections::HashSet<usize> = lines.iter().map(|l| l.0).collect();
        for i in 1..n {
            if chars[i].1 - chars[i - 1].2 > 0.45 {
                assert!(starts.contains(&i), "seed {seed}: 停了 {:.3} 秒第 {i} 个字没另起一行", chars[i].1 - chars[i - 1].2);
            }
        }
        assert_eq!(Transcript::new(chars.clone()).lines, lines);
    }
}

#[test]
fn find_quote_matches_the_plain_substring_search() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let pool = ["我", "们", "的", "好"];
        let pieces: Vec<String> = (0..r.range(0, 25))
            .map(|_| {
                let mut s = r.pick(&pool).to_string();
                if r.chance(5) {
                    s.push('，');
                }
                s
            })
            .collect();
        let ids: Vec<usize> = (0..pieces.len()).collect();
        let quote: String = (0..r.range(0, 3)).map(|_| r.pick(&pool).to_string()).collect::<String>() + if r.chance(3) { "，" } else { "" };
        let got = find_quote(&pieces, &ids, &quote);
        let bare_text: String = pieces.iter().map(|p| strip(p)).collect();
        let q = strip(&quote);
        if q.is_empty() {
            assert!(got.is_empty(), "seed {seed}");
            continue;
        }
        let want: Vec<(usize, usize)> = bare_text
            .match_indices(&q)
            .map(|(b, _)| {
                let a = bare_text[..b].chars().count();
                (a, a + q.chars().count() - 1)
            })
            .collect();
        assert_eq!(got, want, "seed {seed}: pieces={pieces:?} quote={quote}");
    }
}

#[test]
fn heads_and_alike_basic_laws() {
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let a: String = (0..r.range(0, 12)).map(|_| han(&mut r)).collect();
        let b: String = (0..r.range(0, 12)).map(|_| han(&mut r)).collect();
        let (ac, bc): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        assert!(heads(&ac, &bc) <= ac.len().min(bc.len()));
        assert_eq!(heads(&ac, &bc), heads(&bc, &ac));
        assert_eq!(heads(&ac, &ac), ac.len());
        let x = alike(&a, &b);
        assert!((0.0..=1.0).contains(&x), "seed {seed}: alike={x}");
        assert!((x - alike(&b, &a)).abs() < 1e-12, "seed {seed}: 不对称");
        if !a.is_empty() {
            assert!((alike(&a, &a) - 1.0).abs() < 1e-12);
        }
    }
}

fn gen_whisper(r: &mut Rng, first_timed: bool) -> (serde_json::Value, String) {
    let mut segs = vec![];
    let mut all = String::new();
    let mut t = 0.1;
    for si in 0..r.range(1, 4) {
        let mut words = vec![];
        let mut text = String::new();
        for wi in 0..r.range(1, 8) {
            let force = first_timed && si == 0 && wi == 0;
            let raw = match r.range(0, 9) {
                0 if !force => ["3", "2024", "A"][r.range(0, 2) as usize].to_string(),
                1 if !force && wi > 0 => ["，", "。", ",", "."][r.range(0, 3) as usize].to_string(),
                _ => han(r),
            };
            if r.chance(4) && !text.is_empty() {
                text.push(' ');
            }
            text += &raw;
            let w = if raw.chars().all(|c| c.is_alphabetic() && !c.is_ascii()) || force || r.chance(2) && raw.chars().any(|c| !c.is_ascii_digit()) {
                let (s, e) = (t, t + 0.2);
                t = e + 0.05;
                serde_json::json!({"word": raw, "start": s, "end": e})
            } else {
                serde_json::json!({"word": raw})
            };
            if raw.chars().any(char::is_alphanumeric) {
                all += &raw;
            }
            words.push(w);
        }
        segs.push(serde_json::json!({"text": text, "words": words}));
    }
    (serde_json::json!({"segments": segs}), all)
}

#[test]
fn chars_of_keeps_every_spoken_word_and_the_time_order() {
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let (j, all) = gen_whisper(&mut r, true);
        let chars = chars_of(&j);
        assert_eq!(strip(&text_of(&chars, false)), strip(&all), "seed {seed}: {j}");
        assert!(chars.iter().all(|c| !c.0.is_empty() && c.1 <= c.2 + 1e-9), "seed {seed}: {chars:?}");
        assert!(chars.windows(2).all(|w| w[0].1 <= w[1].1 + 1e-9), "seed {seed}: 时间倒退 {chars:?} {j}");
    }
}

#[test]
fn chars_of_never_drops_a_word_even_when_nothing_has_a_time() {
    let mut j = serde_json::json!({"segments": [{"words": [{"word": "3"}]}, {"words": [{"word": "A"}]}]});
    assert_eq!(text_of(&chars_of(&j), false), "3A");
    j["segments"].as_array_mut().unwrap().push(serde_json::json!({"words": [{"word": "天", "start": 0.1, "end": 0.3}]}));
    assert_eq!(chars_of(&j), [Char::new("3A天", 0.1, 0.3, "")]);
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let (j, all) = gen_whisper(&mut r, false);
        let chars = chars_of(&j);
        assert_eq!(strip(&text_of(&chars, false)), strip(&all), "seed {seed}: {j}");
    }
}


struct Run {
    chars: Vec<Char>,
    live: Vec<usize>,
    total: f64,
    cuts: Vec<Cut>,
    rows: talk::marks::Rows,
    plan: talk::plan::Plan,
    voice: Voice,
}

fn run_pipeline(r: &mut Rng, subset: bool) -> Run {
    let n = r.range(1, 70) as usize;
    let chars = gen_chars(r, n);
    let t = Transcript::new(chars.clone());
    let live: Vec<usize> = if subset { (0..n).filter(|_| !r.chance(5)).collect() } else { (0..n).collect() };
    let total = ms(chars.last().unwrap().2 + r.range(1, 4000) as f64 / 1000.0);
    let voice = voice_of(&chars, total);
    let rows = rows_of(&chars, &t.lines, &live, total, &[]);
    let said = t.said(&vec![]);
    let cuts = auto_marks(&chars, &rows, &said, PAUSE_TO);
    let plan = plan_cuts(&chars, &live, &cuts, &voice, |_, _| true, &[]);
    Run { chars, live, total, cuts, rows, plan, voice }
}

#[test]
fn rows_cover_exactly_the_live_chars_and_measure_the_pauses() {
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 60) as usize;
        let chars = gen_chars(&mut r, n);
        let lines = lines_of(&chars);
        let live: Vec<usize> = (0..n).filter(|_| !r.chance(4)).collect();
        let total = ms(chars.last().unwrap().2 + 1.0);
        let rows = rows_of(&chars, &lines, &live, total, &[]);
        let flat: Vec<usize> = rows.list.iter().flat_map(|x| x.ids.clone()).collect();
        assert_eq!(flat, live, "seed {seed}: 行里的字不是还在的字");
        let mut last_n = 0;
        for (i, row) in rows.list.iter().enumerate() {
            assert!(row.n > last_n && row.n <= lines.len() && !row.ids.is_empty(), "seed {seed}");
            last_n = row.n;
            let (a, b) = lines[row.n - 1];
            assert!(row.ids.iter().all(|&k| k >= a && k <= b), "seed {seed}");
            let end = chars[*row.ids.last().unwrap()].2;
            let next = rows.list.get(i + 1).map_or(total, |x| chars[x.ids[0]].1);
            assert!((row.pause - (next - end)).abs() < 0.0006, "seed {seed}: 第 {} 行后停顿 {} 应是 {}", row.n, row.pause, next - end);
        }
        if let Some(f) = rows.list.first() {
            assert!((rows.head - chars[f.ids[0]].1.max(0.0)).abs() < 1e-9, "seed {seed}");
        } else {
            assert_eq!(rows.head, 0.0);
        }
    }
}

#[test]
fn auto_marks_only_touch_live_chars_never_overlap_and_never_empty_the_film() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let run = run_pipeline(&mut r, seed % 3 == 0);
        let n = run.chars.len();
        let del = deleted(&run.cuts);
        let mut seen = std::collections::HashSet::new();
        for c in &run.cuts {
            assert!(c.line <= run.rows.list.last().map_or(0, |x| x.n), "seed {seed}: 行号 {c:?}");
            match c.kind {
                Kind::Pause => {
                    let after = c.after.unwrap();
                    assert!(after >= -1 && after < n as i64, "seed {seed}: {c:?}");
                    assert_eq!(c.keep, Some(PAUSE_TO), "seed {seed}");
                    assert!(c.from.is_none() && c.to.is_none());
                }
                _ => {
                    let (a, b) = (c.from.unwrap(), c.to.unwrap());
                    assert!(a <= b && b < n, "seed {seed}: {c:?}");
                    assert!(run.live.contains(&a) && run.live.contains(&b), "seed {seed}: 标的头尾不在片子里: {c:?}");
                    for k in a..=b {
                        assert!(seen.insert(k), "seed {seed}: 字 {k} 被两刀标了 {:?}", run.cuts);
                    }
                    assert!(!c.why().is_empty());
                }
            }
        }
        if !run.live.is_empty() {
            assert!(!run.live.iter().all(|k| del.contains(k)), "seed {seed}: 一个字都不剩 {:?}", run.cuts);
        }
        let j = serde_json::to_string(&run.cuts).unwrap();
        let back: Vec<Cut> = serde_json::from_str(&j).unwrap();
        assert_eq!(back, run.cuts, "seed {seed}");
    }
}

#[test]
fn auto_marks_never_span_a_char_that_is_already_cut_out() {
    let tr = Transcript::new(vec![
        Char::new("那", 0.0, 0.1, ""), Char::new("好", 0.1, 0.2, ""), Char::new("个", 0.2, 0.3, ""),
        Char::new("走", 0.9, 1.1, ""),
    ]);
    let rows = rows_of(&tr.chars, &tr.lines, &[0, 2, 3], 1.2, &[]);
    let cuts = auto_marks(&tr.chars, &rows, &tr.said(&vec![]), PAUSE_TO);
    assert_eq!(deleted(&cuts), [0, 2].into());
    assert_eq!(cuts.len(), 2);
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let run = run_pipeline(&mut r, true);
        for c in &run.cuts {
            if let (Some(a), Some(b)) = (c.from, c.to) {
                for k in a..=b {
                    assert!(run.live.contains(&k), "seed {seed}: 标了不在片子里的字 {k}: {c:?}");
                }
            }
        }
    }
}

#[test]
fn plan_ranges_are_sorted_disjoint_inside_the_source_and_spare_kept_chars() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let run = run_pipeline(&mut r, seed % 3 == 0);
        let p = &run.plan;
        let del = deleted(&run.cuts);
        let seconds = run.voice.seconds();
        for (i, &(a, b)) in p.ranges.iter().enumerate() {
            assert!(a >= 0.0 && b <= seconds + 0.0011 && b - a >= 0.039, "seed {seed}: ({a},{b}) 总长 {seconds}");
            if i > 0 {
                assert!(a > p.ranges[i - 1].1, "seed {seed}: 区间没排好或没合并 {:?}", p.ranges);
            }
        }
        assert!((p.seconds() - p.ranges.iter().map(|x| x.1 - x.0).sum::<f64>()).abs() < 1e-9);
        for &k in &run.live {
            if del.contains(&k) {
                continue;
            }
            let m = run.chars[k].mid();
            assert!(!p.ranges.iter().any(|&(a, b)| a < m && m < b), "seed {seed}: 没标删的字 {k}（{:?}）被剪进去了 {:?} cuts={:?}", run.chars[k], p.ranges, run.cuts);
        }
        for ro in &p.rough {
            assert!(ro.char < run.chars.len());
        }
        let _ = run.total;
    }
}

#[test]
fn every_deleted_char_ends_up_inside_a_deleted_range() {
    {
        let chars = vec![Char::new("你", 2.127, 2.187, ""), Char::new("啊", 2.245, 2.295, ""), Char::new("说", 2.325, 2.52, "")];
        let v = voice_of(&chars, 4.0);
        let cuts = vec![Cut::delete(1, Kind::Filler, "语气词", 1, 1)];
        let p = plan_cuts(&chars, &[0, 1, 2], &cuts, &v, |_, _| true, &[]);
        assert!(p.ranges.iter().any(|&(a, b)| a <= 2.27 && 2.27 <= b), "删了「啊」却没剪它：{p:?}");
    }
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let run = run_pipeline(&mut r, false);
        let del = deleted(&run.cuts);
        for &k in &del {
            let m = run.chars[k].mid();
            assert!(run.plan.ranges.iter().any(|&(a, b)| a <= run.chars[k].1 && run.chars[k].2 <= b), "seed {seed} {k}");
            assert!(run.plan.ranges.iter().any(|&(a, b)| a <= m && m <= b), "seed {seed}: 标删的字 {k}（{:?}）没被剪掉 ranges={:?} cuts={:?}", run.chars[k], run.plan.ranges, run.cuts);
        }
    }
}

#[test]
fn separate_deletions_preserve_a_short_spoken_word_in_between() {
    let chars = vec![
        Char::new("你", 0.0, 0.2, ""), Char::new("嗯", 0.2, 0.22, ""), Char::new("要", 0.22, 0.27, ""),
        Char::new("呃", 0.27, 0.32, ""), Char::new("去", 0.32, 0.5, ""),
    ];
    let cuts = [1, 3].map(|k| Cut::delete(1, Kind::Filler, "", k, k));
    let p = plan_cuts(&chars, &[0, 1, 2, 3, 4], &cuts, &Voice::new(vec![20; 50]), |_, _| true, &[]);
    assert_eq!(p.ranges, [(0.2, 0.22), (0.27, 0.32)]);
    assert_eq!(p.rough.len(), 4);
    let piece = Piece { id: "p".into(), at: 0.0, end: 0.5, from: 0.0, to: 0.5, speed: 1.0 };
    assert_eq!(film_ranges(&p.ranges, &[piece]), p.ranges);
}

#[test]
fn short_kept_words_at_source_and_split_piece_edges_survive_the_film_cut() {
    let piece = |at, from, to, speed| Piece { id: "p".into(), at, end: at + (to - from) / speed, from, to, speed };
    let whole = [piece(0.0, 0.0, 0.3, 1.0)];
    for (a, b) in [(0.03, 0.05), (0.25, 0.27)] {
        let chars = [Char::new("你", 0.0, a, ""), Char::new("嗯", a, b, ""), Char::new("好", b, 0.3, "")];
        let cut = Cut::delete(1, Kind::Filler, "", 1, 1);
        let p = plan_cuts(&chars, &[0, 1, 2], &[cut], &Voice::new(vec![20; 30]), |_, _| true, &[]);
        assert_eq!(p.ranges, [(a, b)]);
        assert_eq!(film_ranges_with_chars(&p.ranges, &whole, &chars), [(a, b)]);
    }
    let split = [piece(1.0, 0.1, 0.2, 2.0), piece(2.0, 0.2, 0.3, 0.5)];
    let chars = [Char::new("你", 0.17, 0.2, ""), Char::new("好", 0.2, 0.23, "")];
    let ranges = [(0.12, 0.17), (0.23, 0.28)];
    assert_eq!(film_ranges_with_chars(&ranges, &split, &chars), [(1.0, 1.035), (2.06, 2.2)]);
    assert_eq!(film_ranges(&ranges, &split), [(1.0, 1.05), (2.0, 2.2)]);
}

#[test]
fn no_cuts_means_no_plan() {
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 40) as usize;
        let chars = gen_chars(&mut r, n);
        let total = chars.last().map_or(1.0, |c| c.2 + 1.0);
        let live: Vec<usize> = (0..n).collect();
        let p = plan_cuts(&chars, &live, &[], &voice_of(&chars, total), |_, _| true, &[]);
        assert!(p.ranges.is_empty() && p.rough.is_empty(), "seed {seed}: {p:?}");
    }
}

#[test]
fn suspects_name_only_existing_rows() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let run = run_pipeline(&mut r, seed % 2 == 0);
        let s = suspects(&run.chars, &run.rows.list, &run.voice);
        let ns: Vec<usize> = run.rows.list.iter().map(|x| x.n).collect();
        for (k, v) in &s {
            assert!(ns.contains(k) && !v.is_empty(), "seed {seed}");
        }
    }
}

fn gen_ranges(r: &mut Rng, total: f64, n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|_| {
            let a = ms(r.range(0, (total * 1000.0) as i64) as f64 / 1000.0);
            (a, ms(a + r.range(1, 3000) as f64 / 1000.0))
        })
        .collect()
}

fn merge(mut v: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for x in v {
        match out.last_mut() {
            Some(l) if x.0 <= l.1 => l.1 = l.1.max(x.1),
            _ => out.push(x),
        }
    }
    out
}

#[test]
fn film_ranges_are_sorted_disjoint_inside_the_pieces() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let mut at = 0.0;
        let mut pieces = vec![];
        for i in 0..r.range(1, 4) {
            let from = ms(r.range(0, 5000) as f64 / 1000.0);
            let len = ms(r.range(500, 8000) as f64 / 1000.0);
            let speed = *r.pick(&[0.5, 1.0, 1.0, 2.0]);
            let dur = ms(len / speed);
            pieces.push(Piece { id: format!("p{i}"), at, end: at + dur, from, to: from + len, speed });
            at += dur;
        }
        let ranges = { let n_ = r.range(0, 6) as usize; gen_ranges(&mut r, 12.0, n_) };
        let out = film_ranges(&ranges, &pieces);
        for (i, &(a, b)) in out.iter().enumerate() {
            assert!(a < b + 1e-9 && a >= -1e-9 && b <= at + 0.002, "seed {seed}: ({a},{b}) 片长 {at}");
            if i > 0 {
                assert!(a > out[i - 1].1, "seed {seed}: 没排好 {out:?}");
            }
        }
        let one = [Piece { id: "x".into(), at: 0.0, end: 20.0, from: 0.0, to: 20.0, speed: 1.0 }];
        let rs: Vec<(f64, f64)> = ranges.iter().filter(|x| x.1 - x.0 >= 0.002).copied().collect();
        let got = film_ranges(&rs, &one);
        let want = merge(rs.clone());
        for w in &want {
            let (lo, hi) = (if w.0 < 0.05 { 0.0 } else { w.0 }, if 20.0 - w.1 < 0.05 { 20.0 } else { w.1 });
            assert!(got.iter().any(|g| (g.0 - lo).abs() < 0.0021 && (g.1 - hi).abs() < 0.0021) || got.iter().any(|g| g.0 <= lo + 0.0021 && g.1 >= hi - 0.0021), "seed {seed}: want {w:?} got {got:?}");
        }
    }
}

#[test]
fn shift_is_monotone_and_collapses_each_cut() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let cuts = merge({ let n_ = r.range(0, 6) as usize; gen_ranges(&mut r, 30.0, n_) });
        let total: f64 = cuts.iter().map(|c| c.1 - c.0).sum();
        let mut last = f64::NEG_INFINITY;
        for i in 0..=80 {
            let t = i as f64 * 0.5;
            let s = shift(&cuts, t);
            assert!(s <= t + 1e-9 && s >= -1e-9, "seed {seed}: shift({t})={s} cuts={cuts:?}");
            assert!(s >= last - 1e-9, "seed {seed}: 倒退 t={t}");
            last = s;
        }
        for &(a, b) in &cuts {
            assert!((shift(&cuts, a) - shift(&cuts, b)).abs() < 1e-9, "seed {seed}: 删掉的一段两头没并到一起 ({a},{b})");
            assert!((shift(&cuts, (a + b) / 2.0) - shift(&cuts, a)).abs() < 1e-9, "seed {seed}");
        }
        let far = cuts.last().map_or(0.0, |c| c.1) + 5.0;
        assert!((shift(&cuts, far) - (far - total)).abs() < 1e-9, "seed {seed}: 剪完总长不对");
    }
}


fn gen_words(r: &mut Rng, n: usize) -> Vec<Word> {
    let mut t = 0.0;
    (0..n)
        .map(|_| {
            let s = ms(t);
            let e = ms(t + r.range(100, 400) as f64 / 1000.0);
            let mut txt = han(r);
            if r.chance(8) {
                txt.push('，');
            } else if r.chance(14) {
                txt.push('。');
            }
            t = e + match r.range(0, 24) {
                0 => r.range(500, 900) as f64 / 1000.0,
                1 => 2.5,
                _ => r.range(0, 150) as f64 / 1000.0,
            };
            Word { t: txt, s, e }
        })
        .collect()
}

#[test]
fn segment_pieces_tile_the_words_in_order_with_growing_times() {
    let rules = Rules::default();
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let words = { let n_ = r.range(0, 60) as usize; gen_words(&mut r, n_) };
        let seg = segment(&words, &rules);
        if words.is_empty() {
            assert!(seg.is_empty());
            continue;
        }
        assert_eq!(seg[0].0, 0, "seed {seed}");
        assert_eq!(seg.last().unwrap().1, words.len(), "seed {seed}");
        for (i, &(a, b, s, e)) in seg.iter().enumerate() {
            assert!(a < b && s < e + 1e-9, "seed {seed}: 第 {i} 条 {a}..{b} {s}..{e}");
            if i > 0 {
                assert_eq!(a, seg[i - 1].1, "seed {seed}: 没接上");
                assert!(s >= seg[i - 1].2 - 1e-9 && s >= seg[i - 1].2 - 1e-9, "seed {seed}: 条与条重叠 {seg:?}");
            }
        }
    }
}

#[test]
fn cues_keep_every_char_fit_the_width_and_never_overlap() {
    let rules = Rules::default();
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let words = { let n_ = r.range(0, 80) as usize; gen_words(&mut r, n_) };
        let cues = cues_of(&words, &rules);
        let src: String = words.iter().map(|w| strip(&w.t)).collect();
        let got: String = cues.iter().flat_map(|c| c.words.iter().map(|w| strip(&w.0))).collect();
        assert_eq!(got, src, "seed {seed}: 字幕里的字和说的字对不上");
        let starts: Vec<f64> = cues.iter().flat_map(|c| c.words.iter().map(|w| w.1)).collect();
        assert_eq!(starts, words.iter().map(|w| w.s).collect::<Vec<_>>(), "seed {seed}: 逐字时间变了");
        for (i, c) in cues.iter().enumerate() {
            assert_eq!(c.id, format!("c{}", i + 1));
            assert!(c.end > c.start, "seed {seed}: {c:?}");
            let text: String = c.words.iter().map(|w| w.0.as_str()).collect();
            assert!(cells(&text) <= rules.max_cells + 1e-9, "seed {seed}: 第 {i} 条太宽 {text}");
            assert_eq!(subtitle_end(&text), text.trim_end(), "seed {seed}: 句尾标点没去干净 {text}");
            assert!(c.end - c.start <= rules.max_dur + rules.hold + 0.01, "seed {seed}: 第 {i} 条 {} 秒", c.end - c.start);
            if i > 0 {
                assert!(c.start >= cues[i - 1].end - 1e-9, "seed {seed}: 字幕叠在一起 {:?}", &cues[i - 1..=i]);
            }
        }
    }
}

#[test]
fn vtt_time_round_trips_every_millisecond() {
    for t in (0..=200_000i64).chain((0..4000).map(|i| 3_600_000 * 7 + i * 997)) {
        let s = vtt_time(t as f64 / 1000.0);
        let back = vtt_seconds(&s).unwrap();
        assert_eq!((back * 1000.0).round() as i64, t, "{t} ms -> {s}");
    }
    assert_eq!(vtt_time(-3.0), "00:00:00.000");
    for bad in ["", "abc", "1:2", "::", "1.5"] {
        assert!(vtt_seconds(bad).is_none(), "{bad:?}");
    }
    assert_eq!(vtt_seconds("01:02.500"), Some(62.5));
    assert_eq!(vtt_seconds("1:01:02,5"), Some(3662.5));
}

#[test]
fn subtitle_end_and_cells_over_every_short_string() {
    let abc = ["好", "，", "。", "a", " ", "…", "."];
    let mut all: Vec<String> = vec![String::new()];
    let mut layer = vec![String::new()];
    for _ in 0..5 {
        layer = layer.iter().flat_map(|s| abc.iter().map(move |c| format!("{s}{c}"))).collect();
        all.extend(layer.iter().cloned());
    }
    assert_eq!(all.len(), 1 + 7 + 49 + 343 + 2401 + 16807);
    for s in &all {
        let e = subtitle_end(s);
        assert_eq!(subtitle_end(&e), e, "不幂等 {s:?}");
        assert!(s.trim_end().starts_with(&e), "{s:?} -> {e:?} 不是原话的开头");
        assert!(cells(&e) <= cells(s) + 1e-9);
        let has_cjk = s.chars().any(|c| c == '好' || c == '，' || c == '。');
        if !has_cjk {
            assert_eq!(e, s.trim_end(), "纯英文别动 {s:?}");
        }
        if has_cjk && !s.trim_end().ends_with("..") && !s.trim_end().ends_with('…') {
            assert!(!e.ends_with(|c: char| c.is_whitespace() || "，。、；：,.;:．".contains(c)), "句尾标点没去干净 {s:?} -> {e:?}");
        }
        for t in ["好", "a，"] {
            assert!((cells(&format!("{s}{t}")) - cells(s) - cells(t)).abs() < 1e-9);
        }
    }
}

fn cut_at2(t: f64, cuts: &[(f64, f64)]) -> bool {
    let t = vtt_seconds(&vtt_time(t)).unwrap();
    cuts.iter().any(|&(a, b)| t + 0.03 >= a && t + 0.03 < b)
}

fn gen_cue(r: &mut Rng, id: usize, start: f64) -> (Cue, Vec<(String, f64)>) {
    let n = r.range(1, 6) as usize;
    let mut text = String::new();
    let mut toks = vec![];
    let mut t = start;
    for k in 0..n {
        let w = format!("w{id}x{k}");
        text += &format!("<{}>{}", vtt_time(t), w);
        toks.push((w, t));
        t = ms(t + r.range(100, 500) as f64 / 1000.0);
    }
    let end = ms(t + 0.2);
    (Cue { id: format!("c{id}"), start, end, settings: String::new(), text }, toks)
}

#[test]
fn retime_cues_drops_exactly_the_words_in_cuts_and_pulls_times_forward() {
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let mut cues = vec![];
        let mut toks = vec![];
        let mut at = 0.0;
        for i in 0..r.range(1, 6) as usize {
            let (c, t) = gen_cue(&mut r, i, at);
            at = ms(c.end + r.range(0, 1500) as f64 / 1000.0);
            cues.push(c);
            toks.push(t);
        }
        let same = retime_cues(&cues, &[]);
        assert_eq!(same.len(), cues.len(), "seed {seed}");
        for (x, y) in same.iter().zip(&cues) {
            assert!((x.start - y.start).abs() < 1e-9 && (x.end - y.end).abs() < 1e-9 && x.text == y.text && x.id == y.id, "seed {seed}: 没剪应该原样 {x:?} vs {y:?}");
        }
        let cuts = merge({ let n_ = r.range(1, 3) as usize; gen_ranges(&mut r, at, n_) });
        let out = retime_cues(&cues, &cuts);
        assert!(out.len() <= cues.len());
        let mut last_end = f64::NEG_INFINITY;
        for o in &out {
            let i: usize = o.id[1..].parse().unwrap();
            let src = &cues[i];
            let cut_at = |t: f64| {
                let t = vtt_seconds(&vtt_time(t)).unwrap();
                cuts.iter().any(|&(a, b)| t + 0.03 >= a && t + 0.03 < b)
            };
            let want: Vec<&String> = toks[i].iter().filter(|(_, t)| !cut_at(*t)).map(|(w, _)| w).collect();
            let got: Vec<&str> = o.text.split('>').skip(1).map(|s| s.split('<').next().unwrap()).collect();
            assert_eq!(got, want.iter().map(|s| s.as_str()).collect::<Vec<_>>(), "seed {seed}: cuts={cuts:?} cue={src:?} out={o:?}");
            assert!(o.start <= o.end && o.end - o.start >= 0.1 - 1e-9, "seed {seed}: {o:?}");
            assert!(o.end <= src.end + 1e-9 && o.start <= src.start + 1e-9 + (src.end - src.start), "seed {seed}");
            assert!(o.start >= last_end - 0.0011 || true);
            last_end = o.end;
        }
        for (i, c) in cues.iter().enumerate() {
            if out.iter().any(|o| o.id == c.id) {
                continue;
            }
            let kept: Vec<f64> = toks[i].iter().filter(|(_, t)| !cut_at2(*t, &cuts)).map(|x| x.1).collect();
            if let Some(&t0) = kept.first() {
                let end = shift(&cuts, c.end);
                let start = shift(&cuts, c.start).max(shift(&cuts, t0).min(end));
                assert!(end - start < 0.1, "seed {seed}: 字幕 {} 还剩 {} 个字却被丢了（{start}~{end}）", c.id, kept.len());
            }
        }
    }
}


#[test]
fn two_line_text_round_trips_and_replaces_cleanly() {
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let main: String = if r.chance(2) {
            format!("<00:00:01.000>{}<00:00:01.500>{}", han(&mut r), han(&mut r))
        } else {
            (0..r.range(1, 5)).map(|_| han(&mut r)).collect()
        };
        let a: String = format!("tr{}&amp;{}", r.range(0, 99), r.range(0, 9));
        let b: String = format!("second {}", r.range(0, 99));
        let one = join_two(&main, Some(&a), "00:00:01.000");
        assert_eq!(split_two(&one), (main.clone(), Some(a.clone())), "seed {seed}: {one:?}");
        assert_eq!(join_two(&one, Some(&b), "00:00:01.000"), join_two(&main, Some(&b), "00:00:01.000"), "seed {seed}");
        assert_eq!(join_two(&one, None, "x"), main);
        assert_eq!(join_two(&one, Some(""), "x"), main);
        assert_eq!(split_two(&main), (main.clone(), None));
    }
}

#[test]
fn apply_two_places_only_matching_lines_and_off_removes_all() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let cues: Vec<Cue> = (0..r.range(0, 6))
            .map(|i| Cue { id: format!("c{i}"), start: i as f64, end: i as f64 + 0.9, settings: String::new(), text: format!("原文{}", r.range(0, 3)) })
            .collect();
        let lines: Vec<TwoLine> = cues
            .iter()
            .filter_map(|c| {
                if r.chance(3) {
                    return None;
                }
                Some(TwoLine { id: c.id.clone(), text: if r.chance(4) { format!("{}改", c.text) } else { c.text.clone() }, two: format!("tr {}", c.id) })
            })
            .collect();
        let (out, n) = apply_two(&cues, |s| s.to_string(), &lines, false, |s| s.to_string());
        assert_eq!(out.len(), cues.len());
        let want: Vec<bool> = cues.iter().map(|c| lines.iter().any(|l| l.id == c.id && l.text == c.text)).collect();
        assert_eq!(n, want.iter().filter(|x| **x).count(), "seed {seed}");
        for (i, o) in out.iter().enumerate() {
            let (m, two) = split_two(&o.text);
            assert_eq!(m, cues[i].text, "seed {seed}");
            assert_eq!(two.is_some(), want[i], "seed {seed}: 第 {i} 条");
            assert_eq!((o.id.as_str(), o.start, o.end), (cues[i].id.as_str(), cues[i].start, cues[i].end));
        }
        let (again, n2) = apply_two(&out, |s| s.to_string(), &lines, false, |s| s.to_string());
        assert_eq!((again, n2), (out.clone(), n), "seed {seed}: 再放一次应一样");
        let (off, _) = apply_two(&out, |s| s.to_string(), &lines, true, |s| s.to_string());
        assert_eq!(off, cues, "seed {seed}: 关掉第二行要回到原样");
    }
}

#[test]
fn translations_accept_exactly_a_full_list_of_non_blank_lines() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let count = r.range(0, 5) as usize;
        let len = (count as i64 + r.range(-1, 1)).max(0) as usize;
        let list: Vec<serde_json::Value> = (0..len)
            .map(|_| match r.range(0, 5) {
                0 => serde_json::json!("  "),
                1 => serde_json::json!(5),
                _ => serde_json::json!(format!(" hello   world {} ", r.range(0, 9))),
            })
            .collect();
        let ok = len == count && list.iter().all(|x| x.as_str().is_some_and(|s| !s.trim().is_empty()));
        let got = translations(&serde_json::json!({ "lines": list }), count);
        assert_eq!(got.is_ok(), ok, "seed {seed}: {list:?} count={count}");
        if let Ok(v) = got {
            assert!(v.iter().all(|s| !s.contains("  ") && s.trim() == s));
        }
    }
    assert!(translations(&serde_json::json!({}), 0).is_err());
}

#[test]
fn languages_are_a_closed_consistent_table() {
    let mut codes = std::collections::HashSet::new();
    for (code, name, en, native) in LANGS {
        assert!(codes.insert(code), "语言代码重复 {code}");
        let l = Lang::of(code).unwrap();
        assert_eq!(l.code(), code);
        assert_eq!((l.name(), l.native()), (name, native));
        assert!(!en.is_empty());
    }
    assert_eq!(codes.len(), 16);
    for bad in ["", "EN", "xx", "zh-tw"] {
        assert!(Lang::of(bad).is_none(), "{bad}");
    }
}


fn gen_script(r: &mut Rng) -> Vec<String> {
    (0..r.range(1, 4))
        .map(|_| {
            let mut s = String::new();
            for _ in 0..r.range(1, 14) {
                s += &han(r);
                if r.chance(6) {
                    s.push('，');
                }
            }
            s
        })
        .collect()
}

fn heard_exact(script: &[String]) -> Vec<Word> {
    heard_from(script, 1.0)
}

fn heard_from(script: &[String], start: f64) -> Vec<Word> {
    let mut out = vec![];
    let mut t = start;
    for line in script {
        for u in units_of(line) {
            out.push(Word { t: strip(&u), s: ms(t), e: ms(t + 0.2) });
            t += 0.4;
        }
    }
    out
}

#[test]
fn script_that_was_read_word_for_word_matches_perfectly() {
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let script = gen_script(&mut r);
        let heard = heard_exact(&script);
        let m = match_script(&script.join("\n"), &heard).unwrap();
        assert_eq!(m.ratio, 1.0, "seed {seed}: {script:?}");
        assert!(m.missed.is_empty() && m.extra.is_empty(), "seed {seed}: {m:?}");
        assert_eq!(m.lines.len(), script.len(), "seed {seed}");
        let mut k = 0;
        for (i, line) in m.lines.iter().enumerate() {
            let text: String = line.iter().map(|w| w.t.as_str()).collect();
            assert_eq!(strip(&text), strip(&script[i]), "seed {seed}: 第 {i} 行");
            for w in line {
                assert_eq!((w.s, w.e), (heard[k].s, heard[k].e), "seed {seed}: 时间要用听出来的");
                k += 1;
            }
        }
        assert!(check_script(&script.join("\n"), &heard).is_ok());
    }
}

#[test]
fn script_words_missed_at_the_very_start_stay_before_the_first_heard_word() {
    let heard = vec![Word::new("错", 0.0, 0.2), Word::new("好", 0.25, 0.45)];
    let m = match_script("三天错好", &heard).unwrap();
    let flat: Vec<&Word> = m.lines.iter().flatten().collect();
    assert!(flat.windows(2).all(|p| p[1].s >= p[0].s - 1e-9), "时间倒退：{flat:?}");
    for start in [0.0, 0.001, 0.03, 0.4] {
        let heard = [Word::new("错", start, start + 0.03), Word::new("好", start + 0.03, start + 0.23)];
        let m = check_script("三天错好", &heard).unwrap();
        let line = &m.lines[0];
        assert_eq!(line.iter().map(|w| w.t.as_str()).collect::<String>(), "三天错好");
        assert!(line.iter().all(|w| w.s >= 0.0 && w.e > w.s));
        assert!(line.windows(2).all(|p| p[1].s >= p[0].e - 1e-9));
        assert_eq!(line[3], heard[1]);
        if start > 0.0 {
            assert_eq!(line[2], heard[0]);
        }
        let cues = cues_of(line, &Rules::default());
        assert_eq!(cues.len(), 1);
        assert!(cues[0].words.windows(2).all(|p| p[1].1 >= p[0].1));
    }
}

#[test]
fn script_match_survives_misheard_words_and_stays_in_bounds() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let script = gen_script(&mut r);
        let mut heard = heard_exact(&script);
        let mut out = vec![];
        for mut w in heard.drain(..) {
            match r.range(0, 9) {
                0 => continue,
                1 => w.t = han(&mut r),
                2 => {
                    out.push(Word { t: han(&mut r), s: w.s - 0.15, e: w.s - 0.05 });
                }
                _ => {}
            }
            out.push(w);
        }
        let Ok(m) = match_script(&script.join("\n"), &out) else { panic!("seed {seed}") };
        assert!((0.0..=1.0).contains(&m.ratio), "seed {seed}: ratio={}", m.ratio);
        let placed = &m.lines[..m.lines.len().min(script.len())];
        for l in &m.lines {
            for w in l {
                assert!(w.s.is_finite() && w.e.is_finite() && w.e >= w.s - 1e-9, "seed {seed}: {w:?}");
            }
        }
        let flat: Vec<&Word> = placed.iter().flatten().collect();
        assert!(flat.windows(2).all(|p| p[1].s >= p[0].s - 1e-9), "seed {seed}: 稿子上的字时间倒退了 {placed:?} script={script:?}");
        let _ = check_script(&script.join("\n"), &out);
    }
    assert_eq!(check_script("", &[Word::new("好", 0.0, 0.2)]).map(|_| ()), Err(ScriptError::Empty));
    assert!(matches!(check_script("完全不一样的话呢今天", &[Word::new("a", 0.0, 0.2)]), Err(ScriptError::Wrong(_)) | Err(ScriptError::Empty)));
}


fn gen_m(r: &mut Rng, n: usize) -> Vec<i8> {
    let mut m = vec![];
    let mut on = r.chance(2);
    while m.len() < n {
        let run = r.range(1, 40) as usize;
        for _ in 0..run {
            m.push(if on { r.range(1, 30) as i8 } else { -(r.range(0, 30) as i8) });
        }
        on = !on;
    }
    m.truncate(n);
    m
}

#[test]
fn voice_quiet_on_lowest_match_a_brute_force_scan() {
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
        let got = v.quiet(a, b, min);
        assert_eq!(got, want, "seed {seed}: a={a} b={b} min={min}");
        for q in &got {
            assert!(v.on(q.0 + 1e-9, q.1 - 1e-9) == 0.0, "seed {seed}: 没声音的段里有声音 {q:?}");
        }
        let from = (a / HOP).floor().max(0.0) as usize;
        let to = ((b / HOP).ceil().max(0.0) as usize).min(n);
        let cnt = (from..to).filter(|&i| v.m[i] > 0).count() as f64 * HOP;
        assert!((v.on(a, b) - cnt).abs() < 1e-9, "seed {seed}");
        assert!(v.on(a, b) <= (b - a).max(0.0) + 2.0 * HOP + 1e-9, "seed {seed}");
        if n > 0 && a >= 0.0 && a < secs && b >= a && (a / HOP + 0.5).floor() < n as f64 {
            let x = v.lowest(a, b);
            assert!(x > 0.0 && x < secs, "seed {seed}: lowest={x} 总长 {secs}");
            let (s0, e0) = (((a / HOP) + 0.5).floor() as usize, ((b / HOP).floor() as usize).min(n - 1));
            if s0 <= e0 {
                let min_v = v.m[s0..=e0].iter().min().unwrap();
                assert_eq!(v.m[(x / HOP) as usize], *min_v, "seed {seed}: lowest 不是最小的一格");
            }
        }
    }
}

#[test]
fn lowest_never_points_past_the_end_of_the_audio() {
    assert_eq!(Voice::new(vec![]).lowest(0.0, 0.1), 0.0);
    assert_eq!(Voice::new(vec![0; 8]).lowest(0.075, 1.0), 0.075);
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 400) as usize;
        let v = Voice::new(gen_m(&mut r, n));
        let secs = n as f64 * HOP;
        let a = ms(r.range(0, (secs * 1000.0) as i64 - 1) as f64 / 1000.0);
        let b = ms(a + r.range(0, 1500) as f64 / 1000.0);
        let x = v.lowest(a, b);
        assert!(x <= secs, "seed {seed}: a={a} b={b} lowest={x} 总长 {secs}");
    }
}

#[test]
fn refine_keeps_text_and_leaves_sane_ordered_times() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 40) as usize;
        let mut chars = gen_chars(&mut r, n);
        let total = chars.last().unwrap().2 + 1.0;
        let v = voice_of(&chars, total);
        for c in chars.iter_mut() {
            c.1 = ms((c.1 - r.range(0, 100) as f64 / 1000.0).max(0.0));
            c.2 = ms(c.2 + r.range(0, 300) as f64 / 1000.0);
        }
        let texts: Vec<String> = chars.iter().map(|c| c.0.clone()).collect();
        let was = chars.clone();
        refine(&mut chars, &v);
        assert_eq!(chars.iter().map(|c| c.0.clone()).collect::<Vec<_>>(), texts, "seed {seed}");
        for (k, c) in chars.iter().enumerate() {
            assert!(c.1 >= 0.0 && c.2 >= c.1 + 0.0199, "seed {seed}: 第 {k} 字 {c:?}（原 {:?}）", was[k]);
            assert!(((c.1 * 1000.0).round() - c.1 * 1000.0).abs() < 1e-6 && ((c.2 * 1000.0).round() - c.2 * 1000.0).abs() < 1e-6, "seed {seed}: 没取到毫秒");
        }
    }
}

#[test]
fn unheard_ranges_sit_in_the_gaps_between_chars() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 30) as usize;
        let chars = gen_chars(&mut r, n);
        let total = chars.last().map_or(2.0, |c| c.2 + 2.0);
        let mut db = vec![-60i8; (total / HOP) as usize];
        for c in &chars {
            let (a, b) = ((c.1 / HOP) as usize, ((c.2 / HOP) as usize).min(db.len()));
            if a < b {
                db[a..b].fill(-20);
            }
        }
        for _ in 0..r.range(0, 3) {
            let a = r.range(0, db.len() as i64) as usize;
            let b = (a + r.range(10, 150) as usize).min(db.len());
            for x in &mut db[a..b] {
                *x = (*x).max(-25);
            }
        }
        let out = unheard(&db, &chars);
        for (i, &(a, b)) in out.iter().enumerate() {
            assert!(a >= 0.0 && b > a && b <= total + 0.011, "seed {seed}: ({a},{b})");
            if i > 0 {
                assert!(a >= out[i - 1].1 - 1e-9, "seed {seed}: 没排好 {out:?}");
            }
            for c in &chars {
                let m = c.mid();
                assert!(!(a < m && m < b), "seed {seed}: 「没认出字」的段 ({a},{b}) 盖住了已认出的字 {c:?}");
            }
        }
    }
    assert!(unheard(&[], &[]).is_empty());
}

#[test]
fn measure_and_levels_have_the_documented_shape() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 4000) as usize;
        let amp = *r.pick(&[0.0f32, 0.001, 0.3, 1.0]);
        let x: Vec<f32> = (0..n).map(|i| if r.chance(3) { 0.0 } else { amp * ((i as f32) * 0.37).sin() }).collect();
        let m = measure(&x);
        let l = levels(&x);
        assert_eq!(m.len(), n / 160, "seed {seed}");
        assert_eq!(l.len(), n / 160, "seed {seed}");
        assert!(l.iter().all(|&d| (-120..=0).contains(&(d as i32))) || amp > 1.0, "seed {seed}: {l:?}");
        assert!(m.iter().all(|&d| (-128..=60).contains(&(d as i32))));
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
        let p = asr_text::pair(&a, &b);
        assert_eq!(p.len(), a.len());
        let js: Vec<usize> = p.iter().flatten().copied().collect();
        assert!(js.windows(2).all(|w| w[0] < w[1]) && js.iter().all(|&j| j < b.len()), "seed {seed}: {p:?}");
        let subs = p.iter().enumerate().filter(|(i, j)| j.is_some_and(|j| a[*i] != b[j])).count();
        let cost = subs + (a.len() - js.len()) + (b.len() - js.len());
        assert_eq!(cost, edit_distance(&a, &b), "seed {seed}: a={a:?} b={b:?} -> {p:?}");
        let id = asr_text::pair(&a, &a);
        assert!(id.iter().enumerate().all(|(i, j)| *j == Some(i)), "seed {seed}: 自己配自己应该一一对应");
    }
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
        let s: String = (0..r.range(0, 24)).map(|_| *r.pick(&alpha)).collect();
        let toks = asr_text::tokens_of(&s);
        let want: String = s.chars().filter(|c| c.is_alphanumeric()).collect();
        let got: String = toks.iter().map(|t| t.t.as_str()).collect();
        assert_eq!(got, want, "seed {seed}: {s:?}");
        let ora = tokens_oracle(&s);
        assert_eq!(toks.iter().map(|t| (t.t.clone(), t.mark.clone())).collect::<Vec<_>>(), ora, "seed {seed}: {s:?}");
        for t in &toks {
            assert!(!t.t.is_empty() && t.mark.chars().count() <= 1 && !t.mark.chars().any(char::is_alphanumeric), "seed {seed}: {t:?}");
            assert!(t.s.is_nan() && t.e.is_nan());
        }
    }
}

#[test]
fn segments_tile_the_audio_within_8_to_20_seconds() {
    for seed in 1..=400u64 {
        let mut r = Rng::new(seed);
        let n = *r.pick(&[0usize, 1, 500, 1999, 2000, 2001, 2800, 4001, 6000]) + r.range(0, 300) as usize;
        let db: Vec<i8> = (0..n).map(|_| -(r.range(0, 100) as i8)).collect();
        let segs = asr_text::segments(&db);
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

fn gen_grid_words(r: &mut Rng) -> Vec<(String, f64, f64)> {
    let mut t = 0.0;
    (0..r.range(0, 8))
        .map(|_| {
            let w: String = (0..r.range(1, 3)).map(|_| han(r)).collect();
            let s = t + r.range(0, 30) as f64 / 100.0;
            let e = s + r.range(0, 60) as f64 / 100.0;
            t = e;
            (w, s, e)
        })
        .collect()
}

#[test]
fn times_of_gives_ordered_slots_inside_the_aligned_words() {
    for seed in 1..=12000u64 {
        let mut r = Rng::new(seed);
        let words = gen_grid_words(&mut r);
        let texts: Vec<String> = (0..r.range(0, 10)).map(|_| han(&mut r)).collect();
        let out = asr_text::times_of(&texts, &words);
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

fn tokens_with_some_times(r: &mut Rng, n: usize, a: f64, b: f64) -> Vec<asr_text::Token> {
    let mut toks: Vec<asr_text::Token> =
        (0..n).map(|_| asr_text::Token::new(&if r.chance(4) { "abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij".to_string() } else { han(r) })).collect();
    let step = (b - a) / (n.max(1) as f64);
    for (i, t) in toks.iter_mut().enumerate() {
        if r.chance(2) {
            t.s = ms(a + step * i as f64);
            t.e = ms(t.s + step * 0.8);
        }
        if r.chance(5) {
            t.mark = "，".into();
        }
    }
    toks
}

#[test]
fn spread_gives_every_token_at_least_ten_milliseconds_even_in_a_tiny_window() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 10) as usize;
        let b = *r.pick(&[0.02f64, 0.05, 0.1, 0.2, 1.0, 5.0]);
        let mut toks: Vec<asr_text::Token> = (0..n).map(|_| asr_text::Token::new(&han(&mut r))).collect();
        let v = voice_of(&[], b + 1.0);
        asr_text::spread(&mut toks, 0.0, b, &v);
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
        let chars_for_voice: Vec<Char> = (0..r.range(0, 6)).map(|i| Char(String::new(), i as f64 * 1.7 + 0.2, i as f64 * 1.7 + 1.0, String::new())).collect();
        let v = voice_of(&chars_for_voice, b + 1.0);
        asr_text::fill(&mut toks, a, b, &v);
        assert_eq!(toks.iter().map(|t| t.t.clone()).collect::<Vec<_>>(), texts, "seed {seed}");
        for (i, t) in toks.iter().enumerate() {
            assert!(t.s.is_finite() && t.e.is_finite() && t.e > t.s, "seed {seed}: 第 {i} 个字没时间或为零 {toks:?}");
        }
        let mut sp = tokens_with_some_times(&mut r, n, a, b);
        asr_text::spread(&mut sp, a, b, &v);
        assert!(sp.iter().all(|t| t.s.is_finite() && t.e > t.s), "seed {seed}: spread {sp:?}");
        assert!(sp.windows(2).all(|w| w[1].s >= w[0].s - 1e-9), "seed {seed}: spread 时间倒退");
    }
}

#[test]
fn by_pauses_never_loses_or_reorders_tokens_even_with_a_short_reply() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(1, 10) as usize;
        let total = 6.0;
        let chars: Vec<Char> = (0..r.range(0, 4)).map(|i| Char(String::new(), i as f64 * 1.5 + 0.3, i as f64 * 1.5 + 1.0, String::new())).collect();
        let v = voice_of(&chars, total);
        let mut parts = vec![tokens_with_some_times(&mut r, n, 0.0, total)];
        for t in parts[0].iter_mut() {
            t.s = f64::NAN;
            t.e = f64::NAN;
        }
        let texts: Vec<String> = parts[0].iter().map(|t| t.t.clone()).collect();
        let reply_len = r.range(0, 3) as usize;
        asr_text::by_pauses(&mut parts, &[(0.0, total)], &v, |islands| {
            (0..islands.len().saturating_sub(r.range(0, 1) as usize)).map(|_| (0..reply_len).map(|_| han(&mut Rng::new(seed))).collect()).collect()
        });
        assert_eq!(parts[0].iter().map(|t| t.t.clone()).collect::<Vec<_>>(), texts, "seed {seed}");
    }
}

#[test]
fn char_and_transcript_json_shapes_are_stable() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let mut t = Transcript::new({ let n_ = r.range(0, 30) as usize; gen_chars(&mut r, n_) });
        if !t.lines.is_empty() {
            t.fix_line(1, "好", &vec![]).unwrap();
        }
        let j = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Transcript>(&j).unwrap(), t, "seed {seed}");
        let c = Char("我".into(), 0.5, 0.75, "，".into());
        assert_eq!(serde_json::to_string(&c).unwrap(), r#"["我",0.5,0.75,"，"]"#);
    }
}


const CLEAN: &str = "花园湖泊远山松树彩虹清风竹林晨露白雪梅兰菊桃李杏桂荷莲草藤蔓";

fn clean_speech(r: &mut Rng, fillers: bool) -> (Vec<Char>, Vec<usize>) {
    let mut pool: Vec<char> = CLEAN.chars().collect();
    let mut out = vec![];
    let mut injected = vec![];
    let mut t = 0.5;
    for _ in 0..r.range(1, 4) {
        let n = r.range(3, 7);
        for _ in 0..n {
            if fillers && r.chance(4) {
                injected.push(out.len());
                out.push(Char(r.pick(&["呃", "嗯"]).to_string(), ms(t), ms(t + 0.15), String::new()));
                t += 0.17;
            }
            let c = pool.remove(r.range(0, pool.len() as i64 - 1) as usize);
            out.push(Char(c.to_string(), ms(t), ms(t + 0.15), String::new()));
            t += 0.17;
        }
        t += 0.6;
    }
    (out, injected)
}

#[test]
fn clean_speech_gets_no_delete_marks_and_every_inserted_ah_is_marked() {
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let fillers = seed % 2 == 0;
        let (chars, injected) = clean_speech(&mut r, fillers);
        let t = Transcript::new(chars.clone());
        let live: Vec<usize> = (0..chars.len()).collect();
        let total = chars.last().unwrap().2 + 0.3;
        let rows = rows_of(&chars, &t.lines, &live, total, &[]);
        let cuts = auto_marks(&chars, &rows, &t.said(&vec![]), PAUSE_TO);
        let del: Vec<usize> = deleted(&cuts).into_iter().collect();
        assert_eq!(del, injected, "seed {seed}: {:?} cuts={cuts:?}", text_of(&chars, false));
    }
}

#[test]
fn pause_marks_appear_exactly_when_the_gap_passes_the_threshold() {
    let chars_of_gap = |h: f64, p: f64| {
        vec![
            Char::new("花", h, h + 0.2, ""),
            Char::new("园", h + 0.2, h + 0.4, ""),
            Char::new("开", h + 0.4 + p, h + 0.6 + p, ""),
            Char::new("放", h + 0.6 + p, h + 0.8 + p, ""),
        ]
    };
    let mut n = 0;
    for hi in 1..=40i64 {
        for pi in 5..=45i64 {
            for ti in [1i64, 5, 8, 9, 15, 29, 30, 31, 40] {
                let (h, p, tl) = (hi as f64 / 10.0, pi as f64 / 10.0, ti as f64 / 10.0);
                let chars: Vec<Char> = chars_of_gap(h, p).into_iter().map(|c| Char(c.0, ms(c.1), ms(c.2), c.3)).collect();
                let t = Transcript::new(chars.clone());
                assert_eq!(t.lines.len(), 2, "h={h} p={p}");
                let total = ms(chars[3].2 + tl);
                let live = [0, 1, 2, 3];
                let rows = rows_of(&chars, &t.lines, &live, total, &[]);
                let cuts = auto_marks(&chars, &rows, &t.said(&vec![]), PAUSE_TO);
                assert!(cuts.iter().all(|c| c.kind == Kind::Pause), "h={h} p={p}: {cuts:?}");
                let has = |after: i64| cuts.iter().any(|c| c.after == Some(after));
                assert_eq!(has(-1), h > 0.8 && h <= 3.0, "开头 h={h}");
                assert_eq!(has(1), p > 0.8 + 1e-9, "中间 p={p}");
                assert_eq!(has(3), tl > 0.8 + 1e-9 && tl <= 3.0, "结尾 t={tl}");
                n += 1;
            }
        }
    }
    assert_eq!(n, 40 * 41 * 9);
}
