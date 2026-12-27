use std::path::Path;

fn main() -> std::io::Result<()> {
    let catalog = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog.json");
    std::fs::write(catalog, yunxin_render_fx::catalog::catalog_json())
}
