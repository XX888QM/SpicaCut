
use std::collections::BTreeMap;

use serde_json::json;
use talk::captions::{cues_of, retime_cues, Cue, Rules, Word};
use talk::marks::{Cut, Kind};
use talk::plan::{film_ranges, plan_cuts, Piece};
use talk::transcript::{align, chars_of, find_quote, lines_of, spoken, suspects, Row};
use talk::voice::{measure, refine, unheard, Voice};
use talk::Char;

fn voice(total: usize, spans: &[(f64, f64)]) -> Voice {
    let mut m = vec![-20i8; total * 100];
    for &(a, b) in spans {
        let (a, b) = ((a * 100.0 + 0.5).floor() as usize, (b * 100.0 + 0.5).floor() as usize);
        let b = b.min(m.len());
        m[a..b].fill(20);
    }
    Voice::new(m)
}

fn say(text: &str, a: f64, b: f64) -> Vec<Char> {
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len() as f64;
    cs.iter().enumerate().map(|(i, t)| Char(t.to_string(), a + (b - a) * i as f64 / n, a + (b - a) * (i + 1) as f64 / n, String::new())).collect()
}

fn base() -> (Vec<Char>, Voice, Vec<usize>) {
    let chars = [say("大家好", 0.5, 1.5), say("今天给", 2.0, 3.0), say("今天给大家", 4.0, 5.5), say("再见", 8.0, 9.0)].concat();
    let v = voice(10, &[(0.5, 1.5), (2.0, 3.0), (4.0, 5.5), (8.0, 9.0)]);
    let live = (0..chars.len()).collect();
    (chars, v, live)
}

fn yes(_: usize, _: usize) -> bool {
    true
}

fn retake(line: usize, from: usize, to: usize) -> Cut {
    Cut::delete(line, Kind::Retake, "", from, to)
}

#[test]
fn 识别结果一个字都不丢_标点跟着前一个字() {
    let c = chars_of(&json!({ "segments": [{ "text": "3天,好 的", "words": [{ "word": "3" }, { "word": "天", "start": 0, "end": 1 }, { "word": ",", "start": 1, "end": 1.1 }, { "word": "好", "start": 1.2, "end": 1.5 }, { "word": "的", "start": 1.5, "end": 1.7 }] }] }));
    assert_eq!(c.iter().map(|x| format!("{}{}", x.0, x.3)).collect::<Vec<_>>(), ["3天，", "好，", "的"]);
}

#[test]
fn 字尾拖进静音的收回来_给短了的补上() {
    let mut c = vec![Char::new("李", 1.0, 1.9, ""), Char::new("绍", 2.5, 2.52, "")];
    refine(&mut c, &voice(4, &[(1.0, 1.2), (2.5, 2.8)]));
    assert_eq!(c.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), [(1.0, 1.2), (2.5, 2.8)]);
}

#[test]
fn 音量_噪声里分得出说话() {
    let mut seed = 12345u64;
    let mut rand = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f32 / (1u64 << 31) as f32
    };
    let x: Vec<f32> = (0..32000).map(|i| (rand() - 0.5) * 0.002 + if i > 16000 && i < 24000 { (i as f32 / 10.0).sin() * 0.3 } else { 0.0 }).collect();
    let m = Voice::new(measure(&x));
    assert!(m.on(0.0, 0.9) < 0.05 && m.on(1.05, 1.45) > 0.38);
}

#[test]
fn 分行_找原话_可疑处() {
    let (chars, v, live) = base();
    let lines = lines_of(&chars);
    assert_eq!(lines, [(0, 2), (3, 5), (6, 10), (11, 12)]);
    let abc = say("我们的我们的花", 0.0, 1.0);
    let texts: Vec<String> = abc.iter().map(|c| c.0.clone()).collect();
    assert_eq!(find_quote(&texts, &(0..abc.len()).collect::<Vec<_>>(), "我们，的"), [(0, 2), (3, 5)]);
    let rows: Vec<Row> = lines.iter().enumerate().map(|(i, &(a, b))| Row { n: i + 1, ids: live[a..=b].to_vec(), pause: if i == 2 { 2.5 } else { 0.5 }, noisy: false }).collect();
    let s = suspects(&chars, &rows, &v);
    assert!(s[&2].join(",").contains("重说"));
    assert!(s[&3].join(",").contains("停了 2.5 秒"));
    assert!(!s.contains_key(&1));
}

