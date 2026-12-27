
use talk::asr_text::{by_pauses, fill, hotwords, pair, segments, spread, times_of, tokens_of, words_of_grid, Token};
use talk::voice::Voice;

fn voice(total: usize, spans: &[(f64, f64)]) -> Voice {
    let mut m = vec![-20i8; total * 100];
    for &(a, b) in spans {
        m[(a * 100.0).round() as usize..(b * 100.0).round() as usize].fill(20);
    }
    Voice::new(m)
}
fn tokens(text: &str) -> Vec<Token> {
    text.chars().map(|c| Token::new(&c.to_string())).collect()
}
fn ok(list: &[Token]) -> bool {
    list.iter().enumerate().all(|(i, t)| t.e > t.s && (i == 0 || t.s >= list[i - 1].s)) && list.iter().all(|t| !t.s.is_nan())
}
fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}
fn chars(t: &str) -> Vec<String> {
    t.chars().map(String::from).collect()
}

#[test]
fn 切段_8到20秒_切在没声音的地方_一点不漏() {
    let mut db = vec![-20i8; 6000];
    for s in [10, 13, 25, 40, 47] {
        db[s * 100..s * 100 + 50].fill(-70);
    }
    let segs = segments(&db);
    let n = segs.len();
    assert!(segs.iter().enumerate().all(|(i, (a, b))| b - a <= 20.0 && (i == n - 1 || b - a >= 8.0)));
    assert_eq!(segs[0].0, 0.0);
    assert_eq!(segs[n - 1].1, 60.0);
    for i in 1..n {
        assert_eq!(segs[i].0, segs[i - 1].1);
        assert_eq!(db[(segs[i].0 * 100.0).round() as usize], -70);
    }
    assert_eq!(segments(&[0; 500]), [(0.0, 5.0)]);
}

#[test]
fn 拆成字_汉字一个一个_英文数字一串一个词_标点挂前一个字_引号括号不要() {
    let list = |t: &str| tokens_of(t).into_iter().map(|x| x.t + &x.mark).collect::<Vec<_>>();
    assert_eq!(list("大家好，我是星禾花园的小叶。"), ["大", "家", "好，", "我", "是", "星", "禾", "花", "园", "的", "小", "叶。"]);
    assert_eq!(list("这台iPhone15用AI，3.5折、50%的人说：“好。”"), ["这", "台", "iPhone15", "用", "AI，", "3.5", "折、", "50%", "的", "人", "说：", "好。"]);
    assert_eq!(list("I'm alone, all by myself. Je suis tout seul."), ["I'm", "alone,", "all", "by", "myself.", "Je", "suis", "tout", "seul."]);
    assert_eq!(list("（笑）呃……好吧？！"), ["笑", "呃…", "好", "吧？"]);
    assert!(tokens_of("").is_empty());
}

