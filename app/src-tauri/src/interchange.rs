
use crate::editor::By;
use crate::error::{CmdError, Res};
use crate::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

impl App {
    pub fn export_editor(&self, id: &str, kind: &str, path: Option<&str>) -> Res<Value> {
        self.export_editor_with(id, kind, path, false, false, false)
    }

    pub fn export_editor_with(&self, id: &str, kind: &str, path: Option<&str>, render: bool, collect: bool, masks_ok: bool) -> Res<Value> {
        let out = match path {
            Some(p) if !Path::new(p).is_absolute() => return Err(CmdError::invalid("工程要存的位置要是完整路径")),
            p => p.map(PathBuf::from),
        };
        let dir = self.export_dir();
        let (r, _) = self
            .sessions
            .with(id, By::Ui, |s| {
                let extras = yunxin_engine::nle::Extras { render, collect, masks_ok, ..Default::default() };
                Ok(s.export_editor_options(kind, out, Some(&dir), extras, &yunxin_core::Reporter::silent())?)
            })?;
        Ok(json!({ "file": r.file, "subtitles": r.subtitles, "left_out": r.left_out, "changed": r.changed, "media": r.media }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn app(t: &Path) -> App {
        let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
    }

    #[test]
    fn exports_to_the_export_folder_and_never_overwrites() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.create(Some("探店"), crate::new_project).unwrap();
        let mut doc = a.store.read(&d.id).unwrap();
        doc["tracks"][0]["clips"] = json!([{
            "id": "c1", "start": 0, "src_in": 0, "src_out": 2000000, "source": { "type": "video", "path": "/没有/门头.mp4" },
            "face_mask": { "from": 0, "fps": 30.0, "cell": 0.05, "frames": [], "ok": true, "faces": true },
        }]);
        doc["tracks"].as_array_mut().unwrap().push(json!({ "id": "t9", "kind": "caption", "clips": [
            { "id": "q1", "start": 0, "src_in": 0, "src_out": 1000000, "source": { "type": "cue", "text": "大家好" } },
        ] }));
        a.store.write(&d.id, &doc).unwrap();
        let dir = a.export_dir();

        let e = a.export_editor(&d.id, "premiere", None).unwrap_err();
        assert!(e.message.contains("打了码") && e.message.contains("露脸"), "{}", e.message);
        assert!(!dir.join("探店.xml").exists());
        let ok = |kind: &str, path: Option<&str>| a.export_editor_with(&d.id, kind, path, false, false, true);
        let r = ok("premiere", None).unwrap();
        assert_eq!(r["file"], json!(dir.join("探店.xml")));
        assert_eq!(r["subtitles"], json!(dir.join("探店.srt")));
        assert!(std::fs::read_to_string(dir.join("探店.xml")).unwrap().contains("<xmeml version=\"4\">"));
        assert!(r["left_out"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("人脸打码")), "{r}");
        let again = ok("premiere", None).unwrap();
        assert_eq!(again["file"], json!(dir.join("探店 (2).xml")), "重名往后排，不盖");

        let r = ok("fcpxml", None).unwrap();
        assert_eq!(r["file"], json!(dir.join("探店.fcpxml")));
        assert_eq!(r["subtitles"], Value::Null, "FCPXML 的字幕在工程里");
        let r = ok("otio", None).unwrap();
        let otio: Value = serde_json::from_str(&std::fs::read_to_string(r["file"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(otio["OTIO_SCHEMA"], "Timeline.1");

        let given = t.path().join("给的位置.xml");
        ok("premiere", given.to_str()).unwrap();
        assert_eq!(ok("premiere", given.to_str()).unwrap_err().code, "invalid", "给的位置有了不盖");
        assert_eq!(ok("premiere", Some("相对.xml")).unwrap_err().code, "invalid");
        assert_eq!(ok("otio", t.path().join("x.xml").to_str()).unwrap_err().code, "invalid");
        assert_eq!(ok("edl", None).unwrap_err().code, "invalid");
    }
}
