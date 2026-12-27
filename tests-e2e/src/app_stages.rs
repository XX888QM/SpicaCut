
use crate::app::App;
use crate::hook::{calls, say, Mock};
use crate::mcpc::Mcp;
use crate::verify::{self, CueTime, Expect};
use crate::{Ctx, Status};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
pub struct Live {
    pub app: Option<App>,
    pub launch_failed: bool,
    pub id: String,
    pub expect: Option<Expect>,
    pub mcp_id: String,
    pub mcp_dir: PathBuf,
    pub mcp: Option<Mcp>,
}

const H: &str = "const H={main:p=>p.tracks.find(t=>t.main),total:p=>Math.max(0,...p.tracks.filter(t=>t.kind!=='caption').flatMap(t=>t.clips.map(c=>c.start+c.len))),at:(p,t)=>H.main(p).clips.find(c=>c.start<=t&&t<c.start+c.len),sleep:ms=>new Promise(r=>setTimeout(r,ms)),until:async(f,ms)=>{const e=Date.now()+ms;for(;;){const v=f();if(v)return v;if(Date.now()>e)return null;await H.sleep(150);}}};";

fn app(ctx: &mut Ctx) -> Result<&App, Status> {
    if ctx.live.app.is_none() {
        if ctx.live.launch_failed {
            return Err(Status::Fail("软件前面已经起不来了（见第 1 步），后面不再重试".into()));
        }
        ctx.live.launch_failed = true;
        let home = ctx.work.join("home");
        match App::launch(&home, &ctx.root.join("app/ui/dist")) {
            Ok(a) => {
                let (mypid, ddir) = (a.pid(), a.data_dir());
                let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
                let pid = loop {
                    let bridge = std::fs::read_to_string(ddir.join("mcp-bridge.json")).unwrap_or_default();
                    let pid = serde_json::from_str::<Value>(&bridge).ok().and_then(|v| v["pid"].as_u64()).unwrap_or(0);
                    if pid != 0 || std::time::Instant::now() > end {
                        break pid;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                };
                if pid != u64::from(mypid) {
                    return Err(Status::Fail(format!("隔离检查没过：MCP 桥进程号 {pid}，本次启动的是 {mypid}")));
                }
                ctx.live.app = Some(a);
                ctx.live.launch_failed = false;
            }
            Err(e) => return Err(Status::Fail(e)),
        }
    }
    ctx.live.app.as_ref().ok_or_else(|| Status::Fail("软件没起来".into()))
}

pub fn js_with(ctx: &mut Ctx, code: &str, secs: u64) -> Result<Value, Status> {
    js(ctx, code, secs)
}

fn js(ctx: &mut Ctx, code: &str, secs: u64) -> Result<Value, Status> {
    let a = app(ctx)?;
    a.js(&format!("{H}{code}"), secs).map_err(Status::Fail)
}

pub fn explore(ctx: &mut Ctx, code: &str) -> Result<Value, String> {
    match js(ctx, code, 300) {
        Ok(v) => Ok(v),
        Err(Status::Fail(e)) | Err(Status::Pending(e)) | Err(Status::Pass(e)) => Err(e),
    }
}

fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}


fn s2_launch(ctx: &mut Ctx) -> Status {
    if !App::binary().is_file() {
        if ctx.build {
            let st = Command::new("cargo").args(["build", "--features", "shots", "--manifest-path"]).arg(ctx.root.join("app/src-tauri/Cargo.toml")).status();
            if !st.is_ok_and(|s| s.success()) {
                return Status::Fail("桌面程序编译不过（cargo build --features shots）".into());
            }
        } else {
            return Status::Pending(format!("还没编译：{}（加 --build，或手动 cd app/src-tauri && cargo build --features shots）", App::binary().display()));
        }
    }
    let info = match js(ctx, "await inv('preview_scrub_audio',{on:false});return await inv('app_info');", 60) {
        Ok(i) => i,
        Err(s) => return s,
    };
    let home = ctx.work.join("home").display().to_string();
    let data = info["dataDir"].as_str().unwrap_or("");
    if !data.starts_with(&home) {
        ctx.live.app = None;
        return Status::Fail(format!("软件的数据目录 {data} 不在隔离目录 {home} 里，已关掉"));
    }
    let version = info["version"].as_str().unwrap_or("");
    if let Ok(expected) = std::env::var("YX_ACCEPT_VERSION") {
        if version != expected {
            return Status::Fail(format!("实际程序版本 {version}，应为 {expected}"));
        }
    }
    let bad: Vec<String> = ["core", "media", "export", "preview", "ai"].iter().filter(|m| info["modules"][**m] != "ready").map(|m| format!("{m}={}", info["modules"][*m])).collect();
    if !bad.is_empty() {
        return Status::Fail(format!("有模块没就绪：{}", bad.join("、")));
    }
    Status::Pass(format!("软件起来了，版本 {version}，数据目录在隔离处，core/media/export/preview/ai 都就绪（mcp={}）", info["modules"]["mcp"]))
}

fn s2_create(ctx: &mut Ctx) -> Status {
    let r = js(ctx, "const i=await inv('project_create',{name:'e2e验收'});const c=await inv('project_open',{id:i.id});return {id:i.id,dir:i.dir,w:c.project.stage.width,h:c.project.stage.height,tracks:c.project.tracks.length,rev:c.revision};", 30);
    match r {
        Ok(v) => {
            ctx.live.id = v["id"].as_str().unwrap_or("").to_string();
            Status::Pass(format!("新建草稿 {}，{}x{}，{} 条轨道", v["id"], v["w"], v["h"], v["tracks"]))
        }
        Err(s) => s,
    }
}

