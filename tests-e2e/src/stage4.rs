
use crate::app_stages::{self, js_with};
use crate::verify;
use crate::{Ctx, Status};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const W: usize = 270;
const H: usize = 480;
const CELL: usize = 15;
const MW: usize = 540;
const MH: usize = 960;
const MCELL: usize = 30;

fn pre(ctx: &Ctx) -> String {
    format!(
        "const SAMPLE={s};H.mk=async(secs)=>{{const i=await inv('project_create',{{name:'s4'}});const id=i.id;let c=await inv('project_open',{{id}});const it=(await inv('media_import',{{id,paths:[SAMPLE]}}))[0];\
         c=await inv('edit_apply',{{id,ops:[{{op:'add_clip',track:H.main(c.project).id,clip:{{id:'c1',name:'样例',source:{{type:'video',path:it.path,duration:it.duration}},start:0,src_in:0,src_out:secs===undefined?it.duration:secs*1e6}}}}]}});return id;}};\
         H.exp=async(id,out,timeout=240)=>{{const job=await inv('export_start',{{id,options:{{output:out}}}});const done=await H.until(()=>ev('export:progress').filter(e=>e.job===job.job&&['done','failed','cancelled'].includes(e.state)).slice(-1)[0],timeout*1000);\
         if(!done)throw new Error('导出 '+timeout+' 秒没结束');if(done.state!=='done')throw new Error('导出失败：'+(done.error||done.state));return done;}};\
         H.run=(id,name,input)=>inv('feature_run',{{id,name,input}});H.proj=async(id)=>(await inv('project_open',{{id}})).project;",
        s = json!(ctx.sample)
    )
}

fn out_path(ctx: &Ctx, name: &str) -> PathBuf {
    let d = ctx.work.join("s4");
    let _ = std::fs::create_dir_all(&d);
    d.join(name)
}

fn run(ctx: &mut Ctx, name: &str, body: &str, secs: u64) -> Result<Value, Status> {
    let code = format!("{}const OUT={};{}", pre(ctx), json!(out_path(ctx, name)), body);
    js_with(ctx, &code, secs)
}

fn baseline(ctx: &Ctx) -> Result<PathBuf, Status> {
    let p = out_path(ctx, "baseline.mp4");
    if p.is_file() {
        Ok(p)
    } else {
        Err(Status::Pending("等第 0 步（对照成片）做好".into()))
    }
}

fn changed(base: &Path, file: &Path, t: f64) -> Result<(Vec<verify::Cell>, usize), String> {
    changed_at(base, file, t, (W, H, CELL))
}

fn changed_at(base: &Path, file: &Path, t: f64, (w, h, cell): (usize, usize, usize)) -> Result<(Vec<verify::Cell>, usize), String> {
    let (a, b) = (verify::gray(base, t, w, h)?, verify::gray(file, t, w, h)?);
    let all = verify::cells(&a, &b, w, h, cell);
    let total = all.len();
    Ok((all.into_iter().filter(|c| c.2 > 0.04).collect(), total))
}

fn fail(e: impl Into<String>) -> Status {
    Status::Fail(e.into())
}


fn s0_baseline(ctx: &mut Ctx) -> Status {
    if let Err(s) = run(ctx, "baseline.mp4", "const id=await H.mk(6);await H.exp(id,OUT);return 1;", 280) {
        return s;
    }
    match verify::check_media(&out_path(ctx, "baseline.mp4"), 6.0, (1080, 1920), true) {
        Ok(m) => Status::Pass(format!("对照成片（样例前 6 秒原样）：{m}")),
        Err(e) => fail(e),
    }
}


fn s1_template(ctx: &mut Ctx) -> Status {
    let body = "const i=await inv('project_create',{name:'tpl'});const id=i.id;let c=await inv('project_open',{id});\
        c=await inv('edit_apply',{id,ops:[{op:'add_clip',track:H.main(c.project).id,clip:{id:'c_tpl',name:'燃起来',source:{type:'template',template:'burn',params:{},duration:12.5e6},start:0,src_in:0,src_out:12.5e6}}]});\
        await H.exp(id,OUT);return H.total(c.project);";
    if let Err(s) = run(ctx, "template.mp4", body, 300) {
        return s;
    }
    let f = out_path(ctx, "template.mp4");
    let m = match verify::check_media(&f, 12.5, (1080, 1920), false) {
        Ok(m) => m,
        Err(e) => return fail(e),
    };
    let times = [1.0, 2.0, 4.0, 6.5, 7.5, 9.0, 10.0, 11.0];
    let mut frames = Vec::new();
    for t in times {
        match verify::gray(&f, t, W, H) {
            Ok(g) => frames.push(g),
            Err(e) => return fail(e),
        }
    }
    let rich = frames.iter().filter(|g| verify::mean_std(g).1 > 8.0).count();
    let d = verify::mean_diff(&frames[0], &frames[2]);
    if rich < 5 {
        return fail(format!("{} 个取样时刻里只有 {rich} 个有内容，模板大半是空白", times.len()));
    }
    if d < 0.02 {
        return fail(format!("模板 1 秒和 4 秒的画面几乎一样（差 {d:.3}），动画没动"));
    }
    match verify::black_segments(&f, 0.5) {
        Ok(b) if b.iter().all(|(s, e)| e - s <= 1.5) => {
            let note = if b.is_empty() { String::new() } else { format!("；注意 {:.1}–{:.1}s 画面接近全黑（模板页间的暗场，是不是本意请 A16 看一眼）", b[0].0, b[0].1) };
            Status::Pass(format!("自带模板「燃起来」导出 {m}：{} 个取样时刻里 {rich} 个有内容，1 秒和 4 秒画面不同（差 {d:.2}）{note}", times.len()))
        }
        Ok(b) => fail(format!("有超过 1.5 秒的黑帧段：{b:?}")),
        Err(e) => fail(e),
    }
}


