
use crate::{Ctx, Status};
use std::path::Path;



fn copy_draft(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let name = e.file_name();
        if name == ".openfilm" {
            continue;
        }
        let (from, to) = (e.path(), dst.join(&name));
        let kind = e.file_type()?;
        if kind.is_dir() {
            copy_draft(&from, &to)?;
        } else if kind.is_file() {
            std::fs::copy(&from, &to)?;
        } else {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "验收样例只收普通文件和目录"));
        }
    }
    Ok(())
}

pub fn old_projects(ctx: &Ctx) -> std::path::PathBuf {
    ctx.root.join("crates/migrate/tests/fixtures")
}

pub fn import_copy(ctx: &Ctx, name: &str, src: &Path) -> Result<(yunxin_migrate::convert::Imported, std::path::PathBuf), String> {
    let draft = ctx.work.join("drafts").join(name);
    let out = ctx.work.join("imported").join(name);
    let _ = std::fs::remove_dir_all(&draft);
    copy_draft(src, &draft).map_err(|err| format!("复制 {name} 失败：{err}"))?;
    let opts = yunxin_migrate::convert::Options { draft_dir: draft, out_dir: out.clone(), ..Default::default() };
    let imp = yunxin_migrate::convert::import_draft(&opts).map_err(|err| format!("{name} 导入失败：{err}"))?;
    let _ = std::fs::create_dir_all(&out);
    let file = out.join(format!("{name}.yxproj"));
    imp.project.save(&file).and_then(|_| yunxin_core::Project::load(&file).map(|_| ())).map_err(|err| format!("{name} 导入后存不了或读不回：{}", err.message))?;
    let _ = std::fs::write(out.join("导入报告.txt"), imp.report.to_text(name));
    Ok((imp, out))
}

fn migrate_fixtures(ctx: &mut Ctx) -> Status {
    let projects = old_projects(ctx);
    let mut done = Vec::new();
    for (fixture, name) in [("make/talk", "口播包装"), ("make/car", "车辆介绍"), ("make/product", "产品介绍"), ("make/promo", "活动促销"), ("make/promo-voice", "带配音促销"), ("real", "验收口播")] {
        let src = if fixture == "real" {
            let dir = std::env::var_os("YX_E2E_DRAFT").map(std::path::PathBuf::from).unwrap_or_else(|| projects.join(fixture));
            let (Ok(src), Ok(work)) = (dir.canonicalize(), ctx.work.canonicalize()) else {
                return Status::Fail("请用 YX_E2E_DRAFT 指定可读取的本地草稿目录".into());
            };
            if !src.join("film.html").is_file() || work.starts_with(&src) || src.starts_with(&work) {
                return Status::Fail("请用 YX_E2E_DRAFT 指定包含 film.html 且与工作目录分开的本地草稿".into());
            }
            src
        } else {
            projects.join(fixture)
        };
        let imp = match import_copy(ctx, name, &src) {
            Ok((i, _)) => i,
            Err(err) => return Status::Fail(err),
        };
        done.push(format!("{name}（{} 个片段，没带过来 {} 项）", imp.report.clips, imp.report.count(yunxin_migrate::report::Level::丢失)));
    }
    Status::Pass(done.join("；"))
}

pub const MIGRATE: [crate::Step; 1] = [("导入六个现版草稿样例", migrate_fixtures)];