fn s2_import(ctx: &mut Ctx) -> Status {
    let code = format!("const items=await inv('media_import',{{id:{id},paths:[{p}]}});return items;", id = json!(ctx.live.id), p = json!(ctx.sample));
    match js(ctx, &code, 120) {
        Ok(v) => match v.as_array().and_then(|a| a.first()) {
            Some(m) if m["kind"] == "video" && m["hasAudio"] == true => Status::Pass(format!("素材 {:.2}s，{}x{}，有声音", f(m, "duration") / 1e6, m["width"], m["height"])),
            Some(m) => Status::Fail(format!("导入的东西不对：{m}")),
            None => Status::Fail("导入后素材栏是空的".into()),
        },
        Err(s) => s,
    }
}

const WAIT_EDITOR: &str = r#"
    const route='#/edit/'+id, preview='.ed-player[data-native] #yx-preview', tc='[data-testid=tc-now]';
    const visible=sel=>{
        const node=document.querySelector(sel);
        if(!node||getComputedStyle(node).visibility!=='visible')return null;
        const r=node.getBoundingClientRect();
        return r.width>0&&r.height>0?node:null;
    };
    const missing=()=>[preview,'.ed-stage-wrap','.ed-player-bar','.ed-tl-heads',tc].filter(sel=>!visible(sel));
    if(!await H.until(()=>location.hash===route&&!missing().length,10000))
        throw new Error('未进入目标编辑页 '+route+'，当前 '+location.hash+'，缺失或不可见：'+missing().join('、'));
"#;

fn s2_place(ctx: &mut Ctx) -> Status {
    let expected = match verify::probe(&ctx.sample).and_then(|v| verify::num(&v["format"]["duration"]).ok_or_else(|| "读不到口播样片时长".to_string())) {
        Ok(seconds) if seconds >= 41.0 => seconds * 1e6,
        Ok(_) => return Status::Fail("YX_E2E_SAMPLE 需指定至少 41 秒的口播视频".into()),
        Err(e) => return Status::Fail(e),
    };
    let code = format!(
        "const id={id};const it=(await inv('media_list',{{id}}))[0];const p=(await inv('project_open',{{id}})).project;const main=H.main(p);\
         const ch=await inv('edit_apply',{{id,ops:[{{op:'add_clip',track:main.id,clip:{{id:'c_e2e',name:'样例',source:{{type:'video',path:it.path,duration:it.duration}},start:0,src_in:0,src_out:it.duration}}}}]}});\
         location.hash='#/edit/'+id;{WAIT_EDITOR}return {{total:H.total(ch.project),rev:ch.revision}};",
        id = json!(ctx.live.id)
    );
    match js(ctx, &code, 60) {
        Ok(v) if (f(&v, "total") - expected).abs() < 0.1e6 => Status::Pass(format!("放上主轨，片长 {:.2}s，已切到编辑页", f(&v, "total") / 1e6)),
        Ok(v) => Status::Fail(format!("放上去后片长 {} 微秒不对", v["total"])),
        Err(s) => s,
    }
}

fn s2_preview_open(ctx: &mut Ctx) -> Status {
    let code = format!(
        "const id={id};const s=await H.until(()=>ev('preview:state').filter(e=>e.id===id).find(e=>e.presented>0),25000);\
         if(!s){{const last=ev('preview:state').filter(e=>e.id===id).slice(-1)[0];throw new Error('编辑页打开后 25 秒没有画面上屏。最后状态：'+JSON.stringify(last||null));}}return s;",
        id = json!(ctx.live.id)
    );
    match js(ctx, &code, 40) {
        Ok(v) if v["error"].is_null() => Status::Pass(format!("预览出画面了：上屏 {} 帧，丢 {} 帧，声卡 {}", v["presented"], v["dropped"], v["audio_device"])),
        Ok(v) => Status::Fail(format!("预览报错：{}", v["error"])),
        Err(s) => s,
    }
}

fn s2_split_delete(ctx: &mut Ctx) -> Status {
    let code = format!(
        "const id={id};let p=(await inv('project_open',{{id}})).project;\
         let c=await inv('edit_apply',{{id,ops:[{{op:'split',clip:H.at(p,10e6).id,at:10e6}}]}});p=c.project;\
         c=await inv('edit_apply',{{id,ops:[{{op:'split',clip:H.at(p,20e6).id,at:20e6}}]}});p=c.project;const pieces=H.main(p).clips.length;const before=H.total(p);\
         c=await inv('edit_apply',{{id,ops:[{{op:'delete',clips:[H.at(p,15e6).id],ripple:true}}]}});p=c.project;\
         return {{pieces,before,after:H.total(p),clips:H.main(p).clips.length,canUndo:c.canUndo}};",
        id = json!(ctx.live.id)
    );
    match js(ctx, &code, 60) {
        Ok(v) if v["pieces"] == 3 && v["clips"] == 2 && (f(&v, "before") - f(&v, "after") - 10e6).abs() < 2000.0 => Status::Pass(format!("切两刀得 3 段，删中间 10 秒并补齐：{:.2}s → {:.2}s", f(&v, "before") / 1e6, f(&v, "after") / 1e6)),
        Ok(v) => Status::Fail(format!("切/删结果不对：{v}")),
        Err(s) => s,
    }
}

fn s2_captions(ctx: &mut Ctx) -> Status {
    let code = format!(
        "const id={id};const cues=[[1e6,3e6,'第一条字幕：大家好'],[12e6,14e6,'第二条字幕：这里是中间'],[22e6,24e6,'第三条字幕：快结束了']];\
         const ops=[{{op:'add_track',kind:'caption',name:'字幕',id:'t_cap'}},...cues.map(c=>({{op:'add_cue',track:'t_cap',cue:{{start:c[0],end:c[1],text:c[2]}}}}))];\
         let c=await inv('edit_apply',{{id,ops}});const n=()=>c.project.tracks.find(t=>t.kind==='caption')?.clips.length||0;const added=n();const total=H.total(c.project);\
         c=await inv('edit_undo',{{id}});const afterUndo=n();c=await inv('edit_redo',{{id}});const afterRedo=n();\
         return {{added,afterUndo,afterRedo,total}};",
        id = json!(ctx.live.id)
    );
    match js(ctx, &code, 60) {
        Ok(v) if v["added"] == 3 && v["afterUndo"] == 0 && v["afterRedo"] == 3 => {
            ctx.live.expect = Some(Expect { duration: f(&v, "total") / 1e6, size: (1080, 1920), cues: [(1.0, 3.0), (12.0, 14.0), (22.0, 24.0)].iter().map(|(s, e)| CueTime { start: *s, end: *e }).collect() });
            Status::Pass("加了 3 条字幕；撤销后没了，重做后又回来".into())
        }
        Ok(v) => Status::Fail(format!("字幕/撤销重做不对：{v}")),
        Err(s) => s,
    }
}

