
use crate::verify::{self, CueTime, Expect};
use crate::{Ctx, Status};
use std::collections::BTreeMap;
use std::path::PathBuf;
use yunxin_core::{
    duration, secs, AudioProps, Clip, CueInput, Editor, Fps, Id, Op, Project, Source, Speed, TrackKind, Us, Visual,
};

#[derive(Default)]
pub struct State {
    pub editor: Option<Editor>,
    pub yxproj: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub expect: Option<Expect>,
}

const W: u32 = 1080;
const H: u32 = 1920;

fn ed(ctx: &mut Ctx) -> Result<&mut Editor, Status> {
    ctx.state.editor.as_mut().ok_or_else(|| Status::Fail("前面的步骤没跑成，没有草稿".into()))
}

fn new_draft(ctx: &mut Ctx) -> Status {
    let p = Project::new(W, H, Fps::new(30, 1));
    let file = ctx.work.join("e2e.yxproj");
    if let Err(e) = p.save(&file) {
        return Status::Fail(e.message);
    }
    match Project::load(&file) {
        Ok(q) if q == p => {}
        Ok(_) => return Status::Fail("存了再读，内容变了".into()),
        Err(e) => return Status::Fail(e.message),
    }
    ctx.state.yxproj = Some(file);
    ctx.state.editor = Some(Editor::new(p));
    Status::Pass(format!("{W}x{H} 30fps，已存盘并读回一致"))
}

fn add_video(ctx: &mut Ctx) -> Status {
    if !ctx.sample.is_file() {
        return Status::Fail(format!("样例视频不在：{}（用 YX_E2E_SAMPLE 指定）", ctx.sample.display()));
    }
    let tools = match yunxin_media::Tools::locate(None) {
        Ok(t) => t,
        Err(e) => return Status::Fail(format!("找不到 ffmpeg：{e}")),
    };
    let info = match yunxin_media::probe(&tools, &ctx.sample) {
        Ok(i) => i,
        Err(e) => return Status::Fail(format!("读素材失败：{e}")),
    };
    let assets = ctx.work.join("assets");
    let _ = std::fs::create_dir_all(&assets);
    let link = assets.join("sample.mp4");
    if let Err(e) = std::os::unix::fs::symlink(&ctx.sample, &link) {
        return Status::Fail(format!("链样例视频失败：{e}"));
    }
    let dur: Us = secs(info.duration);
    let editor = match ed(ctx) {
        Ok(e) => e,
        Err(s) => return s,
    };
    let main = editor.project.tracks.iter().find(|t| t.main).map(|t| t.id.clone()).unwrap_or_else(|| Id("t1".into()));
    let clip = Clip {
        id: Id("c_sample".into()),
        name: "样例".into(),
        source: Source::Video { path: "assets/sample.mp4".into(), duration: Some(dur) },
        start: 0,
        src_in: 0,
        src_out: dur,
        speed: Speed::default(),
        reverse: false,
        disabled: false,
        link: None,
        visual: Visual::default(),
        audio: AudioProps::default(),
        keyframes: BTreeMap::new(),
        transition: None,
        ..Default::default()
    };
    if let Err(e) = editor.apply(&[Op::AddClip { track: main, clip }], "放素材") {
        return Status::Fail(e.message);
    }
    let got = duration(&editor.project);
    if (got - dur).abs() > 1000 {
        return Status::Fail(format!("放进去后片子长 {got}µs，素材长 {dur}µs"));
    }
    Status::Pass(format!("素材 {:.2}s，{}x{}", info.duration, info.video.as_ref().map_or(0, |v| v.width), info.video.as_ref().map_or(0, |v| v.height)))
}

fn split(ctx: &mut Ctx) -> Status {
    let editor = match ed(ctx) {
        Ok(e) => e,
        Err(s) => return s,
    };
    let before = editor.project.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    for at in [10.0, 20.0] {
        if let Err(e) = editor.apply(&[Op::Split { clip: pick(editor, at), at: secs(at) }], "分割") {
            return Status::Fail(e.message);
        }
    }
    let after = editor.project.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    if after != before + 2 {
        return Status::Fail(format!("切两刀后应该多 2 个片段，实际 {before} → {after}"));
    }
    Status::Pass("在 10s、20s 各切一刀，3 个片段".into())
}

fn pick(editor: &Editor, t: f64) -> Id {
    let us = secs(t);
    editor.project.tracks.iter().find(|x| x.main).and_then(|x| x.clips.iter().find(|c| c.start <= us && us < c.end())).map(|c| c.id.clone()).unwrap_or_else(|| Id("?".into()))
}