fn s2_sticker(ctx: &mut Ctx) -> Status {
    let base = match baseline(ctx) {
        Ok(b) => b,
        Err(s) => return s,
    };
    let body = "const id=await H.mk(6);\
        await inv('edit_apply',{id,ops:[{op:'add_track',kind:'sticker',name:'贴纸',id:'t_stk'},{op:'add_clip',track:'t_stk',clip:{id:'k1',name:'弯箭头',source:{type:'sticker',name:'arrow'},start:1e6,src_in:0,src_out:3e6,visual:{anim:{in:{name:'sticker-draw',duration:600000}}}}}]});\
        await H.exp(id,OUT);return 1;";
    if let Err(s) = run(ctx, "sticker.mp4", body, 300) {
        return s;
    }
    let f = out_path(ctx, "sticker.mp4");
    if let Err(e) = verify::check_media(&f, 6.0, (1080, 1920), true) {
        return fail(e);
    }
    let n = |t: f64| changed(&base, &f, t).map(|c| c.0.len());
    let (early, drawn, after) = match (n(1.12), n(3.0), n(5.0)) {
        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return fail(e),
    };
    if drawn < 3 {
        return fail(format!("3 秒处贴纸没出现（变化的格子只有 {drawn} 个）"));
    }
    if early >= drawn {
        return fail(format!("画出动画没生效：开头 0.12 秒处已有 {early} 格变化，画完后才 {drawn} 格（应该是一笔一笔画出来，开头更少）"));
    }
    if after > 2 {
        return fail(format!("贴纸时间结束后（5 秒）画面还有 {after} 格不一样"));
    }
    Status::Pass(format!("贴纸「弯箭头」一笔画出：开头 {early} 格 → 画完 {drawn} 格 → 结束后 {after} 格；导出 6.00s"))
}


fn s3_fx(ctx: &mut Ctx) -> Status {
    let base = match baseline(ctx) {
        Ok(b) => b,
        Err(s) => return s,
    };
    let body = "const id=await H.mk(6);let p=await H.proj(id);const first=H.at(p,1e6).id;\
        let c=await inv('edit_apply',{id,ops:[{op:'split',clip:first,at:3e6}]});const second=H.at(c.project,4e6).id;\
        c=await inv('edit_apply',{id,ops:[{op:'add_transition',clip:second,kind:'dissolve',duration:800000},{op:'set',clip:first,path:'/visual/filter',value:{name:'cream',intensity:1}},\
        {op:'add_track',kind:'effect',name:'特效',id:'t_fx'},{op:'add_clip',track:'t_fx',clip:{id:'e1',name:'光斑',source:{type:'effect',name:'bokeh',params:{}},start:0,src_in:0,src_out:6e6}}]});\
        await H.exp(id,OUT);const tr=H.main(c.project).clips.map(x=>x.transition?x.transition.kind:null);return {tr,total:H.total(c.project)};";
    let r = match run(ctx, "fx.mp4", body, 300) {
        Ok(v) => v,
        Err(s) => return s,
    };
    if !r["tr"].as_array().is_some_and(|a| a.iter().any(|x| x == "dissolve")) {
        return fail(format!("草稿里没有叠化转场：{r}"));
    }
    let f = out_path(ctx, "fx.mp4");
    let m = match verify::check_media(&f, 6.0, (1080, 1920), true) {
        Ok(m) => m,
        Err(e) => return fail(e),
    };
    let mut diffs = Vec::new();
    for t in [1.0, 3.0, 5.0] {
        match (verify::gray(&base, t, W, H), verify::gray(&f, t, W, H)) {
            (Ok(a), Ok(b)) => diffs.push(verify::mean_diff(&a, &b)),
            (Err(e), _) | (_, Err(e)) => return fail(e),
        }
    }
    if diffs[0] < 0.01 {
        return fail(format!("滤镜+特效没在画面上看出变化（1 秒处跟原样差 {:.3}）", diffs[0]));
    }
    match verify::check_black(&f) {
        Ok(_) => Status::Pass(format!("叠化转场 + 光斑特效轨 + 「奶油肌」滤镜导出 {m}；跟原样的差：1 秒 {:.2}、3 秒（转场处）{:.2}、5 秒 {:.2}；无黑帧", diffs[0], diffs[1], diffs[2])),
        Err(e) => fail(e),
    }
}


fn mosaic_at(base: &Path, f: &Path, t: f64, inside: Option<(usize, usize, usize, usize)>) -> Result<Option<usize>, String> {
    let (ch, total) = changed_at(base, f, t, (MW, MH, MCELL))?;
    if ch.len() < 2 || ch.len() > total / 3 {
        return Ok(None);
    }
    let lowered = ch.iter().filter(|c| c.4 > 0.85 && c.4 > c.3 + 0.2).count();
    if lowered * 2 < ch.len() {
        return Ok(None);
    }
    if let Some((x0, y0, x1, y1)) = inside {
        let ins = ch.iter().filter(|c| c.0 + 1 >= x0 && c.0 <= x1 + 1 && c.1 + 1 >= y0 && c.1 <= y1 + 1).count();
        if ins * 10 < ch.len() * 8 {
            return Ok(None);
        }
    }
    Ok(Some(ch.len()))
}