fn s2_preview_seek(ctx: &mut Ctx) -> Status {
    let code = format!(
        "await inv('preview_scrub_audio',{{on:false}});const id={id};const base=(ev('preview:state').filter(e=>e.id===id).slice(-1)[0]||{{presented:0}}).presented;\
         await inv('preview_seek',{{id,at:2e6}});const a=await H.until(()=>ev('preview:state').filter(e=>e.id===id&&e.presented>base&&Math.abs(e.pos-2e6)<100000).slice(-1)[0],10000);\
         await inv('preview_scrub',{{id,at:13e6}});await H.sleep(500);await inv('preview_scrub_end',{{id}});\
         const b=await H.until(()=>ev('preview:state').filter(e=>e.id===id&&Math.abs(e.pos-13e6)<100000&&!e.scrubbing).slice(-1)[0],10000);\
         const last=ev('preview:state').filter(e=>e.id===id).slice(-1)[0];\
         return {{seek:a||null,scrub:b||null,last}};",
        id = json!(ctx.live.id)
    );
    match js(ctx, &code, 60) {
        Ok(v) if v["seek"].is_null() => Status::Fail(format!("定位到 2 秒后 10 秒内没有新画面上屏。最后状态：{}", v["last"])),
        Ok(v) if v["scrub"].is_null() => Status::Fail(format!("拖动到 13 秒松手后没有出全分辨率画面。最后状态：{}", v["last"])),
        Ok(v) if !v["last"]["error"].is_null() => Status::Fail(format!("预览报错：{}", v["last"]["error"])),
        Ok(v) => Status::Pass(format!("定位、拖动后都有画面上屏（共上屏 {} 帧，丢 {}，缓存 {} 帧）；没有按播放，所以没出声", v["last"]["presented"], v["last"]["dropped"], v["last"]["cached_frames"])),
        Err(s) => s,
    }
}

fn s2_export(ctx: &mut Ctx) -> Status {
    let out = ctx.work.join("stage2-out.mp4");
    let code = format!(
        "const id={id};const job=await inv('export_start',{{id,options:{{output:{o}}}}});\
         const done=await H.until(()=>ev('export:progress').filter(e=>e.job===job.job&&(e.state==='done'||e.state==='failed'||e.state==='cancelled')).slice(-1)[0],240000);\
         if(!done)throw new Error('导出 240 秒没结束');return done;",
        id = json!(ctx.live.id),
        o = json!(out)
    );
    match js(ctx, &code, 260) {
        Ok(v) if v["state"] == "done" => Status::Pass(format!("导出完成：{}", v["output"])),
        Ok(v) => Status::Fail(format!("导出没成功：{} {}", v["state"], v["error"])),
        Err(s) => s,
    }
}

fn s2_verify(ctx: &mut Ctx) -> Status {
    let (Some(ex), out) = (ctx.live.expect.clone(), ctx.work.join("stage2-out.mp4")) else { return Status::Pending("前面步骤没跑成，没有期望".into()) };
    if !out.is_file() {
        return Status::Fail("导出的文件不在".into());
    }
    verify::check_all(&out, &ex, &ctx.work.join("grabs-stage2"))
}

