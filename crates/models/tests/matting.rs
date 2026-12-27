
use std::path::PathBuf;
use std::sync::Arc;
use yunxin_models::*;

fn local() -> Vec<PathBuf> {
    let base = std::env::var_os("YX_E2E_VISION").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests-e2e/.models-cache/vision"));
    vec![base.join("portrait.onnx"), base.join("licenses/MODNet-LICENSE.txt")]
}

#[test]
fn catalog_entry() {
    let c = Catalog::builtin();
    let p = c.get("matting-modnet").unwrap();
    assert_eq!(p.features, vec!["cutout".to_string()]);
    assert_eq!(p.license.spdx, "Apache-2.0");
    assert_eq!(p.license.file.as_deref(), Some("MODNet-LICENSE.txt"));
    assert!(p.files.iter().any(|f| f.dest == "MODNet-LICENSE.txt"), "许可原文跟着包走");
    assert_eq!(p.installed_size, p.files.iter().map(|f| f.size).sum::<u64>());
    assert_eq!(c.packs_for_feature("cutout").len(), 1);
}

#[tokio::test]
async fn installs_from_the_copy_the_current_version_ships() {
    let files = local();
    for f in &files {
        assert!(f.is_file(), "现版的模型文件不在了：{}", f.display());
    }
    let tmp = std::env::temp_dir().join(format!("yunxin-matting-{}", std::process::id()));
    let store = Arc::new(Store::open(&tmp, Catalog::builtin()).unwrap());
    assert_eq!(store.missing_for_feature("cutout"), vec!["matting-modnet".to_string()]);
    let dl = Downloader::new(store.clone());
    dl.install_from_file("matting-modnet", &files, Arc::new(|_: &Progress| {}), &CancellationToken::new()).await.unwrap();
    assert!(matches!(store.status("matting-modnet").unwrap(), PackStatus::Installed { .. }));
    assert!(store.missing_for_feature("cutout").is_empty());
    let model = store.path_of("matting-modnet", "portrait.onnx").unwrap();
    assert_eq!(std::fs::read(&model).unwrap(), std::fs::read(&files[0]).unwrap());
    assert!(std::fs::read_to_string(store.path_of("matting-modnet", "MODNet-LICENSE.txt").unwrap()).unwrap().contains("Apache License"));
    assert!(files[0].is_file(), "原文件不动");
    let _ = std::fs::remove_dir_all(&tmp);
}