fn s4_face(ctx: &mut Ctx) -> Status {
    let base = match baseline(ctx) {
        Ok(b) => b,
        Err(s) => return s,
    };
    let body = "const id=await H.mk(6);const r=await H.run(id,'yunxin.pic-mask',{kind:'faces'});await H.exp(id,OUT);return r;";
    let r = match run(ctx, "face.mp4", body, 400) {
        Ok(v) => v,
        Err(Status::Fail(e)) if e.contains("人脸检测模型") || e.contains("语音识别程序包") => return crate::no_model(format!("模型没装（YuNet 或 ONNX Runtime 找不到）：{e}")),
        Err(s) => return s,
    };
    if r["data"]["ok"] != true || r["data"]["checked"] != true {
        return fail(format!("打码的漏脸报告不对：{}", r["lines"]));
    }
    let f = out_path(ctx, "face.mp4");
    if let Err(e) = verify::check_media(&f, 6.0, (1080, 1920), true) {
        return fail(e);
    }
    let mut hits = Vec::new();
    for t in [1.0, 2.0, 3.0, 4.0, 5.0] {
        match mosaic_at(&base, &f, t, None) {
            Ok(Some(n)) => hits.push(format!("{t}s:{n}格")),
            Ok(None) => {}
            Err(e) => return fail(e),
        }
    }
    if hits.len() < 3 {
        return fail(format!("导出的画面里没看到脸上的马赛克（5 个时刻里只有 {} 个看得到：{hits:?}）", hits.len()));
    }
    Status::Pass(format!("挡人脸：漏脸报告 ok（逐帧复查过，{}）；成片 5 个时刻里 {} 个看到局部马赛克（{}）", r["lines"][0].as_str().unwrap_or(""), hits.len(), hits.join("、")))
}

fn look_size((w, h): (u32, u32), count: usize) -> (u32, u32) {
    let long = match count { 0 => 320.0, 1 => 800.0, _ => 480.0 };
    let scaled = |n| (f64::from(n) * long / f64::from(w.max(h)) / 2.0).round() as u32 * 2;
    if count == 0 { (scaled(w) * 4, scaled(h) * 3) } else { (scaled(w), scaled(h)) }
}

fn look_tiles(gray: &[u8], (cols, rows): (usize, usize)) -> Result<(), String> {
    let width = cols * 32;
    if gray.len() != width * rows * 32 {
        return Err("看图像素不完整".into());
    }
    for i in 0..cols * rows {
        let start = (i / cols * width + i % cols) * 32;
        let lit = (0..32).flat_map(|r| &gray[start + r * width..start + r * width + 32]).filter(|&&v| v > 20).count();
        if lit < 11 {
            return Err(format!("第 {} 格黑屏", i + 1));
        }
    }
    Ok(())
}

fn face_look(ctx: &mut Ctx, id: &str, canvas: (u32, u32), times: &[f64], name: &str) -> Result<String, String> {
    use base64::Engine as _;
    let mut args = json!({"project": id});
    if !times.is_empty() {
        args["times"] = json!(times);
    }
    let o = call(ctx, "jianji_look", args, 180)?;
    let count = times.len().max(1);
    if o.is_error || o.images != count || o.png.len() != count {
        return Err(format!("jianji_look isError={}，图片 {} 张，其中 PNG {} 张，应为 {count} 张", o.is_error, o.images, o.png.len()));
    }
    let (w, h) = look_size(canvas, times.len());
    let tiles = if times.is_empty() { (4, 3) } else { (1, 1) };
    for (i, png) in o.png.iter().enumerate() {
        let file = out_path(ctx, &format!("face-{name}-{}.png", i + 1));
        let bytes = base64::engine::general_purpose::STANDARD.decode(png).map_err(|_| "PNG 编码不合法")?;
        std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
        let info = verify::probe(&file)?;
        let stream = &info["streams"][0];
        if stream["codec_name"] != "png" || stream["width"] != w || stream["height"] != h {
            return Err(format!("第 {} 张应为 {w}×{h} PNG，实际 {}×{} {}", i + 1, stream["width"], stream["height"], stream["codec_name"]));
        }
        let gray = verify::gray(&file, 0.0, 32 * tiles.0, 32 * tiles.1)?;
        look_tiles(&gray, tiles).map_err(|e| format!("第 {} 张{e}", i + 1))?;
    }
    Ok(format!("{count} 张 {w}×{h}"))
}