fn s2_screenshot(ctx: &mut Ctx) -> Status {
    let dir = ctx.work.join("shots");
    if let Err(e) = std::fs::create_dir(&dir) {
        return Status::Fail(format!("无法新建截图目录：{e}"));
    }
    let path = dir.join("window.png");
    let at = 2.0;
    let code = format!(r#"
        const id={id},target={at}*1e6,last=()=>ev('preview:state').filter(e=>e.id===id).slice(-1)[0];
        {WAIT_EDITOR}
        const expected='00:00:'+String(target/1e6).padStart(2,'0')+':00';
        const shown=()=>visible(tc)?.innerText.trim();
        const ready=(s,at)=>s&&!s.error&&!s.playing&&!s.scrubbing&&!s.peeking&&Math.abs(s.pos-at)<34000;
        const seek=async at=>{{
            const base=last()?.presented;
            await inv('preview_seek',{{id,at}});
            if(!await H.until(()=>ready(last(),at)&&last().presented>base,10000))
                throw new Error('截图前未收到目标位置的新画面：'+JSON.stringify(last()));
        }};
        if(Math.abs(last()?.pos-target)<34000)await seek(target+1e6);
        await seek(target);
        if(!await H.until(()=>shown()===expected,5000))
            throw new Error(tc+' 时间码应为 '+expected+'，实际 '+(shown()||'缺失或不可见'));
        const layout=()=>{{
            const rect=sel=>{{
                const node=visible(sel);
                if(!node)throw new Error('截图时缺失或不可见：'+sel+'，当前 '+location.hash);
                return node.getBoundingClientRect();
            }};
            if(location.hash!==route||shown()!==expected)
                throw new Error('截图时草稿或时间码不符：'+location.hash+'，'+tc+' '+shown());
            const v=rect(preview),wrap=rect('.ed-stage-wrap');
            if(!ready(last(),target)||v.left<wrap.left||v.top<wrap.top||v.right>wrap.right||v.bottom>wrap.bottom)
                throw new Error('截图时预览位置变化或画面被裁切');
            return [[innerWidth,innerHeight],[v,rect('.ed-player-bar'),rect('.ed-tl-heads')].map(r=>[r.left,r.top,r.right,r.bottom])];
        }};
        const before=layout();
        await inv('debug_snapshot',{{path:{p}}});
        if(JSON.stringify(before)!==JSON.stringify(layout()))throw new Error('截图时窗口布局发生变化');
        return before;
    "#, id = json!(ctx.live.id), p = json!(path));
    match js(ctx, &code, 60) {
        Ok(layout) => match std::fs::metadata(&path) {
            Ok(m) if m.len() > 20_000 => match verify::check_window(&path, layout, &ctx.work.join("stage2-out.mp4"), at) {
                Ok(detail) => Status::Pass(format!("窗口截图存好了：{}（{} KB），{detail}", path.display(), m.len() / 1024)),
                Err(e) => Status::Fail(format!("窗口截图校验失败：{e}")),
            },
            Ok(m) => Status::Fail(format!("截图太小（{} 字节），可能是空白", m.len())),
            Err(e) => Status::Fail(format!("截图文件没出来：{e}")),
        },
        Err(s) => s,
    }
}

fn s2_shop(ctx: &mut Ctx) -> Status {
    match js(ctx, "await inv('settings_set',{patch:{shop:{name:'示例工作室'}}});const s=await inv('settings_get');return s.shop&&s.shop.name;", 30) {
        Ok(v) if v == "示例工作室" => Status::Pass("设置里的店名 shop.name 存取一致（会当识别热词用）".into()),
        Ok(v) => Status::Fail(format!("settings.shop.name 读回来是 {v}，应该是「示例工作室」")),
        Err(s) => s,
    }
}

fn s2_busy(ctx: &mut Ctx) -> Status {
    const CODE: &str = r#"const id=__ID__;const p=(await inv('project_open',{id})).project;const clip=H.main(p).clips.reduce((a,b)=>(b.src_out-b.src_in)>(a.src_out-a.src_in)?b:a).id;
const quick=async()=>{try{return {ok:await inv('feature_run',{id,name:'yunxin.auto-clean',input:{what:'music'}})};}catch(e){return {err:e};}};
let longDone=0;
await inv('edit_apply',{id,ops:[{op:'set_speed',clip,speed:{constant:0.5},ripple:true}]});
const t0=Date.now();const long=inv('feature_run',{id,name:'yunxin.motion-edit',input:{clip,smooth:'flow'}}).then(v=>({ok:v}),e=>({err:e})).finally(()=>{longDone=Date.now();});
let run=null,seen=false;
while(!longDone&&Date.now()-t0<60000){const r=await inv('feature_running',{id});if(r){seen=true;run=r;if(r.secs>=2.3)break;}await H.sleep(40);}
const busy=(run&&run.secs>=2.3&&!longDone)?await quick():null;
await inv('feature_cancel',{id});const lr=await long;
const tries=[];let queued=null;
for(let k=0;k<5&&!queued;k++){
  let aDone=0;const ta=Date.now();const a=inv('feature_run',{id,name:'yunxin.even',input:{}}).then(v=>({ok:v}),e=>({err:e})).finally(()=>{aDone=Date.now();});
  let r=null;while(!aDone){r=await inv('feature_running',{id});if(r&&r.name==='yunxin.even')break;r=null;}
  if(!r){await a;tries.push('没赶上（响度统一 '+(aDone-ta)+'ms 就做完了）');continue;}
  const t=Date.now();const b=await quick();const bDone=Date.now();const ar=await a;
  queued={secs:r.secs,b,a:ar.err||'ok',bAfterA:bDone>=aDone,waited:bDone-t};
}
return {seen,run,busy,long:lr.err||'没停住，做完了',longMs:longDone-t0,queued,tries};"#;
    let code = CODE.replace("__ID__", &json!(ctx.live.id).to_string());
    let v = match js(ctx, &code, 180) {
        Ok(v) => v,
        Err(s) => return s,
    };
    let title = v["run"]["title"].as_str().unwrap_or("");
    let busy_msg = v["busy"]["err"]["message"].as_str().unwrap_or("");
    if v["busy"].is_null() {
        return Status::Fail(format!("长活（光流补帧）没撑到 2 秒就没了，看不了 busy（这台电脑太快就换更长的活）：{v}"));
    }
    if v["busy"]["err"]["code"] != "busy" || title.is_empty() || !busy_msg.contains(&format!("「{title}」")) {
        return Status::Fail(format!("长活跑过 2 秒时点快功能，应该马上回 busy、说「{title}」：{}", v["busy"]));
    }
    let q = &v["queued"];
    if q.is_null() {
        return Status::Fail(format!("5 次都没赶上短活在跑（{}），换个慢一点的短活", v["tries"]));
    }
    if !q["b"]["err"].is_null() || q["bAfterA"] != true {
        return Status::Fail(format!("短活在跑（{:.2} 秒）时点的功能应该排队、等它做完再做完，不回 busy：{q}", f(q, "secs")));
    }
    if v["long"]["code"] != "cancelled" {
        return Status::Fail(format!("停长活：应该 reject cancelled，实际 {}", v["long"]));
    }
    Status::Pass(format!(
        "长活「{title}」跑到 {:.1} 秒时点快功能：回 busy「{busy_msg}」；停掉了（cancelled）。短活「响度统一」跑到 {:.2} 秒时点的功能排在后面，等了 {} ms 做完、没回 busy",
        f(&v["run"], "secs"),
        f(q, "secs"),
        q["waited"]
    ))
}

fn s2_quit(ctx: &mut Ctx) -> Status {
    let _ = ctx;
    Status::Pass("（软件留着给阶段三用，跑完统一关）".into())
}

pub const STAGE2: [crate::Step; 13] = [
    ("1 起软件（隔离数据目录）", s2_launch),
    ("2 新建草稿", s2_create),
    ("3 导入样例视频", s2_import),
    ("4 放上时间线并打开编辑页", s2_place),
    ("5 预览出画面（上屏帧数）", s2_preview_open),
    ("6 切两刀、删中间一段", s2_split_delete),
    ("7 加字幕（含撤销重做）", s2_captions),
    ("8 预览定位、拖动都出画面", s2_preview_seek),
    ("9 导出 mp4", s2_export),
    ("10 校验成片（时长、音画、字幕、黑帧）", s2_verify),
    ("11 窗口截图", s2_screenshot),
    ("12 设置：店名 shop.name", s2_shop),
    ("13 在忙：长活跑过 2 秒回 busy 带名字，短活在跑时排队等", s2_busy),
];

#[allow(dead_code)]
pub const QUIT: crate::Step = ("退出软件", s2_quit);


fn mcp_bin() -> PathBuf {
    let target = std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| "target".into());
    Path::new(&target).join("debug/yunxin-mcp")
}

