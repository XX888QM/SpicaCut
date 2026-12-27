
use std::sync::Arc;
use yunxin_models::{Catalog, CancellationToken, Downloader, PackStatus, Store};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("用法：install_local <存放根目录> <包编号> <文件>...");
        std::process::exit(2);
    }
    let store = Arc::new(Store::open(&args[0], Catalog::builtin()).expect("打开存放目录"));
    let dl = Downloader::new(store.clone());
    let files: Vec<_> = args[2..].iter().map(Into::into).collect();
    let progress = Arc::new(|p: &yunxin_models::Progress| eprintln!("{:?} {}/{}", p.phase, p.downloaded, p.total));
    match dl.install_from_file(&args[1], &files, progress, &CancellationToken::new()).await {
        Ok(dir) => {
            let ok = matches!(store.status(&args[1]), Ok(PackStatus::Installed { .. }));
            println!("已安装：{}（状态{}）", dir.display(), if ok { "Installed" } else { "异常" });
        }
        Err(e) => {
            eprintln!("失败：{e}");
            std::process::exit(1);
        }
    }
}