fn face_export(ctx: &mut Ctx, id: &str, ex: &verify::Expect, fps: yunxin_core::Fps) -> Result<String, String> {
    let name = "face-full.mp4";
    let body = format!("await H.exp({},OUT,600);return 1;", json!(id));
    run(ctx, name, &body, 630).map_err(|e| format!("{e:?}"))?;
    let file = out_path(ctx, name);
    let summary = verify::check_basic(&file, ex)?;
    let tools = yunxin_media::Tools::locate(None).map_err(|e| e.to_string())?;
    let decoded = std::process::Command::new(tools.ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-count_frames", "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(&file).output().map_err(|e| e.to_string())?;
    if !decoded.status.success() || !decoded.stderr.is_empty() {
        return Err("全片解码计帧失败".into());
    }
    let frames = String::from_utf8_lossy(&decoded.stdout).trim().parse::<u64>().map_err(|_| "读不到成片帧数")?;
    let expected = (ex.duration * fps.as_f64()).round().max(1.0) as u64;
    if frames != expected {
        return Err(format!("成片 {frames} 帧，应为 {expected} 帧"));
    }
    let black = verify::check_black(&file)?;
    Ok(format!("{summary}，{frames} 帧，{black}"))
}

fn s4_face_full(ctx: &mut Ctx) -> Status {
    let body = "const id=await H.mk();const r=await H.run(id,'yunxin.pic-mask',{kind:'faces'});\
        if(r.data?.ok!==true||r.data.checked!==true||r.data.masked!==1)throw new Error('全片没有成功打码并逐帧复查');\
        const p=await H.proj(id),mask=H.main(p).clips[0].face_mask;\
        if(!mask?.faces||!mask.ok||!mask.frames.some(f=>f.length))throw new Error('草稿没有保存自动人脸打码');\
        return [id,H.total(p),p.stage];";
    let draft = match run(ctx, "face-full.mp4", body, 900) {
        Ok(v) => v,
        Err(Status::Fail(e)) if e.contains("人脸检测模型") || e.contains("语音识别程序包") => return crate::no_model(e),
        Err(s) => return s,
    };
    let (id, us, stage) = match serde_json::from_value::<(String, i64, yunxin_core::Stage)>(draft) {
        Ok(d) => d, Err(e) => return fail(format!("全片草稿信息不完整：{e}")),
    };
    let duration = yunxin_core::to_secs(us);
    let size = (stage.width, stage.height);
    let source = match verify::probe(&ctx.sample) {
        Ok(info) => verify::num(&info["format"]["duration"]),
        Err(e) => return fail(e),
    };
    if us <= 0 || !source.is_some_and(|s| (s - duration).abs() < 0.05) || size.0 == 0 || size.1 == 0 || stage.fps.num == 0 || stage.fps.den == 0 {
        return fail(format!("全片草稿与素材不符：草稿 {duration}s，素材 {source:?}s，画布 {size:?}，帧率 {:?}", stage.fps));
    }
    let times = if duration > 41.21 { [0.03, 12.0, 35.0, 41.21] } else { [0.001, 0.29, 0.85, 0.998].map(|t| t * duration) };
    let mut details = Vec::new();
    let mut failed = false;
    for (kind, points) in [("single", &times[1..2]), ("multi", &times[..]), ("grid", &[][..])] {
        match face_look(ctx, &id, size, points, kind) {
            Ok(msg) => details.push(format!("{kind} {points:?} {msg}")),
            Err(e) => { failed = true; details.push(format!("{kind} {points:?} 失败：{e}")); }
        }
    }
    let ex = verify::Expect { duration, size, cues: vec![] };
    match face_export(ctx, &id, &ex, stage.fps) {
        Ok(msg) => details.push(msg),
        Err(e) => { failed = true; details.push(format!("全片导出失败：{e}")); }
    }
    if failed { fail(details.join("；")) } else { Status::Pass(details.join("；")) }
}

#[test]
fn full_face_look_sizes_and_black_tiles() {
    assert_eq!(look_size((1080, 1920), 1), (450, 800));
    assert_eq!(look_size((1080, 1920), 4), (270, 480));
    assert_eq!(look_size((1080, 1920), 0), (720, 960));
    assert_eq!(look_size((1920, 1080), 0), (1280, 540));
    assert!(look_tiles(&[0; 1024], (1, 1)).is_err());
    let mut gray = vec![140; 128 * 96];
    assert!(look_tiles(&gray, (4, 3)).is_ok());
    assert!(look_tiles(&gray[1..], (4, 3)).is_err());
    for row in gray.chunks_exact_mut(128).skip(64) {
        row[96..].fill(0);
    }
    assert_eq!(look_tiles(&gray, (4, 3)), Err("第 12 格黑屏".into()));
}

fn s5_box(ctx: &mut Ctx) -> Status {
    let base = match baseline(ctx) {
        Ok(b) => b,
        Err(s) => return s,
    };
    let body = "const id=await H.mk(6);const r=await H.run(id,'yunxin.pic-mask',{kind:'box',clips:['c1'],box:{x:0.3,y:0.3,w:0.3,h:0.2},at:1});await H.exp(id,OUT);return r;";
    let r = match run(ctx, "box.mp4", body, 400) {
        Ok(v) => v,
        Err(s) => return s,
    };
    if r["data"]["ok"] != true || r["data"]["picks"].as_array().is_none_or(|p| p.is_empty()) {
        return fail(format!("框打码报告不对：{}", r["lines"]));
    }
    let f = out_path(ctx, "box.mp4");
    if let Err(e) = verify::check_media(&f, 6.0, (1080, 1920), true) {
        return fail(e);
    }
    let (cx0, cy0, cx1, cy1) = (MW * 3 / 10 / MCELL, MH * 3 / 10 / MCELL, (MW * 6 / 10).div_ceil(MCELL), (MH * 5 / 10).div_ceil(MCELL));
    let mut hits = Vec::new();
    for t in [2.0, 3.0, 4.0] {
        match mosaic_at(&base, &f, t, Some((cx0, cy0, cx1, cy1))) {
            Ok(Some(n)) => hits.push(format!("{t}s:{n}格")),
            Ok(None) => {}
            Err(e) => return fail(e),
        }
    }
    if hits.len() < 2 {
        return fail(format!("导出的画面里框的位置没看到马赛克（3 个时刻只有 {} 个：{hits:?}）", hits.len()));
    }
    Status::Pass(format!("框打码：{}；成片里变化的格子都落在框内并且被马赛克化（{}）", r["lines"][0].as_str().unwrap_or(""), hits.join("、")))
}


fn black_border(g: &[u8]) -> f64 {
    let (mut n, mut b) = (0usize, 0usize);
    for y in 0..H {
        for x in 0..W {
            if x < 3 || y < 3 || x >= W - 3 || y >= H - 3 {
                n += 1;
                if g[y * W + x] < 10 {
                    b += 1;
                }
            }
        }
    }
    b as f64 / n as f64
}

fn s6_steady(ctx: &mut Ctx) -> Status {
    let base = match baseline(ctx) {
        Ok(b) => b,
        Err(s) => return s,
    };
    let body = "const id=await H.mk(6);const r=await H.run(id,'yunxin.motion-edit',{clip:'c1',steady:'most'});await H.exp(id,OUT);return r;";
    let r = match run(ctx, "steady.mp4", body, 400) {
        Ok(v) => v,
        Err(s) => return s,
    };
    let f = out_path(ctx, "steady.mp4");
    let m = match verify::check_media(&f, 6.0, (1080, 1920), true) {
        Ok(m) => m,
        Err(e) => return fail(e),
    };
    let mut worst: f64 = 0.0;
    let mut moved: f64 = 0.0;
    for t in [0.5, 1.5, 2.5, 3.5, 4.5, 5.5] {
        let (a, b) = match (verify::gray(&base, t, W, H), verify::gray(&f, t, W, H)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => return fail(e),
        };
        worst = worst.max(black_border(&b) - black_border(&a));
        moved = moved.max(verify::mean_diff(&a, &b));
    }
    if worst > 0.02 {
        return fail(format!("防抖后四周多出黑边：黑边占比比原样高 {:.1}%", worst * 100.0));
    }
    if moved > 0.2 {
        return fail(format!("防抖后画面跟原样差太多（最大差 {moved:.2}），可能整体错位"));
    }
    match verify::check_black(&f) {
        Ok(_) => Status::Pass(format!("防抖「最稳」：{}；导出 {m}，6 个时刻四周没多出黑边（最大多 {:.2}%），画面没错位（最大差 {moved:.3}），无黑帧", r["lines"][0].as_str().unwrap_or(""), worst * 100.0)),
        Err(e) => fail(e),
    }
}


fn s7_vocals(ctx: &mut Ctx) -> Status {
    let body = "const out={};for(const mode of ['vocals','accompaniment']){const id=await H.mk(8);let r;try{r=await H.run(id,'yunxin.voice',{clips:['c1'],mode});}catch(e){return {err:e};}\
        if(mode==='vocals')await H.exp(id,OUT);const p=await H.proj(id);out[mode]={id,lines:r.lines,files:p.tracks.flatMap(t=>t.clips.map(c=>c.source.path)).filter(x=>x&&!x.startsWith('/'))};}return out;";
    let v = match run(ctx, "vocals.mp4", body, 240) {
        Ok(v) => v,
        Err(Status::Fail(e)) if e.contains("没回结果") => return hang_evidence(ctx, &e),
        Err(s) => return s,
    };
    if let Some(e) = v.get("err") {
        let msg = e["message"].as_str().unwrap_or("");
        return if msg.contains("模型") { crate::no_model(format!("人声分离模型没装：{msg}")) } else { fail(msg.to_string()) };
    }
    let dir = |m: &str| ctx.live.app.as_ref().map(|a| a.projects_dir().join(v[m]["id"].as_str().unwrap_or("")));
    let find = |m: &str, name: &str| -> Option<PathBuf> {
        let d = dir(m)?;
        v[m]["files"].as_array()?.iter().filter_map(|f| f.as_str()).map(|f| d.join(f)).find(|p| p.file_name().is_some_and(|n| n == name))
    };
    let (Some(vocals), Some(acc)) = (find("vocals", "vocals.wav"), find("accompaniment", "accompaniment.wav")) else {
        return fail(format!("两个声部文件没都找到：{}", v));
    };
    if !vocals.is_file() || !acc.is_file() {
        return fail(format!("声部文件不在：{} / {}", vocals.display(), acc.display()));
    }
    let (bv, ba) = (verify::band_volume(&vocals, 0.0, 8.0), verify::band_volume(&acc, 0.0, 8.0));
    let (Some(bv), Some(ba)) = (bv, ba) else { return fail("读不出声部音量".to_string()) };
    if bv < -50.0 {
        return fail(format!("人声那份在说话频段几乎没声音（{bv:.0} dB）"));
    }
    if ba > bv - 6.0 {
        return fail(format!("伴奏那份在说话频段不够安静：人声 {bv:.0} dB，伴奏 {ba:.0} dB（要低 6 dB 以上）"));
    }
    match verify::check_media(&out_path(ctx, "vocals.mp4"), 8.0, (1080, 1920), true) {
        Ok(m) => Status::Pass(format!("人声分离：两个声部文件都在；说话频段（300–3400Hz）人声 {bv:.0} dB、伴奏 {ba:.0} dB（低 {:.0} dB）；只留人声的片子导出 {m}", bv - ba)),
        Err(e) => fail(e),
    }
}

fn hang_evidence(ctx: &mut Ctx, e: &str) -> Status {
    let log = ctx.live.app.as_ref().map(|a| a.data_dir().join("logs/app.log")).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let tail: Vec<&str> = log.lines().rev().take(25).collect();
    let _ = std::fs::write(ctx.work.join("s4/vocals-hang-log.txt"), tail.iter().rev().cloned().collect::<Vec<_>>().join("\n"));
    fail(format!("人声分离卡住：{e}。软件日志尾巴已存 s4/vocals-hang-log.txt，最后几行：{}", tail.iter().rev().take(6).cloned().collect::<Vec<_>>().join(" | ")))
}


fn s8_beats(ctx: &mut Ctx) -> Status {
    let Some(music) = std::env::var_os("YX_E2E_MUSIC").and_then(|p| std::fs::canonicalize(p).ok()).filter(|p| p.is_file()) else {
        return fail("请用 YX_E2E_MUSIC 指定至少 20 秒、节拍清晰的本地音频");
    };
    let body = "const id=await H.mk(6);const [it]=await inv('media_import',{id,paths:[__MUSIC__]});\
        if(it?.kind!=='audio'||!(it.duration>=20e6))throw new Error('YX_E2E_MUSIC 需为至少 20 秒的音频');\
        await inv('edit_apply',{id,ops:[{op:'set',clip:'c1',path:'/audio/muted',value:true},{op:'add_track',kind:'audio',name:'音乐',id:'t_m'},\
        {op:'add_clip',track:'t_m',clip:{id:'m1',name:'节拍测试',source:{type:'audio',path:it.path,duration:it.duration},start:0,src_in:0,src_out:6e6}}]});\
        const r=await H.run(id,'yunxin.beats',{clip:'m1'});await H.exp(id,OUT);const p=await H.proj(id);return {lines:r.lines,marks:(p.markers||[]).map(m=>m.at)};".replace("__MUSIC__", &json!(music).to_string());
    let v = match run(ctx, "beats.mp4", &body, 400) {
        Ok(v) => v,
        Err(s) => return s,
    };
    let marks = v["marks"].as_array().cloned().unwrap_or_default();
    if marks.len() < 2 {
        return fail(format!("草稿里没有踩点标记（{} 个）。软件回话：{}", marks.len(), v["lines"]));
    }
    let f = out_path(ctx, "beats.mp4");
    let m = match verify::check_media(&f, 6.0, (1080, 1920), true) {
        Ok(m) => m,
        Err(e) => return fail(e),
    };
    match verify::mean_volume(&f, 0.0, 6.0) {
        Some(db) if db > -55.0 => Status::Pass(format!("{}；{} 个标记（{:.2}s 起）；导出 {m}，成片音量 {db:.0} dB", v["lines"][0].as_str().unwrap_or(""), marks.len(), marks[0].as_f64().unwrap_or(0.0) / 1e6)),
        other => fail(format!("成片几乎没有声音：{other:?}")),
    }
}


fn s9_voice(ctx: &mut Ctx) -> Status {
    let body = "const id=await H.mk(6);const r=await H.run(id,'yunxin.make-voice',{text:'欢迎来到工作室，今天来学习怎样剪辑视频',captions:false});await H.exp(id,OUT);const p=await H.proj(id);return {r,total:H.total(p),id};";
    let v = match run(ctx, "voice.mp4", body, 400) {
        Ok(v) => v,
        Err(s) => return s,
    };
    let d = &v["r"]["data"];
    let (engine, secs, start) = (d["engine"].as_str().unwrap_or(""), d["seconds"].as_f64().unwrap_or(0.0), d["start"].as_f64().unwrap_or(0.0));
    let Some(rel) = d["file"].as_str() else { return fail(format!("没回配音文件：{}", v["r"])) };
    let file = ctx.live.app.as_ref().map(|a| a.projects_dir().join(v["id"].as_str().unwrap_or("")).join(rel));
    let Some(file) = file.filter(|f| f.is_file()) else { return fail(format!("配音文件不在：{rel}")) };
    let len = match verify::probe(&file) {
        Ok(j) => verify::num(&j["format"]["duration"]).unwrap_or(0.0),
        Err(e) => return fail(e),
    };
    if len < 1.0 {
        return fail(format!("配音文件只有 {len:.2} 秒"));
    }
    let total = v["total"].as_f64().unwrap_or(0.0) / 1e6;
    let f = out_path(ctx, "voice.mp4");
    let m = match verify::check_media(&f, total, (1080, 1920), true) {
        Ok(m) => m,
        Err(e) => return fail(e),
    };
    let db = verify::mean_volume(&f, start + 0.2, (secs - 0.4).max(0.5));
    match db {
        Some(db) if db > -50.0 => Status::Pass(format!("{engine} 配音 {len:.1}s 写进文件 {rel}（只写文件，没放出声）；导出 {m}，配音那段音量 {db:.0} dB")),
        other => fail(format!("成片里配音那段没有声音：{other:?}")),
    }
}


fn s10_migrate(ctx: &mut Ctx) -> Status {
    let src = crate::stages::old_projects(ctx).join("make/talk");
    let Ok(html) = std::fs::read_to_string(src.join("film.html")) else {
        return fail("缺项目里的口播包装验收样例");
    };
    let (imp, out) = match crate::stages::import_copy(ctx, "验收口播-阶段四", &src) {
        Ok(x) => x,
        Err(e) => return fail(e),
    };
    let p = &imp.project;
    let clips: Vec<&yunxin_core::Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
    let lost = imp.report.count(yunxin_migrate::report::Level::丢失);
    if lost > 0 {
        return fail(format!("没带过来 {lost} 项：{}", imp.report.to_text("验收口播").lines().take(6).collect::<Vec<_>>().join(" / ")));
    }
    if clips.len() != imp.report.clips {
        return fail(format!("草稿里 {} 个片段，报告说 {} 个", clips.len(), imp.report.clips));
    }
    let tpl = |pre: &str| clips.iter().filter(|c| matches!(&c.source, yunxin_core::Source::Template { template, .. } if template.starts_with(pre))).count();
    let pages = html.matches("data-yx-make=").count();
    let (made, page) = (tpl("make:"), tpl("page:"));
    if pages == 0 {
        return fail("口播包装验收样例没找到 data-yx-make 页面");
    }
    if made == 0 {
        return fail(format!("现版有 {pages} 页一键包装（data-yx-make），导进来一个 make:* 模板片段都没有"));
    }
    if page > 0 {
        return fail(format!("还有 {page} 个 page: 整页搬的片段，一键包装页该变成 make:* 模板片段"));
    }
    let missing: Vec<&str> = clips.iter().filter_map(|c| c.source.path()).filter(|f| !(out.join(f).exists() || Path::new(f).is_absolute() && Path::new(f).exists())).collect();
    if !missing.is_empty() {
        return fail(format!("{} 个素材找不到：{}", missing.len(), missing.iter().take(3).cloned().collect::<Vec<_>>().join("、")));
    }
    Status::Pass(format!("验收口播真导了一遍：{} 条轨、{} 个片段（跟报告一样），没带过来 0 项；{pages} 页一键包装 → {made} 个 make:* 模板片段，素材全找得到，存成 .yxproj 读得回", p.tracks.len(), clips.len()))
}

fn s11_size(ctx: &mut Ctx) -> Status {
    let app = std::env::var_os("YX_E2E_BUNDLE").map(PathBuf::from).unwrap_or_else(|| ctx.root.join("target/UI/release/bundle/macos/帧穗 SpicaCut.app"));
    if !app.starts_with(ctx.root.join("target")) {
        return fail("只能检查项目 target 下的安装包");
    }
    match app.try_exists() {
        Ok(false) => return Status::Pending(format!("没有安装包 {}（或用 YX_E2E_BUNDLE 指定）", app.display())),
        Err(e) => return fail(format!("无法检查安装包路径：{e}")),
        Ok(true) => {}
    }
    let Ok(app) = app.canonicalize() else { return fail("安装包路径找不到") };
    let Ok(target) = ctx.root.join("target").canonicalize() else { return fail("项目 target 路径找不到") };
    if !app.starts_with(target) {
        return fail("安装包的实际路径出了项目 target");
    }
    let plist = app.join("Contents/Info.plist");
    if !plist.is_file() {
        return fail("安装包缺少 Info.plist");
    }
    let Ok(modified) = std::fs::metadata(&plist).and_then(|m| m.modified()) else { return fail("读不到安装包时间") };
    if modified > std::time::SystemTime::now() {
        return Status::Pending("安装包是旧包（时间戳晚于当前时间，无法确认构建批次），不量".into());
    }
    if let Some(since) = std::env::var_os("YX_E2E_BUNDLE_SINCE") {
        let Some(since) = since.to_str().and_then(|s| s.parse::<u64>().ok()) else { return fail("验收开始时间无效") };
        let Ok(built) = modified.duration_since(std::time::UNIX_EPOCH) else { return fail("安装包时间无效") };
        if built.as_secs() <= since {
            return Status::Pending("安装包是旧包（无法确认在本次验收开始之后生成），不量".into());
        }
    }
    let config: Value = serde_json::from_str(include_str!("../../app/src-tauri/tauri.conf.json")).expect("桌面版配置格式错误");
    let Some(expected) = config["version"].as_str().filter(|v| !v.is_empty()) else { return fail("缺少桌面版版本号") };
    let version = std::process::Command::new("plutil").args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"]).arg(&plist).output();
    let Some(version) = version.ok().filter(|v| v.status.success()).and_then(|v| String::from_utf8(v.stdout).ok()).filter(|v| !v.trim().is_empty()) else { return fail("读不到安装包版本") };
    if version.trim() != expected {
        return Status::Pending(format!("安装包是旧包（版本 {} 与当前 {expected} 不一致），不量", version.trim()));
    }
    let out = std::process::Command::new("du").args(["-sk"]).arg(&app).output();
    let Some(kb) = out.ok().filter(|o| o.status.success()).and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().and_then(|s| s.parse::<f64>().ok())) else { return fail("读不到安装包大小") };
    let mb = kb / 1024.0;
    if mb <= 250.0 {
        Status::Pass(format!("{} 版本 {expected}，共 {mb:.0} MB（≤250）", app.display()))
    } else {
        fail(format!("{} 共 {mb:.0} MB，超过 250 MB", app.display()))
    }
}