pub fn mcp(ctx: &mut Ctx) -> Result<&mut Mcp, Status> {
    if ctx.live.mcp.is_none() {
        let data = app(ctx)?.data_dir();
        if !data.join("mcp-bridge.json").is_file() {
            return Err(Status::Fail(format!("软件没挂 MCP 桥（{} 不存在）", data.join("mcp-bridge.json").display())));
        }
        let bin = mcp_bin();
        if !bin.is_file() {
            return Err(Status::Pending(format!("没有 {}：cd crates/mcp && cargo build --bin yunxin-mcp", bin.display())));
        }
        let mut m = Mcp::start(&bin, &data).map_err(Status::Fail)?;
        m.initialize().map_err(Status::Fail)?;
        ctx.live.mcp = Some(m);
    }
    ctx.live.mcp.as_mut().ok_or_else(|| Status::Fail("没连上 MCP".into()))
}

fn s3_list(ctx: &mut Ctx) -> Status {
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    match m.tools() {
        Ok(t) if t.len() == 16 && t.iter().all(|n| n.starts_with("jianji_")) => Status::Pass("initialize 通过，tools/list 共 16 个工具".into()),
        Ok(t) => Status::Fail(format!("工具数不对：{} 个 {t:?}", t.len())),
        Err(e) => Status::Fail(e),
    }
}

fn id_in(text: &str) -> Option<String> {
    text.split("id ").nth(1).map(|r| r.split_whitespace().next().unwrap_or("").to_string()).filter(|s| !s.is_empty())
}

fn total_of(ctx: &mut Ctx, id: &str) -> Result<f64, Status> {
    let v = js(ctx, &format!("const c=await inv('project_open',{{id:{}}});return H.total(c.project);", json!(id)), 30)?;
    Ok(v.as_f64().unwrap_or(0.0))
}

fn s3_open(ctx: &mut Ctx) -> Status {
    let sample = ctx.sample.display().to_string();
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    let out = match m.tool("jianji_open", json!({"new_name":"mcp验收","files":[sample]}), 120) {
        Ok(o) => o,
        Err(e) => return Status::Fail(e),
    };
    if out.is_error {
        return Status::Fail(format!("jianji_open 出错：{}", out.text));
    }
    let listed = match m.tool("jianji_projects", json!({}), 30) {
        Ok(o) => o.text,
        Err(e) => return Status::Fail(e),
    };
    let Some(id) = listed.lines().find(|l| l.contains("mcp验收")).and_then(id_in) else { return Status::Fail(format!("工程列表里找不到新工程：{listed}")) };
    let Some(rel) = out.text.lines().map(str::trim).find(|l| l.starts_with("assets/")) else { return Status::Fail(format!("没看到导入后的素材路径：{}", out.text)) };
    let rel = rel.to_string();
    ctx.live.mcp_dir = ctx.live.app.as_ref().map(|a| a.projects_dir().join(&id)).unwrap_or_default();
    ctx.live.mcp_id = id.clone();
    let add = json!({"project":id,"ops":[{"op":"add_clip","track":"t1","clip":{"id":"c_mcp","name":"样例","source":{"type":"video","path":rel},"start":0,"src_in":0,"src_out":41_000_000}}]});
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    match m.tool("jianji_timeline", add, 60) {
        Ok(o) if !o.is_error => Status::Pass(format!("新建工程 {id}，导入 {rel}，放上主轨")),
        Ok(o) => Status::Fail(format!("放片段失败：{}", o.text)),
        Err(e) => Status::Fail(e),
    }
}

fn seed_transcript(ctx: &Ctx) -> Result<(), String> {
    let clip = std::fs::read_dir(ctx.live.mcp_dir.join("assets")).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "mp4")).ok_or("草稿 assets 里没有视频")?;
    let key = yunxin_media::file_key(&clip).map_err(|e| e.to_string())?;
    let dir = ctx.live.mcp_dir.join(".yunxin/talk").join(key);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let fix = std::env::var_os("YX_E2E_TALK_FIXTURES").map(PathBuf::from).unwrap_or_else(|| ctx.root.join("crates/talk/tests/fixtures"));
    for n in ["chars.json", "voice.bin", "levels.bin"] {
        std::fs::copy(fix.join(format!("验收口播.{n}")), dir.join(n)).map_err(|e| format!("复制 {n}：{e}"))?;
    }
    Ok(())
}

