
use crate::{err, Gpu, Result};

pub struct Lut {
    pub size: u32,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    pub(crate) view: wgpu::TextureView,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CubeData {
    pub size: u32,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    pub table: Vec<[f32; 3]>,
}

pub fn parse_cube(text: &str) -> Result<CubeData> {
    let mut size = 0u32;
    let mut dmin = [0.0f32; 3];
    let mut dmax = [1.0f32; 3];
    let mut table = Vec::new();
    let three = |rest: &str, line: usize| -> Result<[f32; 3]> {
        let mut v = rest.split_whitespace().map(str::parse::<f32>);
        match (v.next(), v.next(), v.next(), v.next()) {
            (Some(Ok(r)), Some(Ok(g)), Some(Ok(b)), None) if r.is_finite() && g.is_finite() && b.is_finite() => Ok([r, g, b]),
            _ => err(format!(".cube 第 {line} 行应该是三个有限数")),
        }
    };
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (key, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match key {
            "TITLE" | "LUT_3D_INPUT_RANGE" => {}
            "LUT_1D_SIZE" => return err("只支持 3D LUT（这个 .cube 是 1D 的）"),
            "LUT_3D_SIZE" => size = rest.trim().parse().or_else(|_| err(format!(".cube 第 {} 行边长不对", i + 1)))?,
            "DOMAIN_MIN" => dmin = three(rest, i + 1)?,
            "DOMAIN_MAX" => dmax = three(rest, i + 1)?,
            _ if key.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') || key.parse::<f32>().is_ok() => table.push(three(line, i + 1)?),
            _ => {}
        }
    }
    if !(2..=256).contains(&size) {
        return err(".cube 没写 LUT_3D_SIZE，或者边长不在 2–256");
    }
    if table.len() != (size * size * size) as usize {
        return err(format!(".cube 应该有 {} 行颜色，实际 {} 行", size * size * size, table.len()));
    }
    if (0..3).any(|c| dmax[c] <= dmin[c]) {
        return err(".cube 的 DOMAIN_MAX 要比 DOMAIN_MIN 大");
    }
    Ok(CubeData { size, domain_min: dmin, domain_max: dmax, table })
}

impl Lut {
    pub fn from_cube(gpu: &Gpu, text: &str) -> Result<Lut> {
        Ok(Lut::from_data(gpu, &parse_cube(text)?))
    }

    pub fn load(gpu: &Gpu, path: &std::path::Path) -> Result<Lut> {
        let text = std::fs::read_to_string(path).or_else(|e| err(format!("读不了 LUT 文件 {}：{e}", path.display())))?;
        Lut::from_cube(gpu, &text)
    }

    pub fn from_data(gpu: &Gpu, d: &CubeData) -> Lut {
        let n = d.size;
        let mut half = Vec::with_capacity(d.table.len() * 8);
        for c in &d.table {
            for v in [c[0], c[1], c[2], 1.0] {
                half.extend_from_slice(&half::f16::from_f32(v).to_le_bytes());
            }
        }
        let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lut"),
            size: wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        gpu.queue.write_texture(
            t.as_image_copy(),
            &half,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n * 8), rows_per_image: Some(n) },
            wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n },
        );
        Lut { size: n, domain_min: d.domain_min, domain_max: d.domain_max, view: t.create_view(&Default::default()) }
    }

    pub fn identity(gpu: &Gpu, n: u32) -> Lut {
        Lut::from_data(gpu, &identity_data(n))
    }
}

pub fn identity_data(n: u32) -> CubeData {
    let k = (n - 1) as f32;
    let mut table = Vec::with_capacity((n * n * n) as usize);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                table.push([r as f32 / k, g as f32 / k, b as f32 / k]);
            }
        }
    }
    CubeData { size: n, domain_min: [0.0; 3], domain_max: [1.0; 3], table }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cube() {
        let text = "TITLE \"t\"\n# 注释\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n\
                    0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let d = parse_cube(text).unwrap();
        assert_eq!(d, identity_data(2));
        assert!(parse_cube("LUT_3D_SIZE 2\n0 0 0\n").is_err());
        assert!(parse_cube("LUT_1D_SIZE 4\n").is_err());
    }
}