fn call(ctx: &mut Ctx, name: &str, args: Value, secs: u64) -> Result<crate::mcpc::ToolOut, String> {
    let m = app_stages::mcp(ctx).map_err(|s| format!("{s:?}"))?;
    m.tool(name, args, secs)
}

fn oneclick(ctx: &mut Ctx, kind: &str, fields: Value, name: &str, answer: Option<Value>) -> Status {
    let sample = ctx.sample.display().to_string();
    match call(ctx, "jianji_open", json!({"new_name": name}), 60) {
        Ok(o) if !o.is_error => {}
        Ok(o) => return fail(o.text),
        Err(e) => return fail(e),
    }
    let listed = call(ctx, "jianji_projects", json!({}), 30).map(|o| o.text).unwrap_or_default();
    let Some(id) = listed.lines().find(|l| l.contains(name)).and_then(|l| l.split("id ").nth(1)).map(|r| r.split_whitespace().next().unwrap_or("").to_string()) else { return fail(format!("找不到新工程：{listed}")) };
    let got = match call(ctx, "jianji_one_click", json!({"project": id, "kind": kind, "files": [sample], "fields": fields.clone()}), 280) {
        Ok(o) => o,
        Err(e) => return fail(e),
    };
    let got = match (got.text.contains("要你来想"), answer) {
        (true, Some(a)) => match call(ctx, "jianji_one_click", json!({"project": id, "kind": kind, "fields": fields, "answer": a.to_string()}), 280) {
            Ok(o) => o,
            Err(e) => return fail(e),
        },
        _ => got,
    };
    if got.text.contains("要你来想") {
        let _ = std::fs::create_dir_all(ctx.work.join("s4"));
        let _ = std::fs::write(ctx.work.join(format!("s4/ask-{kind}.txt")), &got.text);
        return Status::Pending(format!("一键成片停在“要 AI 动脑”那一步（外部 AI 要回答后接着做；全文在 s4/ask-{kind}.txt）：{}", got.text.chars().take(120).collect::<String>().replace('\n', " ")));
    }
    if got.is_error {
        return fail(format!("一键成片出错：{}", got.text.chars().take(300).collect::<String>()));
    }
    let exp = match call(ctx, "jianji_export", json!({"project": id}), 300) {
        Ok(o) => o,
        Err(e) => return fail(e),
    };
    let Some(file) = exp.text.split("导出好了：").nth(1).map(|r| PathBuf::from(r.split(['（', '\n']).next().unwrap_or("").trim())) else { return fail(format!("没看到导出路径：{}", exp.text.chars().take(300).collect::<String>())) };
    if !file.is_file() {
        return fail(format!("成片不在：{}", file.display()));
    }
    let j = match verify::probe(&file) {
        Ok(j) => j,
        Err(e) => return fail(e),
    };
    let dur = verify::num(&j["format"]["duration"]).unwrap_or(0.0);
    if dur < 3.0 {
        return fail(format!("成片只有 {dur:.1} 秒"));
    }
    match verify::check_black(&file) {
        Ok(b) => {
            let _ = std::fs::create_dir_all(ctx.work.join("s4"));
            let _ = verify::grab_png(&file, dur / 2.0, &ctx.work.join(format!("s4/{name}.png")));
            Status::Pass(format!("{kind} 一键成片：{}；导出 {dur:.1}s；{b}", got.text.lines().next().unwrap_or("")))
        }
        Err(e) => fail(e),
    }
}

