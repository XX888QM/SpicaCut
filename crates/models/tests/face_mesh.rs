
use std::path::PathBuf;
use std::sync::Arc;
use yunxin_models::*;

fn local() -> Vec<PathBuf> {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::var_os("YX_E2E_VISION").map(PathBuf::from).unwrap_or_else(|| here.join("../../tests-e2e/.models-cache/vision"));
    vec![
        std::env::var_os("YX_MESH_MODEL").map(PathBuf::from).unwrap_or_else(|| here.join("../vision/tools/tflite2onnx/face_mesh_478.onnx")),
        std::env::var_os("YX_MESH_LICENSE").map(PathBuf::from).unwrap_or_else(|| dir.join("licenses/MediaPipe-LICENSE.txt")),
    ]
}

#[test]
fn catalog_entry() {
    let c = Catalog::builtin();
    let p = c.get("face-mesh-478").unwrap();
    assert_eq!(p.features, vec!["face-mesh".to_string()]);
    assert_eq!((p.license.spdx.as_str(), p.license.file.as_deref()), ("Apache-2.0", Some("MediaPipe-LICENSE.txt")));
    assert!(p.files.iter().any(|f| f.dest == "MediaPipe-LICENSE.txt"), "许可原文跟着包走");
    assert_eq!(p.installed_size, p.files.iter().map(|f| f.size).sum::<u64>());
    assert!(p.description.contains("自建镜像待定"), "没有下载地址要写明");
    assert_eq!(c.packs_for_feature("face-mesh").len(), 1);
}

#[tokio::test]
async fn installs_from_the_converted_file() {
    let files = local();
    for f in &files {
        assert!(f.is_file(), "文件不在：{}（模型用 crates/vision/tools/tflite2onnx/convert.py 重新转）", f.display());
    }
    let tmp = std::env::temp_dir().join(format!("yunxin-face-mesh-{}", std::process::id()));
    let store = Arc::new(Store::open(&tmp, Catalog::builtin()).unwrap());
    assert_eq!(store.missing_for_feature("face-mesh"), vec!["face-mesh-478".to_string()]);
    let dl = Downloader::new(store.clone());
    let wrong = dl.install_from_file("face-mesh-478", &files[1..], Arc::new(|_: &Progress| {}), &CancellationToken::new()).await;
    assert!(wrong.is_err());
    dl.install_from_file("face-mesh-478", &files, Arc::new(|_: &Progress| {}), &CancellationToken::new()).await.unwrap();
    assert!(store.missing_for_feature("face-mesh").is_empty());
    let model = store.path_of("face-mesh-478", "face_mesh_478.onnx").unwrap();
    assert_eq!(std::fs::read(&model).unwrap(), std::fs::read(&files[0]).unwrap());
    assert!(std::fs::read_to_string(store.path_of("face-mesh-478", "MediaPipe-LICENSE.txt").unwrap()).unwrap().contains("Apache License"));
    let _ = std::fs::remove_dir_all(&tmp);
}
