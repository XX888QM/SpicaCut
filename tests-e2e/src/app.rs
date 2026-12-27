
use crate::hook::Hook;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BOOT: &str = r#"(()=>{if(window.__boot)return;window.__boot=1;const P='http://127.0.0.1:__PORT__';const T=window.__TAURI__;const inv=T.core.invoke;window.__ev={};for(const n of ['preview:state','project:changed','export:progress','ai:event','media:skipped']){T.event.listen(n,e=>{const a=(window.__ev[n]=window.__ev[n]||[]);a.push(e.payload);if(a.length>600)a.shift();});}const AF=Object.getPrototypeOf(async function(){}).constructor;(async()=>{try{await fetch(P+'/hello',{mode:'no-cors'});}catch(e){}for(;;){let t='';try{t=await(await fetch(P+'/next')).text();}catch(e){await new Promise(r=>setTimeout(r,500));continue;}if(!t)continue;let out;try{const v=await new AF('inv','ev',t)(inv,n=>window.__ev[n]||[]);out={ok:v===undefined?null:v};}catch(e){out={err:(e&&(e.message||JSON.stringify(e)))||String(e)};}try{await fetch(P+'/result',{method:'POST',mode:'no-cors',body:JSON.stringify(out)});}catch(e){}}})();})()"#;

pub struct App {
    child: Child,
    hook: Hook,
    pub home: PathBuf,
}

impl App {
    pub fn binary() -> PathBuf {
        let target = std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| "target".into());
        Path::new(&target).join("debug/yunxin-jianji-rs")
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn data_dir(&self) -> PathBuf {
        self.home.join("data")
    }

    pub fn projects_dir(&self) -> PathBuf {
        self.home.join("data/movies/Projects")
    }

    pub fn launch(home: &Path, ui_dist: &Path) -> Result<App, String> {
        let bin = App::binary();
        if !bin.is_file() {
            return Err(format!("没有 {}：先 `cd app/src-tauri && cargo build --features shots`（或者给 run.sh 加 --build）", bin.display()));
        }
        std::fs::create_dir_all(home).map_err(|e| e.to_string())?;
        install_local_packs(&home.join("data"));
        install_face_model(&home.join("data"));
        allow_ai_folders(&home.join("data"));
        let ui_port = crate::hook::serve_ui(ui_dist.to_path_buf()).map_err(|e| format!("起不了界面文件服务：{e}"))?;
        let hook = Hook::start().map_err(|e| format!("起不了测试钩子：{e}"))?;
        let boot = BOOT.replace("__PORT__", &hook.port.to_string());
        let child = Command::new(&bin)
            .env("HOME", home)
            .env("YUNXIN_DATA_DIR", home.join("data"))
            .env("YUNXIN_DEV_PORT", ui_port.to_string())
            .env_remove("YUNXIN_START_PAGE")
            .env("YUNXIN_DEBUG_JS", boot)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("起不了软件：{e}"))?;
        let app = App { child, hook, home: home.to_path_buf() };
        let end = Instant::now() + Duration::from_secs(60);
        while !app.hook.hello() {
            if Instant::now() > end {
                return Err("软件开了 60 秒，页面里的测试脚本还没连上（界面没加载？）".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(app)
    }

    pub fn js(&self, code: &str, timeout_secs: u64) -> Result<Value, String> {
        self.hook.run(code, Duration::from_secs(timeout_secs))
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn models_cache() -> PathBuf {
    std::env::var_os("YX_E2E_MODELS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(".models-cache"))
}

fn install_local_packs(data: &Path) {
    let Ok(rd) = std::fs::read_dir(models_cache().join("packs")) else { return };
    let dst = data.join("models/packs");
    if std::fs::create_dir_all(&dst).is_err() {
        return;
    }
    for e in rd.flatten() {
        let link = dst.join(e.file_name());
        let _ = std::fs::remove_file(&link);
        let _ = std::os::unix::fs::symlink(e.path(), &link);
    }
}

fn install_face_model(data: &Path) {
    let src = std::env::var_os("YX_E2E_FACE_MODEL").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx"));
    if !src.is_file() {
        return;
    }
    let ort = std::env::var_os("YX_E2E_ORT").map(PathBuf::from).unwrap_or_else(|| models_cache().join("packs/asr-runtime-macos/2.0.4/lib/libonnxruntime.dylib"));
    if ort.is_file() && !data.join("models/packs/asr-runtime-macos").exists() {
        let lib = data.join("models/packs/asr-runtime-macos/2.0.4/lib");
        if std::fs::create_dir_all(&lib).is_ok() {
            let _ = std::fs::remove_file(lib.join("libonnxruntime.dylib"));
            let _ = std::os::unix::fs::symlink(&ort, lib.join("libonnxruntime.dylib"));
            let _ = std::fs::write(data.join("models/packs/asr-runtime-macos/2.0.4/.installed.json"), r#"{"id":"asr-runtime-macos","version":"2.0.4"}"#);
        }
    }
    if data.join("models/packs/face-yunet").is_symlink() {
        return;
    }
    let dir = data.join("models/packs/face-yunet/2023mar");
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::copy(&src, dir.join("face_detection_yunet_2023mar.onnx"));
        let _ = std::fs::write(dir.join(".installed.json"), r#"{"id":"face-yunet","version":"2023mar"}"#);
    }
}

fn allow_ai_folders(data: &Path) {
    let sample = std::env::var_os("YX_E2E_SAMPLE").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/engine/tests/fixtures/验收口播.mp4"));
    let Ok(sample) = sample.canonicalize() else { return };
    let Some(dir) = sample.parent() else { return };
    let _ = std::fs::create_dir_all(data);
    let _ = std::fs::write(data.join("ai-folders.json"), serde_json::to_vec_pretty(&[dir.display().to_string()]).unwrap_or_default());
}
