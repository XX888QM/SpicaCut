
use talk::captions::{cues_of, subtitle_end, Cue, Rules, Word};
use talk::marks::{auto_marks, rows_of, Cut, Kind};
use talk::script::units_of;
use talk::transcript::{spoken, Transcript};
use talk::two::{apply_two, TwoLine};
use talk::Char;

fn speak(parts: &[(&str, f64)]) -> Vec<Char> {
    let mut out = vec![];
    let mut at = 0.5;
    for &(text, pause) in parts {
        for u in units_of(text) {
            let t: String = u.chars().filter(|c| c.is_alphanumeric()).collect();
            let p: String = u.chars().filter(|c| !c.is_alphanumeric()).collect();
            out.push(Char(t, at, at + 0.2, p));
            at += 0.2;
        }
        at += pause;
    }
    out
}

fn marks(parts: &[(&str, f64)]) -> (Vec<Char>, Vec<Cut>) {
    let t = Transcript::new(speak(parts));
    let live: Vec<usize> = (0..t.chars.len()).collect();
    let end = t.chars.last().unwrap().2 + 0.3;
    let rows = rows_of(&t.chars, &t.lines, &live, end, &[]);
    let cuts = auto_marks(&t.chars, &rows, &spoken(&t.chars, &vec![], &Default::default()), 0.7);
    (t.chars, cuts)
}

fn left(chars: &[Char], cuts: &[Cut]) -> String {
    let del = talk::marks::deleted(cuts);
    chars.iter().enumerate().filter(|(k, _)| !del.contains(k)).map(|(_, c)| c.0.as_str()).collect()
}

#[test]
fn 同一行里说一半重来_留后一遍() {
    let (c, cuts) = marks(&[("这次带各位看看。这次带各位看看我们的花", 0.3)]);
    assert_eq!(left(&c, &cuts), "这次带各位看看我们的花");
}

#[test]
fn 改口_留改过的() {
    let (c, cuts) = marks(&[("花圃共有三十六盆，不对，花圃共有三十二盆。", 0.3)]);
    assert_eq!(left(&c, &cuts), "花圃共有三十二盆");
    assert_eq!(cuts[0].kind, Kind::Misspeak);
    let (c, cuts) = marks(&[("种子共有三千八，不对，三千六。", 0.3)]);
    assert_eq!(left(&c, &cuts), "种子共有三千六");
}

#[test]
fn 语气词_呃嗯那个就是() {
    let (c, cuts) = marks(&[("呃，那个，我们呃浇花，就是，很方便。", 0.3)]);
    assert_eq!(left(&c, &cuts), "我们浇花很方便");
    assert!(cuts.iter().all(|x| x.kind == Kind::Filler && x.why().starts_with("语气词")), "{cuts:?}");
}

#[test]
fn 连着说两遍_删前一遍() {
    let (c, cuts) = marks(&[("我们我们走吧", 0.3)]);
    assert_eq!(left(&c, &cuts), "我们走吧");
}

#[test]
fn 不该删的不删() {
    for text in ["这件事我们研究研究再说", "我们的花很香。我们的花很漂亮。", "谢谢大家。谢谢大家。", "额度不够了", "这样做不对的", "好的"] {
        let (c, cuts) = marks(&[(text, 0.3)]);
        let bare: String = c.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(left(&c, &cuts), bare, "{text}：{cuts:?}");
    }
}

#[test]
fn 长停顿压到07秒_片尾长空和删掉的行后面的不压() {
    let (c, cuts) = marks(&[("大家好", 2.0), ("今天说浇花", 0.3)]);
    assert_eq!(cuts, [Cut::pause(1, "停顿太长", 2, 0.7)]);
    assert_eq!(left(&c, &cuts), "大家好今天说浇花");
    let (_, cuts) = marks(&[("呃", 2.0), ("今天说浇花", 0.3)]);
    assert!(cuts.iter().all(|x| x.kind != Kind::Pause), "{cuts:?}");
}

#[test]
fn 一个字都不剩就不删() {
    let (c, cuts) = marks(&[("呃", 0.3)]);
    assert_eq!(left(&c, &cuts), "呃");
}

#[test]
fn 改字_落回原来的字上_时间不变() {
    let mut t = Transcript::new(speak(&[("我是星河花园的小叶", 0.3)]));
    let table = vec![("星河".to_string(), "星禾".to_string())];
    assert_eq!(t.line_text(1, &table).unwrap(), "我是星禾花园的小叶");
    t.fix_line(1, "我是星禾花园的小王", &table).unwrap();
    assert_eq!(t.line_text(1, &table).unwrap(), "我是星禾花园的小王");
    assert_eq!(t.fixes.len(), 1);
    assert!(t.fix_line(1, "，。", &table).is_err());
    assert!(t.fix_line(9, "好", &table).is_err());
    t.fix_line(1, "", &table).unwrap();
    assert!(t.fixes.is_empty());
}

fn words(text: &str, step: f64) -> Vec<Word> {
    units_of(text).iter().enumerate().map(|(i, u)| Word::new(u, i as f64 * step, i as f64 * step + step)).collect()
}
fn printed(ws: &[Word]) -> Vec<String> {
    cues_of(ws, &Rules::default()).iter().map(|c| c.words.iter().map(|w| w.0.as_str()).collect()).collect()
}

#[test]
fn 断句_逗号两边够4个字才断_句尾逗号句号去掉() {
    assert_eq!(printed(&words("为了不再剪视频，我做了一个通用的视频agent", 0.2)), ["为了不再剪视频", "我做了一个通用的视频agent"]);
    assert_eq!(printed(&words("好，我们开始吧。", 0.2)), ["好，我们开始吧"]);
    assert_eq!(subtitle_end("你好吗？"), "你好吗？");
    assert_eq!(subtitle_end("Hello, world."), "Hello, world.");
}

#[test]
fn 断句_停半秒必断_空两秒另起() {
    let mut w = words("今天天气不错我们出去玩", 0.2);
    for x in w.iter_mut().skip(6) {
        x.s += 0.6;
        x.e += 0.6;
    }
    assert_eq!(printed(&w), ["今天天气不错", "我们出去玩"]);
    let cues = cues_of(&w, &Rules::default());
    assert!(cues[0].end <= cues[1].start && cues[0].end - cues[0].start >= 0.7);
}

#[test]
fn 译文放回_编号和原文都对上才放() {
    let cue = |id: &str, text: &str| Cue { id: id.into(), start: 1.0, end: 2.0, settings: String::new(), text: text.into() };
    let cues = [cue("c1", "你好"), cue("c2", "再见")];
    let lines = [TwoLine { id: "c1".into(), text: "你好".into(), two: " Hi  there ".into() }, TwoLine { id: "c2".into(), text: "改过了".into(), two: "Bye".into() }];
    let plain = |t: &str| t.to_string();
    let esc = |t: &str| t.replace('&', "&amp;");
    let (out, n) = apply_two(&cues, plain, &lines, false, esc);
    assert_eq!(n, 1);
    assert_eq!(out[0].text, "你好\n<c.two>Hi there</c>");
    assert_eq!(out[1].text, "再见");
    let (off, _) = apply_two(&out, plain, &[], true, esc);
    assert_eq!(off[0].text, "你好");
}
