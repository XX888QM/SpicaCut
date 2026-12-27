use yunxin_render as gfx;

pub fn test_gpu() -> Option<gfx::Gpu> {
    match gfx::Gpu::new() {
        Ok(gpu) => Some(gpu),
        Err(e) if e.0.starts_with("找不到能用的显卡：") => {
            eprintln!("跳过模板 GPU 测试：{e}");
            None
        }
        Err(e) => panic!("模板 GPU 初始化失败：{e}"),
    }
}
