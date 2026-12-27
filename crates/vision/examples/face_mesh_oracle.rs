
use std::process::Command;
use yunxin_vision::face::mesh::{FaceMesh, Roi};
use yunxin_vision::face::yunet::YuNet;

fn bgr_of(path: &str, w: usize, h: usize) -> Vec<u8> {
    let out = Command::new("ffmpeg").args(["-v", "error", "-i", path, "-f", "rawvideo", "-pix_fmt", "bgr24", "-"]).output().expect("ffmpeg");
    assert_eq!(out.stdout.len(), w * h * 3, "{path} 读不出画面");
    out.stdout
}

fn stats(e: &[f64]) -> (f64, f64) {
    (e.iter().sum::<f64>() / e.len() as f64, e.iter().cloned().fold(0.0, f64::max))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 3 {
        eprintln!("用法：face_mesh_oracle <模型.onnx> <libonnxruntime> <oracle.json> [YuNet.onnx]");
        std::process::exit(2);
    }
    let mesh = FaceMesh::new(a[0].as_ref(), a[1].as_ref()).expect("模型");
    let yunet = a.get(3).map(|m| YuNet::with_sessions(m.as_ref(), a[1].as_ref(), 2, 1, false).expect("YuNet"));
    let list: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let (mut all, mut ours) = (vec![], vec![]);
    for item in list.as_array().unwrap() {
        let (w, h) = (item["w"].as_u64().unwrap() as usize, item["h"].as_u64().unwrap() as usize);
        let path = item["image"].as_str().unwrap();
        let bgr = bgr_of(path, w, h);
        let pts = |k: usize| -> Vec<[f64; 2]> { item["runs"][k].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap() * w as f64, p[1].as_f64().unwrap() * h as f64]).collect() };
        let (first, truth) = (pts(0), pts(1));
        let roi = Roi::of_landmarks(&first);
        let (got, ok) = mesh.run(&bgr, w, h, &roi).unwrap();
        let e: Vec<f64> = got.iter().zip(&truth).map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1])).collect();
        let (m, x) = stats(&e);
        print!("{:<10} 框 {:>3.0} 像素 转 {:+5.1}°  同一个框：平均差 {m:.2}、最大 {x:.2} 像素（有脸 {ok:.3}）", path.rsplit('/').next().unwrap(), roi.size, roi.angle.to_degrees());
        all.extend(e);
        if let Some(y) = &yunet {
            let found = y.marks(&bgr, w, h).unwrap();
            if let Some(f) = found.first() {
                let p = mesh.landmarks(&bgr, w, h, f).unwrap().expect("认不出");
                let e: Vec<f64> = p.iter().zip(&truth).map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1])).collect();
                let (m, x) = stats(&e);
                print!("；自己定框：平均 {m:.2}、最大 {x:.2}");
                ours.extend(e);
            }
        }
        println!();
    }
    let (m, x) = stats(&all);
    let mut s = all.clone();
    s.sort_by(f64::total_cmp);
    println!("同一个框，{} 张图 × 478 点：平均差 {m:.3} 像素，95% 在 {:.3} 以内，最大 {x:.3}", all.len() / 478, s[s.len() * 95 / 100]);
    if !ours.is_empty() {
        let (m, x) = stats(&ours);
        println!("自己定框（YuNet → 点 → 再定框）：平均差 {m:.3} 像素，最大 {x:.3}");
    }
}
