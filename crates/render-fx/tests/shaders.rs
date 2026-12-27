
fn check(name: &str, src: &str) {
    let full = format!("{}\n{}", include_str!("../src/shaders/common.wgsl"), src);
    let module = wgpu::naga::front::wgsl::parse_str(&full).unwrap_or_else(|e| panic!("{name} 语法错：\n{}", e.emit_to_string(&full)));
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::empty())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name} 校验错：\n{}", e.emit_to_string(&full)));
}

#[test]
fn transition_shader_is_valid() {
    check("转场", include_str!("../src/shaders/transition.wgsl"));
}

#[test]
fn effect_shader_is_valid() {
    check("特效", include_str!("../src/shaders/effect.wgsl"));
}
