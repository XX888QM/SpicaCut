
use serde_json::json;
use talk::captions::{retime_cues, Cue, Word};
use talk::script::{check_script, match_script, spaced, units_of, ScriptError, ScriptMatch};
use talk::two::{is_chinese, join_two, split_two, translate_ask, translations, Lang};

fn say(text: &str, a: f64) -> Vec<Word> {
    units_of(text).iter().enumerate().map(|(i, t)| Word::new(t, a + i as f64 * 0.2, a + (i + 1) as f64 * 0.2)).collect()
}
fn texts(m: &ScriptMatch) -> Vec<String> {
    m.lines.iter().map(|l| l.iter().map(|w| w.t.as_str()).collect()).collect()
}
fn m(text: &str, heard: &[Word]) -> ScriptMatch {
    match_script(text, heard).unwrap()
}

#[test]
fn 拆字_标点跟前一个字_前引号跟后一个字_英文一个词_接起来还是原话() {
    assert_eq!(units_of("来看“新花”，iPhone 17！"), ["来", "看", "“新", "花”，", "iPhone ", "17！"]);
    assert!(units_of("……").is_empty());
}

#[test]
fn 听错的字照稿子写_时间照听到的() {
    let r = m("大家好，欢迎来到星禾花园。", &say("大家好欢迎来到星河花园", 1.0));
    assert_eq!(texts(&r), ["大家好，欢迎来到星禾花园。"]);
    assert_eq!(r.lines[0][7].t, "星");
    assert!((r.lines[0][8].s - 2.6).abs() < 1e-6, "“禾”在听成“河”的地方");
    assert!(r.missed.is_empty() && r.extra.is_empty());
}

#[test]
fn 少听_多听一两个字_照稿子_一个字都不丢_时间往后走() {
    let r = m("今天这朵花真的很漂亮啊", &say("今天这花呢真的很漂亮", 0.0));
    assert_eq!(texts(&r), ["今天这朵花真的很漂亮啊"]);
    let l = &r.lines[0];
    for (i, w) in l.iter().enumerate() {
        assert!(w.e > w.s && (i == 0 || w.s >= l[i - 1].s - 1e-9), "{} {}", w.t, w.s);
    }
}

#[test]
fn 数字写法不一样_稿子写3800_说的是三千八百() {
    let r = m("花园共有3800株花", &say("花园共有三千八百株花", 0.0));
    assert_eq!(texts(&r), ["花园共有3800株花"]);
    let n = r.lines[0].iter().find(|w| w.t == "3800").unwrap();
    assert!((n.s - 0.8).abs() < 1e-6 && (n.e - 1.6).abs() < 1e-6);
}

#[test]
fn 稿子上有一句没说_不写_报出来() {
    let r = m("大家好我是小叶\n这一句今天我忘了说\n记得常来赏花再走", &[say("大家好我是小叶", 0.0), say("记得常来赏花再走", 3.0)].concat());
    assert_eq!(texts(&r), ["大家好我是小叶", "记得常来赏花再走"]);
    assert_eq!(r.missed, ["这一句今天我忘了说"]);
}

#[test]
fn 说了稿子上没有的_照听到的写_说了两遍的_稿子对后一遍() {
    let r = m("大家好我是小叶。记得常来赏花。", &[say("大家好我是小叶", 0.0), say("对了昨天下了场大雨", 3.0), say("记得常来赏花", 6.0)].concat());
    assert_eq!(texts(&r)[0], "大家好我是小叶。记得常来赏花。");
    assert_eq!(r.extra, ["对了昨天下了场大雨"]);
    let again = m("这次带各位看看一朵花", &[say("这次带各位看看", 0.0), say("这次带各位看看一朵花", 5.0)].concat());
    assert!(again.lines[0][0].s >= 5.0, "对的是后一遍");
    assert_eq!(again.extra[0], "这次带各位看看");
}

#[test]
fn 稿子只有一句_后面还说了好多_同样的字后面又出现_也不会配到后面去() {
    let r = m("应该见过那种一枝长出19朵的花", &[say("应该见过那种一枝长出十九朵二十九朵的花", 0.0), say("一枝十九朵的粉色花开满山坡三千朵", 6.0)].concat());
    assert!(r.lines[0].last().unwrap().e < 4.2, "最后一个字在 {}", r.lines[0].last().unwrap().e);
    assert_eq!(r.extra.len(), 1);
}

