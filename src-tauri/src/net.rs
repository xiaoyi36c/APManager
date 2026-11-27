//! 网络访问：文件下载（APMI 运行时不支持在线更新，仅保留下载能力）

use std::fs;
use std::io::Write;
use std::path::Path;

pub const USER_AGENT: &str = "APManager-Launcher";

/// 下载文件到指定路径
pub fn download_to(url: &str, dest: &Path) -> Result<(), String> {
    let response = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .timeout(std::time::Duration::from_secs(300))
        .call()
        .map_err(|e| format!("下载失败: {}", e))?;

    let mut reader = response.into_reader();
    let mut file = fs::File::create(dest).map_err(|e| format!("创建文件失败: {}", e))?;
    std::io::copy(&mut reader, &mut file)
        .map_err(|e| format!("写入下载内容失败: {}", e))?;
    file.flush().map_err(|e| format!("写入下载内容失败: {}", e))?;
    let _ = Write::flush(&mut file);
    Ok(())
}
