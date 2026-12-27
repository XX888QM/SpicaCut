use std::path::PathBuf;

pub fn face() -> PathBuf {
    ["YUNXIN_FACE_MODEL", "YX_FACE_MODEL", "YX_E2E_FACE_MODEL"].iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx"))
}