#[test]
fn 稿子上一个字_却听到一大串_字不拖那么长() {
    let r = m("园内3800株花苗哦", &say("园内三千八然后呢我再给大家说一下别的植物品种株花苗哦", 0.0));
    let n = r.lines[0].iter().find(|w| w.t == "3800").unwrap();
    assert!(n.e - n.s < 1.2);
    assert_eq!(r.extra.len(), 1);
}

#[test]
fn 稿子长_跳着说_中间一整段没说_前后都对得上() {
    let (a, b, c) = ("咱们园里新种了三十株向日葵苗", "这一段是讲施肥的内容太长了我就不念了", "喜欢的朋友可以带着相机来拍照");
    let r = m(&format!("{a}\n{b}\n{c}"), &[say(a, 0.0), say(c, 5.0)].concat());
    assert_eq!(texts(&r), [a, c]);
    assert_eq!(r.missed, [b]);
}

#[test]
fn 拿错稿子_对上的很少_拒绝() {
    let heard = say("这次带各位看看刚刚发芽的向日葵", 0.0);
    assert!(m("春眠不觉晓处处闻啼鸟夜来风雨声花落知多少", &heard).ratio < 0.2);
    assert_eq!(m("", &say("你好", 0.0)).ratio, 0.0);
    assert!(matches!(check_script("春眠不觉晓处处闻啼鸟夜来风雨声花落知多少", &heard), Err(ScriptError::Wrong(_))));
    assert_eq!(check_script("……", &heard), Err(ScriptError::Empty));
    assert!(check_script("这次带各位看看刚刚发芽的向日葵", &heard).is_ok());
}

#[test]
fn 英文词之间有空格_中文没有() {
    let w: Vec<Word> = ["Hello,", "world", "你", "好", "iPhone", "17"].iter().map(|t| Word::new(t, 0.0, 1.0)).collect();
    assert_eq!(spaced(&w).iter().map(|w| w.t.as_str()).collect::<String>(), "Hello, world你好iPhone 17");
}

#[test]
fn 双语_加_换_去掉第二行_剪掉主行的字_译文跟着走() {
    let one = "<00:00:01.000>你<00:00:01.200>好";
    let two = join_two(one, Some("Hi &amp; bye"), "00:00:01.000");
    assert_eq!(two, format!("{one}\n<00:00:01.000><c.two>Hi &amp; bye</c>"));
    assert_eq!(join_two(&two, Some("Hey"), "00:00:01.000"), format!("{one}\n<00:00:01.000><c.two>Hey</c>"));
    assert_eq!(join_two(&two, None, ""), one);
    assert_eq!(split_two(&two), (one.to_string(), Some("Hi &amp; bye".to_string())));
    let cue = |id: &str, start, end, text: String| Cue { id: id.into(), start, end, settings: String::new(), text };
    let vtt = [cue("c1", 1.0, 2.0, two.clone()), cue("c2", 2.0, 3.0, join_two("<00:00:02.000>再<00:00:02.500>见", Some("Bye"), "00:00:02.000"))];
    let cut = retime_cues(&vtt, &[(1.0, 1.95)]);
    assert_eq!(cut.len(), 1, "主行剪光了，译文不单独留着");
    assert_eq!(cut[0].text, "<00:00:01.050>再<00:00:01.550>见\n<00:00:01.050><c.two>Bye</c>");
}

#[test]
fn 看得出是中文还是外文() {
    assert!(is_chinese("我们的 iPhone 很便宜哦"));
    assert!(!is_chinese("We sell cars in 西安"));
}

#[test]
fn 译文_条数要正好_空的不收() {
    assert_eq!(translations(&json!({ "lines": [" Hi  there ", "Bye"] }), 2).unwrap(), ["Hi there", "Bye"]);
    assert!(translations(&json!({ "lines": ["Hi"] }), 2).unwrap_err().contains("要 2 条译文，来了 1 条"));
    assert!(translations(&json!({ "lines": ["Hi", " "] }), 2).unwrap_err().contains("来了 1 条"));
    let ask = translate_ask(&["你好".to_string()], Lang::En);
    assert!(ask.contains("翻译成英文") && ask.contains("正好 1 个") && ask.contains("[\"你好\"]"));
}