#[test]
fn 刀口_落在没声音处_留气口_停顿压到说好的长度() {
    let (chars, v, live) = base();
    let cuts = [retake(2, 3, 5), Cut::pause(3, "", 10, 0.7)];
    let p = plan_cuts(&chars, &live, &cuts, &v, yes, &[]);
    assert!(p.rough.is_empty());
    assert_eq!(p.ranges.len(), 2);
    let r = &p.ranges;
    assert!(((r[0].0 - 1.5) + (4.0 - r[0].1) - 0.5).abs() < 0.03, "重说前后一共留 0.5 秒：{:?}", r[0]);
    assert!(((r[1].0 - 5.5) + (8.0 - r[1].1) - 0.7).abs() < 0.03, "停顿压到 0.7 秒：{:?}", r[1]);
    for &(a, b) in r {
        for t in [a, b] {
            assert_eq!(v.on(t - 0.03, t + 0.03), 0.0);
        }
    }
    assert!(plan_cuts(&chars, &live, &[], &v, yes, &[]).ranges.is_empty());
    let rest: Vec<usize> = live.iter().copied().filter(|&k| !(3..=5).contains(&k)).collect();
    assert!(plan_cuts(&chars, &rest, &cuts[..1], &v, yes, &[]).ranges.is_empty());
}

fn sound(total: usize, floor: i8, spans: &[(f64, f64, i8)]) -> Vec<i8> {
    let mut db = vec![floor; total * 100];
    for &(a, b, d) in spans {
        let mut i = (a * 100.0 + 0.5).floor() as usize;
        while (i as f64) < b * 100.0 && i < db.len() {
            db[i] = d - if i % 25 < 5 { 12 } else { 0 };
            i += 1;
        }
    }
    db
}

const SPEECH: [(f64, f64, i8); 4] = [(0.5, 1.5, -20), (2.0, 3.0, -20), (4.0, 5.5, -20), (8.0, 9.0, -20)];

fn with(extra: &[(f64, f64, i8)]) -> Vec<(f64, f64, i8)> {
    [&SPEECH[..], extra].concat()
}

#[test]
fn 有声音没认出字_漏认的话_轻的环境声算_喘气和底噪不算() {
    let (chars, _, _) = base();
    assert!(unheard(&sound(10, -60, &SPEECH), &chars).is_empty());
    let got = unheard(&sound(10, -60, &with(&[(6.0, 7.2, -22)])), &chars);
    assert_eq!(got.len(), 1);
    assert!((got[0].0 - 6.0).abs() < 0.05 && (got[0].1 - 7.2).abs() < 0.05);
    assert_eq!(unheard(&sound(10, -60, &with(&[(6.0, 7.2, -42)])), &chars).len(), 1, "轻的环境声");
    assert!(unheard(&sound(10, -60, &with(&[(6.0, 6.4, -38)])), &chars).is_empty(), "喘气");
    assert!(unheard(&sound(10, -38, &SPEECH), &chars).is_empty(), "一直有的底噪");
    assert_eq!(unheard(&sound(10, -38, &with(&[(6.0, 7.2, -22)])), &chars).len(), 1, "底噪里漏认的话");
    assert_eq!(unheard(&sound(14, -60, &with(&[(9.5, 14.0, -22)])), &chars).len(), 1, "片尾");
    let mut music = sound(10, -60, &[(0.0, 10.0, -32)]);
    for &(a, b, d) in &SPEECH {
        music[(a * 100.0) as usize..(b * 100.0) as usize].fill(d);
    }
    assert!(unheard(&music, &chars).is_empty(), "垫着的音乐");
    music[610..700].fill(-20);
    assert_eq!(unheard(&music, &chars).len(), 1, "音乐里漏认的话");
    assert!(!unheard(&sound(10, -27, &SPEECH), &chars).is_empty(), "底噪跟说话差不多响，分不清就不压");
}

#[test]
fn 停顿里有没认出字的声音_不压_删旁边的字也不连它一起删_听过说可以才压() {
    let (chars, _, live) = base();
    let m = voice(10, &[(0.5, 1.5), (2.0, 3.0), (4.0, 5.5), (6.0, 7.2), (8.0, 9.0)]);
    let odd = [(6.0, 7.2)];
    let pause = Cut::pause(3, "", 10, 0.4);
    assert!(plan_cuts(&chars, &live, std::slice::from_ref(&pause), &m, yes, &odd).ranges.is_empty());
    let forced = Cut { force: true, ..pause.clone() };
    assert!(plan_cuts(&chars, &live, &[forced], &m, yes, &odd).ranges[0].1 > 7.2);
    let r = plan_cuts(&chars, &live, &[retake(3, 6, 10)], &m, yes, &odd).ranges;
    assert!(r.len() == 1 && r[0].1 <= 6.0, "只删到声音前：{r:?}");
    let bits = [(6.0, 6.4), (6.6, 7.2)];
    let v2 = voice(10, &[(0.5, 1.5), (2.0, 3.0), (4.0, 5.5), bits[0], bits[1], (8.0, 9.0)]);
    assert!(plan_cuts(&chars, &live, &[retake(3, 6, 10)], &v2, yes, &bits).ranges[0].1 <= 6.0);
    assert!(plan_cuts(&chars[6..], &[0, 1, 2, 3, 4, 5, 6], &[Cut::pause(0, "", -1, 0.7)], &m, yes, &[(0.5, 3.0)]).ranges.is_empty());
    assert!(plan_cuts(&chars[..11], &live[..11], &[pause], &m, yes, &odd).ranges.is_empty());
}