#[test]
fn 热词_替换表里应该是的那些_去重_去英文逗号_表坏了没有就不给() {
    let dir = std::env::temp_dir().join(format!("yx-a08-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("w.json");
    std::fs::write(&f, r#"{"星河花园":"星禾花园","星河":"星禾","兴河":"星禾","a":"B,C","x":3}"#).unwrap();
    assert_eq!(hotwords(&f), "星禾花园,星禾,BC");
    std::fs::write(&f, "坏的").unwrap();
    assert_eq!(hotwords(&f), "");
    assert_eq!(hotwords(&dir.join("没有.json")), "");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 配对_少的_多的_错的() {
    assert_eq!(pair(&chars("今天给大家"), &chars("今天大家")), [Some(0), Some(1), None, Some(2), Some(3)]);
    assert_eq!(pair(&chars("星禾"), &chars("星河")), [Some(0), Some(1)]);
    assert!(pair(&[], &s(&["a"])).is_empty());
}

fn grid(words: &[(&str, f64, f64)]) -> String {
    let mut out = format!("File type = \"ooTextFile\"\nObject class = \"TextGrid\"\n\nxmin = 0\nxmax = 9\ntiers? <exists>\nsize = 2\nitem []:\n    item [1]:\n        class = \"IntervalTier\"\n        name = \"words\"\n        xmin = 0\n        xmax = 9\n        intervals: size = {}\n", words.len());
    for (i, (t, s, e)) in words.iter().enumerate() {
        out += &format!("        intervals [{}]:\n            xmin = {s}\n            xmax = {e}\n            text = \"{t}\"\n", i + 1);
    }
    out + "    item [2]:\n        class = \"IntervalTier\"\n        name = \"phones\"\n        xmin = 0\n        xmax = 9\n        intervals: size = 1\n        intervals [1]:\n            xmin = 0\n            xmax = 1\n            text = \"j\"\n"
}

#[test]
fn 对齐结果_读词那层_静音不要_几个字的词平分_词典里没有的留空() {
    let words = words_of_grid(&grid(&[("", 0.0, 0.4), ("今天", 0.4, 0.8), ("sil", 0.8, 1.0), ("给", 1.0, 1.2), ("<unk>", 1.2, 1.6), ("好", 1.6, 1.6)]));
    assert_eq!(words.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ["今天", "给", "<unk>", "好"]);
    let r2 = |t: Option<(f64, f64)>| t.map(|(a, b)| ((a * 100.0).round() / 100.0, (b * 100.0).round() / 100.0));
    let times: Vec<_> = times_of(&s(&["今", "天", "给", "iphone", "好"]), &words).into_iter().map(r2).collect();
    assert_eq!(times, [Some((0.4, 0.6)), Some((0.6, 0.8)), Some((1.0, 1.2)), Some((1.2, 1.6)), None]);
    let w2 = vec![("里".to_string(), 4.5, 4.75), ("一".to_string(), 4.75, 4.79), ("天".to_string(), 7.19, 7.31)];
    let t2: Vec<_> = times_of(&s(&["里", "一", "天"]), &w2).into_iter().map(r2).collect();
    assert_eq!(t2, [Some((4.5, 4.75)), None, Some((7.19, 7.31))]);
    assert!(words_of_grid("坏的").is_empty());
}

#[test]
fn 没时间的字_摊在前后对上了的字中间有声音的地方_没地方就挤一挤_一个都不丢() {
    let v = voice(6, &[(1.0, 2.0), (3.0, 4.0)]);
    let mut run = tokens("一二三四");
    (run[0].s, run[0].e, run[3].s, run[3].e) = (1.0, 1.2, 3.8, 4.0);
    fill(&mut run, 0.0, 6.0, &v);
    assert!(ok(&run));
    assert!(run[1].s >= 1.2 && run[2].e <= 3.8 && v.on(run[1].s, run[1].s + 0.02) > 0.0);
    let mut tight = tokens("一二三");
    (tight[0].s, tight[0].e, tight[2].s, tight[2].e) = (1.0, 2.0, 2.0, 2.2);
    fill(&mut tight, 0.0, 6.0, &v);
    assert!(ok(&tight));
    let mut none = tokens("一二三");
    fill(&mut none, 0.0, 6.0, &v);
    assert!(ok(&none) && none[0].s >= 1.0 && none[2].e <= 4.01);
    let mut mute = tokens("一二");
    fill(&mut mute, 0.0, 1.0, &voice(6, &[]));
    assert!(ok(&mute));
    let tail = voice(6, &[(1.0, 2.1), (3.0, 4.0)]);
    let pause = |mark: &str| {
        let mut r = tokens("里一天");
        (r[0].s, r[0].e, r[2].s, r[2].e) = (1.0, 2.0, 3.0, 3.5);
        r[0].mark = mark.into();
        fill(&mut r, 0.0, 6.0, &tail);
        r
    };
    let after = pause("。");
    assert!(ok(&after) && after[1].s >= 3.0);
    let before = pause("");
    assert!(ok(&before) && before[1].e <= 2.11, "没标点照旧：摊在前一个字的尾音上");
    let mut sp = tokens("一二");
    spread(&mut sp, 1.0, 4.0, &v);
    assert!(sp[0].e <= 2.01 && sp[1].s >= 3.0);
}

#[test]
fn 没有对时间模型_按停顿一小句一小句对_字落在自己那句里() {
    let v = voice(6, &[(0.5, 1.5), (2.5, 2.8), (3.5, 5.0)]);
    let mut parts = vec![tokens("大家好呃今天不错")];
    by_pauses(&mut parts, &[(0.0, 6.0)], &v, |islands| {
        assert_eq!(islands.len(), 3);
        vec![s(&["大", "佳", "好"]), s(&["呃"]), chars("今天不错")]
    });
    let p = &parts[0];
    assert!(ok(p));
    assert!(p[2].e <= 1.52 && p[3].s >= 2.5 && p[3].e <= 2.82 && p[4].s >= 3.5);
    let mut done = vec![tokens("一二三")];
    done[0][0].s = 1.0;
    done[0][1].s = 1.0;
    by_pauses(&mut done, &[(0.0, 6.0)], &v, |_| panic!("不该再认"));
}
