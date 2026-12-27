
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("目录里没有这个包：{0}")]
    UnknownPack(String),
    #[error("没有装好：{0}")]
    NotInstalled(String),
    #[error("读写出错：{0}")]
    Io(#[from] io::Error),
    #[error("网络出错：{0}")]
    Http(String),
    #[error("校验失败 {file}：应为 {expected}，实际 {actual}")]
    ChecksumMismatch {
        file: String,
        expected: String,
        actual: String,
    },
    #[error("这个文件不属于该包（大小或 sha256 对不上）：{file}（sha256 {actual}）")]
    UnexpectedFile {
        file: String,
        actual: String,
    },
    #[error("磁盘空间不够：需要 {need} 字节，只剩 {free} 字节")]
    InsufficientSpace {
        need: u64,
        free: u64,
    },
    #[error("已取消")]
    Cancelled,
    #[error("解压失败：{0}")]
    Extract(String),
    #[error("目录格式错误：{0}")]
    Catalog(String),
    #[error("该模型暂不支持在线下载，请用「从文件装」导入离线文件")]
    OfflineOnly,
    #[error("正在安装，稍后再删")]
    Busy,
}

pub type Result<T> = std::result::Result<T, Error>;