#[test]
fn 刀口_连着说_没有空档的_照样剪但要提醒() {
    let c = say("我们我们走", 1.0, 2.0);
    let p = plan_cuts(&c, &[0, 1, 2, 3, 4], &[Cut::delete(1, Kind::Stutter, "", 0, 1)], &voice(3, &[(1.0, 2.0)]), yes, &[]);
    assert_eq!(p.ranges.len(), 1);
    assert_eq!(p.rough.len(), 1);
}

#[test]
fn 改字_一个字对一个字_替换表_手改_剪还按原字() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(align(&s(&["星", "河", "花"]), "星禾花"), ["星", "禾", "花"]);
    assert_eq!(align(&s(&["大", "家"]), "大伙家们"), ["大伙", "家们"]);
    assert_eq!(align(&s(&["2"]), "呃"), ["呃"]);
    assert_eq!(align(&s(&["一", "下", "下"]), "一下").concat(), "一下");
    let mut c = say("我是星河花园的星河", 0.0, 2.0);
    c[5].3 = "，".into();
    let table = vec![("星河".to_string(), "星禾".to_string()), ("星河花园".to_string(), "星禾花园里".to_string())];
    assert_eq!(spoken(&c, &table, &BTreeMap::new()).concat(), "我是星禾花园里，的星禾");
    assert_eq!(spoken(&c, &table, &BTreeMap::from([(8, "心".to_string())])).concat(), "我是星禾花园里，的星心");
    assert_eq!(spoken(&c, &vec![], &BTreeMap::new()).concat(), "我是星河花园，的星河");
    assert_eq!(find_quote(&spoken(&c, &table, &BTreeMap::new()), &(0..c.len()).collect::<Vec<_>>(), "星禾"), [(2, 3), (7, 8)]);
}

#[test]
fn 素材时间换成片子时间_变速_裁过的片段() {
    let p = |at, end, from, to, speed| Piece { id: "x".into(), at, end, from, to, speed };
    assert_eq!(film_ranges(&[(4.0, 6.0)], &[p(10.0, 15.0, 2.0, 12.0, 2.0)]), [(11.0, 12.0)]);
    assert_eq!(film_ranges(&[(0.0, 1.0), (11.97, 20.0)], &[p(10.0, 20.0, 2.0, 12.0, 1.0)]), [(19.97, 20.0)]);
}

#[test]
fn 字幕_不超过16个字_剪完跟着挪_剪掉的字去掉_改过的字留着() {
    let words: Vec<Word> = "这次带各位看看阳台怎么种好向日葵以及什么时候浇水".chars().enumerate().map(|(i, t)| Word::new(&t.to_string(), i as f64 * 0.2, i as f64 * 0.2 + 0.2)).collect();
    let cues = cues_of(&words, &Rules::default());
    assert!(cues.len() > 1 && cues.iter().all(|c| c.words.iter().map(|w| w.0.chars().count()).sum::<usize>() <= 16));
    let all: String = cues.iter().flat_map(|c| c.words.iter().map(|w| w.0.clone())).collect();
    assert_eq!(all, words.iter().map(|w| w.t.clone()).collect::<String>());
    let vtt = [
        Cue { id: "c1".into(), start: 1.0, end: 3.0, settings: "align:center".into(), text: "<00:00:01.000>我<00:00:01.500>们<00:00:02.000>走".into() },
        Cue { id: "c2".into(), start: 5.0, end: 6.0, settings: String::new(), text: "改过的字".into() },
    ];
    let out = retime_cues(&vtt, &[(0.9, 2.0)]);
    let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
    assert_eq!(
        out.iter().map(|c| (c.id.as_str(), r3(c.start), r3(c.end), c.text.as_str())).collect::<Vec<_>>(),
        [("c1", 0.9, 1.9, "<00:00:00.900>走"), ("c2", 3.9, 4.9, "改过的字")]
    );
}