fn s12_product(ctx: &mut Ctx) -> Status {
    oneclick(
        ctx,
        "product",
        json!({"name":"手工桂花糕","voice":false,"music":false}),
        "e2e一键产品",
        Some(json!({"tagline":"手工现做，软糯香甜","points":[],"voice":["你知道吗，桂花糕也可以手工现做。","一口软糯，满嘴桂花香。","想尝尝就到店里来，现做现卖。","今天就来试试手工桂花糕吧。"]})),
    )
}

fn s13_promo(ctx: &mut Ctx) -> Status {
    oneclick(ctx, "promo", json!({"title":"周末特惠","voice":false,"music":false}), "e2e一键促销", None)
}

pub const STAGE4: [crate::Step; 15] = [
    ("0 对照：样例前 6 秒原样导出", s0_baseline),
    ("1 自带模板「燃起来」实例导出", s1_template),
    ("2 贴纸一笔画出", s2_sticker),
    ("3 转场 + 特效轨 + 滤镜", s3_fx),
    ("4 人脸打码（漏脸报告 + 成片逐帧看马赛克）", s4_face),
    ("4B 全片人脸打码、MCP 单图多图和整片宫格、完整导出", s4_face_full),
    ("5 框选打码", s5_box),
    ("6 防抖（四周不出黑边）", s6_steady),
    ("7 人声分离", s7_vocals),
    ("8 踩点标记", s8_beats),
    ("9 AI 配音（电脑 say，只写文件）", s9_voice),
    ("10 老草稿导入", s10_migrate),
    ("11 安装包 ≤ 250 MB", s11_size),
    ("12 一键成片：产品介绍（可能还会失败）", s12_product),
    ("13 一键成片：活动促销（可能还会失败）", s13_promo),
];