fn delete(ctx: &mut Ctx) -> Status {
    let editor = match ed(ctx) {
        Ok(e) => e,
        Err(s) => return s,
    };
    let before = duration(&editor.project);
    let mid = pick(editor, 15.0);
    if let Err(e) = editor.apply(&[Op::Delete { clips: vec![mid], ripple: true }], "删除") {
        return Status::Fail(e.message);
    }
    let after = duration(&editor.project);
    let want = before - secs(10.0);
    if (after - want).abs() > 1000 {
        return Status::Fail(format!("删掉中间 10 秒后应该长 {:.2}s，实际 {:.2}s", want as f64 / 1e6, after as f64 / 1e6));
    }
    Status::Pass(format!("删中间 10s 并补齐，片子 {:.2}s", after as f64 / 1e6))
}

fn captions(ctx: &mut Ctx) -> Status {
    let yxproj = ctx.state.yxproj.clone();
    let editor = match ed(ctx) {
        Ok(e) => e,
        Err(s) => return s,
    };
    let track = Id("t_cap".into());
    let mut ops = vec![Op::AddTrack { kind: TrackKind::Caption, at: None, name: "字幕".into(), id: Some(track.clone()) }];
    let cues = [(1.0, 3.0, "第一条字幕：大家好"), (12.0, 14.0, "第二条字幕：这里是中间"), (22.0, 24.0, "第三条字幕：快结束了")];
    for (s, e, text) in cues {
        ops.push(Op::AddCue { track: track.clone(), cue: CueInput { start: secs(s), end: secs(e), text: text.into(), words: vec![], second: None }, id: None });
    }
    if let Err(e) = editor.apply(&ops, "加字幕") {
        return Status::Fail(e.message);
    }
    if let Some(f) = &yxproj {
        if let Err(e) = editor.project.save(f).and_then(|_| Project::load(f).map(|_| ())) {
            return Status::Fail(e.message);
        }
    }
    let total = duration(&editor.project) as f64 / 1e6;
    ctx.state.expect = Some(Expect { duration: total, size: (W, H), cues: cues.iter().map(|(s, e, _)| CueTime { start: *s, end: *e }).collect() });
    Status::Pass(format!("字幕轨 + {} 条字幕，字幕不算进片长（{total:.2}s）", cues.len()))
}

fn export_step(ctx: &mut Ctx) -> Status {
    if let Ok(p) = std::env::var("YX_E2E_OUT") {
        ctx.state.out = Some(PathBuf::from(&p));
        return Status::Pass(format!("使用现成的成片 {p}（没跑导出）"));
    }
    let work = ctx.work.clone();
    let editor = match ed(ctx) {
        Ok(e) => e,
        Err(s) => return s,
    };
    let t = std::time::Instant::now();
    let opts = yunxin_export::ExportOptions::new(work.join("out.mp4"));
    match yunxin_export::export_project(&editor.project, &work, &opts, &yunxin_core::Reporter::silent()) {
        Ok(path) => {
            let secs = t.elapsed().as_secs_f64();
            ctx.state.out = Some(path.clone());
            Status::Pass(format!("导出 {}，用时 {secs:.1}s", path.display()))
        }
        Err(e) => Status::Fail(format!("导出失败：{e}")),
    }
}

fn verify_step(ctx: &mut Ctx, f: fn(&std::path::Path, &Expect, &std::path::Path) -> Result<String, String>) -> Status {
    let (Some(out), Some(ex)) = (ctx.state.out.clone(), ctx.state.expect.clone()) else {
        return Status::Pending("等导出出成片".into());
    };
    match f(&out, &ex, &ctx.work.join("grabs")) {
        Ok(m) => Status::Pass(m),
        Err(e) => Status::Fail(e),
    }
}

fn v_duration(ctx: &mut Ctx) -> Status {
    verify_step(ctx, |f, e, _| verify::check_basic(f, e))
}
fn v_captions(ctx: &mut Ctx) -> Status {
    verify_step(ctx, verify::check_captions)
}
fn v_black(ctx: &mut Ctx) -> Status {
    verify_step(ctx, |f, _, _| verify::check_black(f))
}

pub const STEPS: [crate::Step; 9] = [
    ("1 新建草稿", new_draft),
    ("2 放样例视频", add_video),
    ("3a 切两刀", split),
    ("3b 删掉中间一段", delete),
    ("3c 加字幕", captions),
    ("4 导出 mp4", export_step),
    ("5a 校验：总长、画面大小、音画同步", v_duration),
    ("5b 校验：字幕看得见（抓帧）", v_captions),
    ("5c 校验：没有黑帧", v_black),
];
