
use std::time::Instant;
use yunxin_core::faces::FacePoints;
use yunxin_core::{Reporter, SECOND};
use yunxin_vision::face::mesh::{FaceMesh, MeshDetector};
use yunxin_vision::face::points::track_points;
use yunxin_vision::face::yunet::YuNet;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 6 {
        eprintln!("用法：face_points <视频> <从> <几秒> <YuNet.onnx> <libonnxruntime> <输出.json> [face_mesh_478.onnx]");
        std::process::exit(2);
    }
    let sec = |s: &str| (s.parse::<f64>().unwrap() * SECOND as f64) as i64;
    let mut det = YuNet::new(a[3].as_ref(), a[4].as_ref()).expect("YuNet");
    let mut mesh = a.get(6).map(|m| FaceMesh::new(m.as_ref(), a[4].as_ref()).expect("478 点模型"));
    let t = Instant::now();
    let span = track_points(a[0].as_ref(), sec(&a[1]), sec(&a[2]), &mut det, mesh.as_mut().map(|m| m as &mut dyn MeshDetector), &Reporter::silent()).expect("找点");
    let secs = t.elapsed().as_secs_f64();
    println!("{} 帧，{:.2} 秒，每秒 {:.1} 帧（{}）", span.count, secs, span.count as f64 / secs, if span.mesh { "5 点 + 478 点" } else { "只有 5 点" });
    std::fs::write(&a[5], serde_json::to_string(&FacePoints { spans: vec![span] }).unwrap()).unwrap();
}
