
use talk::marks::{auto_marks, rows_of, Cut, Kind};
use talk::plan::plan_cuts;
use talk::transcript::{spoken, Transcript};
use talk::voice::{unheard, Voice};

fn fixture(ext: &str) -> std::path::PathBuf {
    std::env::var_os("YX_E2E_TALK_FIXTURES")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"))
        .join(format!("验收口播.{ext}"))
}

fn bytes(ext: &str) -> Vec<i8> {
    std::fs::read(fixture(ext)).unwrap().into_iter().map(|b| b as i8).collect()
}

const EXPECTED: [(f64, f64); 6] = [(3.43, 6.52), (10.735, 11.585), (14.52, 15.35), (19.625, 24.395), (26.41, 27.36), (30.25, 31.34)];

#[test]
fn 规则标的刀口跟现版一模一样() {
    let t: Transcript = serde_json::from_str(&std::fs::read_to_string(fixture("chars.json")).unwrap()).unwrap();
    assert_eq!(t.lines, talk::transcript::lines_of(&t.chars), "分行跟现版一样");
    let v = Voice::new(bytes("voice.bin"));
    let odd = unheard(&bytes("levels.bin"), &t.chars);
    assert!(odd.is_empty());
    let live: Vec<usize> = (0..t.chars.len()).collect();
    let rows = rows_of(&t.chars, &t.lines, &live, v.seconds(), &odd);
    let said = spoken(&t.chars, &vec![], &Default::default());
    let cuts = auto_marks(&t.chars, &rows, &said, 0.7);

    type Picked = (Kind, Option<usize>, Option<usize>, Option<i64>);
    let picked: Vec<Picked> = cuts.iter().map(|c| (c.kind, c.from, c.to, c.after)).collect();
    for want in [
        (Kind::Retake, Some(12), Some(18), None),
        (Kind::Filler, Some(35), Some(35), None),
        (Kind::Stutter, Some(47), Some(49), None),
        (Kind::Misspeak, Some(68), Some(76), None),
        (Kind::Filler, Some(84), Some(85), None),
        (Kind::Pause, None, None, Some(67)),
        (Kind::Pause, None, None, Some(95)),
    ] {
        assert!(picked.contains(&want), "少了 {want:?}，标了 {cuts:#?}");
    }
    assert_eq!(cuts.len(), 7, "{cuts:#?}");
    let why: Vec<&str> = cuts.iter().map(Cut::why).collect();
    assert!(why.contains(&"重说，留第3行"), "{why:?}");
    assert!(why.contains(&"重复「我们的」"), "{why:?}");
    let kept = talk::transcript::text_of(&t.chars[77..=83], false);
    assert!(why.contains(&format!("改口，留「{kept}」").as_str()), "{why:?}");

    let plan = plan_cuts(&t.chars, &live, &cuts, &v, |_, _| true, &odd);
    assert_eq!(plan.ranges, EXPECTED);
    assert!((plan.seconds() - 11.58).abs() < 0.005, "{}", plan.seconds());
    assert!(plan.rough.is_empty());
}

#[test]
fn 现版存的标记_算出的刀口也一样() {
    let t: Transcript = serde_json::from_str(&std::fs::read_to_string(fixture("chars.json")).unwrap()).unwrap();
    #[derive(serde::Deserialize)]
    struct Marks {
        cuts: Vec<Cut>,
    }
    let m: Marks = serde_json::from_str(&std::fs::read_to_string(fixture("marks.json")).unwrap()).unwrap();
    let cuts: Vec<Cut> = m.cuts.into_iter().filter(|c| c.kind != Kind::Aside).collect();
    let v = Voice::new(bytes("voice.bin"));
    let live: Vec<usize> = (0..t.chars.len()).collect();
    assert_eq!(plan_cuts(&t.chars, &live, &cuts, &v, |_, _| true, &[]).ranges, EXPECTED);
}