fn s3_cut_talk(ctx: &mut Ctx) -> Status {
    if let Err(e) = seed_transcript(ctx) {
        return Status::Fail(format!("放听写缓存失败（请用 YX_E2E_TALK_FIXTURES 指定与口播样片匹配的验收口播.* 目录）：{e}"));
    }
    let id = ctx.live.mcp_id.clone();
    let before = match total_of(ctx, &id) {
        Ok(t) => t,
        Err(s) => return s,
    };
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    let out = match m.tool("jianji_cut_talk", json!({"project":id,"pause_to":0.7,"apply":true}), 120) {
        Ok(o) => o,
        Err(e) => return Status::Fail(e),
    };
    if out.is_error {
        return Status::Fail(format!("jianji_cut_talk 出错：{}", out.text));
    }
    let after = match total_of(ctx, &id) {
        Ok(t) => t,
        Err(s) => return s,
    };
    if after < before - 1e6 {
        Status::Pass(format!("规则剪口播：{:.2}s → {:.2}s", before / 1e6, after / 1e6))
    } else {
        Status::Fail(format!("剪完片长没变短：{:.2}s → {:.2}s。工具回话：{}", before / 1e6, after / 1e6, out.text.chars().take(300).collect::<String>()))
    }
}

fn s3_look(ctx: &mut Ctx) -> Status {
    let id = ctx.live.mcp_id.clone();
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    match m.tool("jianji_look", json!({"project":id,"times":[1.0]}), 90) {
        Ok(o) if o.images >= 1 => Status::Pass(format!("jianji_look 回了 {} 张图", o.images)),
        Ok(o) => Status::Fail(format!("jianji_look 没有图：{}", o.text)),
        Err(e) => Status::Fail(e),
    }
}

fn picture_jpeg(tools: &yunxin_media::Tools, frame: yunxin_media::Frame) -> Result<String, String> {
    use base64::Engine as _;
    use std::io::{Read, Write};
    use std::process::Stdio;

    let size = format!("{}x{}", frame.width, frame.height);
    let mut enc = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", "-", "-frames:v", "1", "-c:v", "mjpeg", "-q:v", "4", "-f", "image2pipe", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut input = enc.stdin.take().unwrap();
    let mut jpeg = Vec::new();
    let sent = std::thread::scope(|scope| {
        let writer = scope.spawn(move || input.write_all(&frame.data));
        let read = enc.stdout.take().unwrap().read_to_end(&mut jpeg);
        if read.is_err() {
            let _ = enc.kill();
        }
        matches!(writer.join(), Ok(Ok(()))) && read.is_ok()
    });
    let status = enc.wait().map_err(|e| e.to_string())?;
    if !sent || !status.success() || jpeg.is_empty() {
        return Err("样片对照帧编码失败".into());
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg))
}

fn source_picture(file: &Path, at: f64) -> Result<(f64, String), String> {
    use yunxin_media::{FrameOpts, Source, Tools};

    let tools = Tools::locate(App::binary().parent()).map_err(|e| e.to_string())?;
    let src = Source::open(&tools, file).map_err(|e| e.to_string())?;
    let video = src.info().video.as_ref().ok_or("样片没有画面")?;
    let (w, h) = video.display_size();
    let (w, h) = video.fit_within(w.min(720), h.min(720));
    let index = (at * video.fps).floor() as usize;
    let shown = yunxin_core::to_secs(yunxin_core::secs(index as f64 / video.fps));
    let opts = FrameOpts { hw: false, ..FrameOpts::rgba(w, h) };
    let frame = src.frames(0.0, at + 1.0 / video.fps, &opts).map_err(|e| e.to_string())?
        .nth(index).ok_or("样片没有目标帧")?.map_err(|e| e.to_string())?;
    Ok((shown, picture_jpeg(&tools, frame)?))
}

#[test]
fn source_picture_matches_only_the_requested_video_frame() {
    struct Sample(PathBuf);
    impl Drop for Sample {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("ramp.mp4"));
            let _ = std::fs::remove_dir(&self.0);
        }
    }

    let tools = yunxin_media::Tools::locate(App::binary().parent()).unwrap();
    let dir = std::env::temp_dir().join(format!("yunxin-source-picture-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let sample = Sample(dir);
    let file = sample.0.join("ramp.mp4");
    let status = Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-n", "-f", "lavfi", "-i", "nullsrc=s=96x64:r=30:d=1.5,geq=lum='32+4*N':cb=128:cr=128", "-c:v", "libx264", "-qp", "0"])
        .arg(&file).status().unwrap();
    assert!(status.success());
    let at = 1.25;
    let (shown, jpeg) = source_picture(&file, at).unwrap();
    let src = yunxin_media::Source::open(&tools, &file).unwrap();
    assert_eq!(src.fps(), 30.0);
    let video = src.info().video.as_ref().unwrap();
    let (w, h) = video.display_size();
    let (w, h) = video.fit_within(w.min(720), h.min(720));
    let opts = yunxin_media::FrameOpts::rgba(w, h);
    let n = yunxin_core::video_frame(yunxin_core::secs(at), src.fps(), Some(yunxin_core::secs(src.video_duration())));
    assert_eq!(shown, yunxin_core::to_secs(yunxin_core::secs(n / src.fps())));
    assert!(shown < at && at < shown + 1.0 / src.fps());
    for k in [n - 1.0, n, n + 1.0] {
        let frame = src.frame_at(k / src.fps(), &opts).unwrap();
        assert_eq!(picture_jpeg(&tools, frame).unwrap() == jpeg, k == n);
    }
    let broken = yunxin_media::Tools { ffmpeg: "/usr/bin/false".into(), ..tools };
    assert!(picture_jpeg(&broken, src.frame_at(shown, &opts).unwrap()).is_err());
}

fn s3_source_picture(ctx: &mut Ctx) -> Status {
    let at = 1.25;
    let (shown, jpeg) = match source_picture(&ctx.sample, at) {
        Ok(v) => v,
        Err(e) => return Status::Fail(e),
    };
    let expect = format!("c_mcp 素材第 {shown} 秒");
    let id = ctx.live.mcp_id.clone();
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    let list = match m.tool("jianji_actions", json!({}), 30) {
        Ok(o) if !o.is_error => o.text,
        Ok(o) => return Status::Fail(o.text),
        Err(e) => return Status::Fail(e),
    };
    for action in ["yunxin.duck", "yunxin.pic-frame"] {
        if !list.lines().any(|line| line.starts_with(&format!("{action}  "))) {
            return Status::Fail(format!("jianji_actions 没列 {action}"));
        }
    }
    match m.tool("jianji_run", json!({"project":id,"name":"pic-frame","input":{"at":at,"clips":["c_mcp"]}}), 90) {
        Ok(o) if !o.is_error && o.images == 1 && o.text.lines().any(|line| line == expect) && o.jpeg.as_deref() == Some(jpeg.as_str()) => {
            Status::Pass(format!("功能表列出配乐自动变小与素材截图，{expect}，单张 JPEG 与原片对应帧一致"))
        }
        Ok(o) => Status::Fail(format!("pic-frame 期望 {expect}，回了 {} 张图，样片帧匹配 {}，{}", o.images, o.jpeg.as_deref() == Some(jpeg.as_str()), o.text)),
        Err(e) => Status::Fail(e),
    }
}

fn s3_timeline_undo(ctx: &mut Ctx) -> Status {
    let id = ctx.live.mcp_id.clone();
    let before = match total_of(ctx, &id) {
        Ok(t) => t,
        Err(s) => return s,
    };
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    let args = json!({"project":id,"ops":[{"op":"cut_range","start":1_000_000,"end":2_000_000}],"notes":["验收：剪掉一秒"]});
    match m.tool("jianji_timeline", args, 60) {
        Ok(o) if !o.is_error => {}
        Ok(o) => return Status::Fail(format!("cut_range 失败：{}", o.text)),
        Err(e) => return Status::Fail(e),
    }
    let mid = match total_of(ctx, &id) {
        Ok(t) => t,
        Err(s) => return s,
    };
    let ev = js(ctx, "const e=ev('project:changed').filter(x=>x.by==='mcp'&&(x.ops||[]).some(o=>o.op==='cut_range')).slice(-1)[0];return e?{notes:e.notes,by:e.by}:null;", 20);
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    if let Err(e) = m.tool("jianji_undo", json!({"project":id}), 60) {
        return Status::Fail(e);
    }
    let back = match total_of(ctx, &id) {
        Ok(t) => t,
        Err(s) => return s,
    };
    let note_ok = matches!(&ev, Ok(v) if v["notes"][0] == "验收：剪掉一秒");
    if (before - mid - 1e6).abs() > 5000.0 {
        return Status::Fail(format!("cut_range 后应短 1 秒：{:.2}s → {:.2}s", before / 1e6, mid / 1e6));
    }
    if (back - before).abs() > 5000.0 {
        return Status::Fail(format!("撤销后没回来：{:.2}s，应是 {:.2}s", back / 1e6, before / 1e6));
    }
    if !note_ok {
        return Status::Fail(format!("界面收到的改动事件没带理由（notes）：{ev:?}"));
    }
    Status::Pass(format!("cut_range 剪掉 1 秒（{:.2}s → {:.2}s），界面事件 by=mcp 带理由；撤销后回到 {:.2}s", before / 1e6, mid / 1e6, back / 1e6))
}

fn s3_export(ctx: &mut Ctx) -> Status {
    let id = ctx.live.mcp_id.clone();
    let want = match total_of(ctx, &id) {
        Ok(t) => t / 1e6,
        Err(s) => return s,
    };
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    let out = match m.tool("jianji_export", json!({"project":id}), 280) {
        Ok(o) => o,
        Err(e) => return Status::Fail(e),
    };
    let Some(file) = out.text.split("导出好了：").nth(1).map(|r| r.split(['（', '\n']).next().unwrap_or("").trim().to_string()) else { return Status::Fail(format!("没看到导出路径：{}", out.text)) };
    let file = PathBuf::from(file);
    if !file.is_file() {
        return Status::Fail(format!("成片不在：{}", file.display()));
    }
    let ex = Expect { duration: want, size: (1080, 1920), cues: vec![] };
    let mut notes = Vec::new();
    for r in [verify::check_basic(&file, &ex), verify::check_black(&file)] {
        match r {
            Ok(m) => notes.push(m),
            Err(e) => return Status::Fail(e),
        }
    }
    let _ = std::fs::create_dir_all(ctx.work.join("grabs-mcp"));
    let _ = verify::grab_png(&file, 1.0, &ctx.work.join("grabs-mcp").join("mcp-export.png"));
    Status::Pass(notes.join("；"))
}

fn s3_listen(ctx: &mut Ctx) -> Status {
    if !crate::app::models_cache().join("packs/asr-local").exists() {
        return crate::no_model("语音识别模型包没装进测试用的模型缓存（见 crates/models/examples/install_local.rs）".into());
    }
    let sample = ctx.sample.display().to_string();
    let m = match mcp(ctx) {
        Ok(m) => m,
        Err(s) => return s,
    };
    let out = match m.tool("jianji_open", json!({"new_name":"真听","files":[sample]}), 120) {
        Ok(o) if !o.is_error => o,
        Ok(o) => return Status::Fail(o.text),
        Err(e) => return Status::Fail(e),
    };
    let Some(rel) = out.text.lines().map(str::trim).find(|l| l.starts_with("assets/")).map(str::to_string) else { return Status::Fail(format!("没看到导入路径：{}", out.text)) };
    let listed = m.tool("jianji_projects", json!({}), 30).map(|o| o.text).unwrap_or_default();
    let Some(id) = listed.lines().find(|l| l.contains("真听")).and_then(id_in) else { return Status::Fail(format!("找不到工程：{listed}")) };
    let add = json!({"project":id,"ops":[{"op":"add_clip","track":"t1","clip":{"id":"c_asr","name":"样例","source":{"type":"video","path":rel},"start":0,"src_in":0,"src_out":41_000_000}}]});
    if let Err(e) = m.tool("jianji_timeline", add, 60) {
        return Status::Fail(e);
    }
    let t = std::time::Instant::now();
    match m.tool("jianji_transcript", json!({"project":id}), 420) {
        Ok(o) if !o.is_error && o.text.lines().count() >= 4 && o.text.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count() >= 40 => {
            Status::Pass(format!("真听一遍（本地语音识别，不用缓存）：{:.0} 秒听完，{} 行逐字稿", t.elapsed().as_secs_f64(), o.text.lines().count()))
        }
        Ok(o) => Status::Fail(format!("逐字稿未达到 4 行、40 个汉字的要求，返回 {} 行", o.text.lines().count())),
        Err(e) => Status::Fail(e),
    }
}

pub const MCP_STEPS: [crate::Step; 8] = [
    ("MCP-1 起 yunxin-mcp：initialize、tools/list 共 16 个", s3_list),
    ("MCP-2 新建工程、导入样例、放上时间线", s3_open),
    ("MCP-2B 查看功能表、截片段的原画面", s3_source_picture),
    ("MCP-3 规则剪口播（jianji_cut_talk）", s3_cut_talk),
    ("MCP-4 看画面（jianji_look 回图片）", s3_look),
    ("MCP-5 cut_range + 理由，再撤销", s3_timeline_undo),
    ("MCP-6 导出并校验成片", s3_export),
    ("MCP-7 真听一遍（本地语音识别，不用缓存）", s3_listen),
];


fn s3_agent(ctx: &mut Ctx) -> Status {
    let id = ctx.live.mcp_id.clone();
    if id.is_empty() {
        return Status::Pending("等上面 MCP 步骤建好工程".into());
    }
    let before = match total_of(ctx, &id) {
        Ok(t) => t,
        Err(s) => return s,
    };
    let mock = match Mock::start() {
        Ok(m) => m,
        Err(e) => return Status::Fail(format!("起不了假 AI 服务器：{e}")),
    };
    mock.push(calls(&[("call_1", "jianji_brief", json!({})), ("call_2", "jianji_timeline", json!({"ops": [{"op":"cut_range","start":2_000_000,"end":3_000_000}], "notes": ["假AI：剪一秒"]}))]));
    mock.push(say("好了，我剪掉了第 2 到第 3 秒。"));
    let set = format!(
        "await inv('settings_set',{{patch:{{ai:{{provider:'custom',baseUrl:{u},model:'mock-1',keys:{{custom:'local-test'}}}}}}}});const s=await inv('settings_get');return s.ai.provider==='custom'&&s.ai.baseUrl==={u}&&s.ai.model==='mock-1';",
        u = json!(mock.url)
    );
    match js(ctx, &set, 30) {
        Ok(Value::Bool(true)) => {}
        Ok(_) => return Status::Fail("本机自定义模型配置未生效".into()),
        Err(s) => return s,
    }
    let code = format!(
        "const id={id};const n0=ev('ai:event').length;await inv('ai_chat_send',{{id,text:'把第2秒到第3秒剪掉'}});\
         const fin=await H.until(()=>ev('ai:event').slice(n0).filter(e=>e.id===id&&(e.event.type==='done'||e.event.type==='error')).slice(-1)[0],60000);\
         return {{events:ev('ai:event').slice(n0).filter(e=>e.id===id).map(e=>e.event),fin:fin||null,changed:ev('project:changed').filter(x=>x.by==='mcp').slice(-1)[0]?.ops||null}};",
        id = json!(id)
    );
    let r = js(ctx, &code, 90);
    let after = total_of(ctx, &id).unwrap_or(0.0);
    let v = match r {
        Ok(v) => v,
        Err(s) => return s,
    };
    let evs = v["events"].as_array().cloned().unwrap_or_default();
    let count = |t: &str| evs.iter().filter(|e| e["type"] == t).count();
    let results: Vec<String> = evs.iter().filter(|e| e["type"] == "tool_result").map(|e| format!("{}={}{}", e["name"], e["ok"], if e["ok"] == true { String::new() } else { format!("（{}）", e["text"].as_str().unwrap_or("").chars().take(120).collect::<String>()) })).collect();
    if v["fin"].is_null() {
        return Status::Fail(format!("60 秒内没收到 done/error。事件类型数：text={} tool_call={}", count("text"), count("tool_call")));
    }
    if v["fin"]["event"]["type"] == "error" || evs.iter().any(|e| e["type"] == "error") {
        return Status::Fail(format!("AI 对话出错：{:?}", evs.iter().find(|e| e["type"] == "error")));
    }
    if count("tool_call") != 2 || count("tool_result") != 2 || count("text") < 5 || count("done") != 1 {
        return Status::Fail(format!("事件不对：text={} tool_call={} tool_result={} done={}；结果 {results:?}", count("text"), count("tool_call"), count("tool_result"), count("done")));
    }
    if (before - after - 1e6).abs() > 5000.0 {
        return Status::Fail(format!("假 AI 的 cut_range 没改到草稿：{:.2}s → {:.2}s；结果 {results:?}", before / 1e6, after / 1e6));
    }
    let reqs = mock.got.lock().map(|g| g.len()).unwrap_or(0);
    if reqs != 2 || evs.iter().any(|e| e["type"] == "tool_result" && e["ok"] != true) {
        return Status::Fail(format!("本机模型收到 {reqs} 次请求，工具结果 {results:?}"));
    }
    if let Err(s) = js(ctx, &format!("await inv('edit_undo',{{id:{}}});await inv('settings_set',{{patch:{{ai:{{baseUrl:null,model:null,keys:{{custom:null}}}}}}}});return 1;", json!(id)), 30) {
        return s;
    }
    Status::Pass(format!("流式事件齐：text {} 段、tool_call 2、tool_result {results:?}、done；草稿 {:.2}s → {:.2}s；假服务器收到 {reqs} 次请求", count("text"), before / 1e6, after / 1e6))
}

pub const AGENT_STEPS: [crate::Step; 1] = [("AGENT-1 内置 AI 对接本机自定义模型接口：流式事件 + 工具改草稿", s3_agent)];
