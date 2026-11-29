//! APMI 运行时（3DMigoto fork，APMIv1 API）的下载与安装
//!
//! 安装包不再分发 APMI：清单 `apmi.json` 与压缩包 `APMI-<版本>.zip`
//! 发布在 GitHub Release，程序按需下载到可配置的 APMI 目录（默认 `<数据根>\APMI`）：
//!
//! ```text
//! <APMI 目录>\d3d11.dll / d3dx.ini / Core\APMI\**   ← 本模块负责
//! <APMI 目录>\Mods / ShaderFixes / d3dx_user.ini    ← 用户数据，始终保留
//! <数据根>\apmi.json                                ← 已安装版本记录
//! ```
//!
//! 下载走流式读取，按 Content-Length 向前端发 `apmi-progress` 事件；
//! 有 sha256 时先校验再解压，解压到暂存目录校验必需文件，最后逐个覆盖写入，
//! 失败不会破坏现有运行时。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::net;
use crate::paths;

/// 托管仓库（APMI 运行时所在项目，与 APManager 仓库分开）
const RELEASE_REPO: &str = "xiaoyi36c/APMI";
/// 清单资产名，与 zip 一起放在 Release 里
const MANIFEST_ASSET: &str = "apmi.json";

/// 解压后必须具备的文件，缺任意一个都视为包损坏
pub(crate) const REQUIRED: [&str; 4] = [
    "d3d11.dll",
    "d3dcompiler_47.dll",
    "d3dx.ini",
    "Core/APMI/main.ini",
];

/// 下载过程中每次上报的字节间隔
const PROGRESS_STEP: u64 = 512 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub version: String,
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub min_app_version: Option<String>,
}

/// 已安装运行时记录（`<数据根>\apmi.json`）
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub version: String,
    pub installed_at: u64,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApmiStatus {
    /// 运行时文件齐全
    pub installed: bool,
    pub version: Option<String>,
    pub installed_at: Option<u64>,
    /// 缺失的必需文件（为空表示齐全）
    pub missing: Vec<String>,
    /// 运行时目录（展示用）
    pub dir: String,
    /// Mods 目录（`<dir>\Mods`）
    pub mods_dir: String,
    /// 默认运行时目录（用于「恢复默认」与自定义标记）
    pub default_dir: String,
    /// 是否使用了自定义目录
    pub custom: bool,
}

/// 下载进度事件
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// manifest / download / verify / extract / done
    pub stage: &'static str,
    pub downloaded: u64,
    pub total: u64,
    pub percent: f64,
}

/// 清单地址：Release 的 latest 发布里固定叫 apmi.json
pub fn manifest_url() -> String {
    format!(
        "https://github.com/{}/releases/latest/download/{}",
        RELEASE_REPO, MANIFEST_ASSET
    )
}

/// 拉取远端清单
pub fn fetch_manifest() -> Result<Manifest, String> {
    let url = manifest_url();
    let response = ureq::get(&url)
        .set("User-Agent", net::USER_AGENT)
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| format!("获取 APMI 清单失败（{}）: {}", url, e))?;
    let text = response
        .into_string()
        .map_err(|e| format!("读取 APMI 清单失败: {}", e))?;
    serde_json::from_str(&text).map_err(|e| format!("APMI 清单格式错误: {}", e))
}

/// 当前安装状态
pub fn status(app: &AppHandle) -> ApmiStatus {
    let dir = paths::apmi_dir();
    let default_dir = paths::default_apmi_dir(app);
    let missing: Vec<String> = REQUIRED
        .iter()
        .filter(|rel| !dir.join(rel).is_file())
        .map(|rel| rel.to_string())
        .collect();
    let record = read_record(&paths::config_dir(app));
    // 版本来源优先级：本程序安装记录 → 接管目录里 main.ini 的版本 → config 里的旧记录
    let version = record
        .as_ref()
        .map(|r| r.version.clone())
        .filter(|v| !v.is_empty())
        .or_else(|| crate::apmi_custom::detect_version(&dir))
        .or_else(|| crate::config::load(app).loader_version.filter(|v| !v.is_empty()));
    ApmiStatus {
        installed: missing.is_empty(),
        version,
        installed_at: record.map(|r| r.installed_at),
        missing,
        mods_dir: dir.join("Mods").display().to_string(),
        default_dir: default_dir.display().to_string(),
        custom: dir != default_dir,
        dir: dir.display().to_string(),
    }
}

/// 运行时是否就绪（安装游戏前必须满足）
pub fn ensure_ready(app: &AppHandle) -> Result<(), String> {
    let status = status(app);
    if status.installed {
        return Ok(());
    }
    Err(format!(
        "APMI 运行时未安装（缺少 {}），请先在首页点击「下载 APMI 运行时」",
        if status.missing.is_empty() {
            "运行时文件".to_string()
        } else {
            status.missing.join("、")
        }
    ))
}

/// 下载并按需安装最新运行时。
/// 已安装同版本且文件齐全时直接返回，避免重复下载。
pub fn install(app: &AppHandle) -> Result<Vec<String>, String> {
    emit_progress(app, "manifest", 0, 0);
    let manifest = fetch_manifest()?;

    let current = status(app);
    if current.installed && current.version.as_deref() == Some(manifest.version.as_str()) {
        emit_progress(app, "done", 0, 0);
        let mut log = vec![format!("APMI 运行时已是最新版本 {}", manifest.version)];
        log.extend(ensure_workspace());
        return Ok(log);
    }

    if let Some(min) = manifest.min_app_version.as_deref() {
        let app_version = env!("CARGO_PKG_VERSION");
        if version_lt(app_version, min) {
            return Err(format!(
                "APMI {} 需要 APManager {} 及以上，当前 {}。请先更新 APManager",
                manifest.version, min, app_version
            ));
        }
    }

    let data_dir = paths::config_dir(app);
    let work = data_dir.join(".apmi");
    fs::create_dir_all(&work).map_err(|e| format!("创建临时目录失败: {}", e))?;
    let zip_path = work.join("apmi.zip");
    let _ = fs::remove_file(&zip_path);

    download_to(app, &manifest.url, &zip_path, manifest.size)?;

    if !manifest.sha256.is_empty() {
        emit_progress(app, "verify", 0, 0);
        let actual = sha256_file(&zip_path)?;
        if !actual.eq_ignore_ascii_case(&manifest.sha256) {
            let _ = fs::remove_file(&zip_path);
            return Err(format!(
                "APMI 包校验失败（期望 {}…，实际 {}…），已删除下载文件",
                &manifest.sha256[..manifest.sha256.len().min(8)],
                &actual[..actual.len().min(8)]
            ));
        }
    }

    emit_progress(app, "extract", 0, 0);
    let mut log = install_from_zip(&zip_path, &data_dir, &paths::apmi_dir(), &manifest)?;

    let _ = config_set_version(app, &manifest.version);
    let _ = fs::remove_file(&zip_path);
    let _ = fs::remove_dir_all(work.join("staging"));

    emit_progress(app, "done", 0, 0);
    log.extend(ensure_workspace());
    log.push(format!("APMI 运行时 {} 已安装到 {}", manifest.version, paths::apmi_dir().display()));
    Ok(log)
}

/// 运行时就绪后铺好 APMI 目录骨架：`Mods` / `ShaderFixes` 与默认角色目录，
/// 保证侧栏列出的 `<角色名>` 在磁盘上真实存在（下载完即可用，无需再点准备）
///
/// 启动时也会调用一次，用于修复旧版本「侧栏有角色、磁盘上没有目录」的状态。
pub(crate) fn ensure_workspace() -> Vec<String> {
    let mut log: Vec<String> = Vec::new();
    let apmi = paths::apmi_dir();
    for sub in ["Mods", "ShaderFixes"] {
        let _ = fs::create_dir_all(apmi.join(sub));
    }

    let mods_root = apmi.join("Mods");
    let created = crate::mods::ensure_character_dirs(&mods_root);
    if created > 0 {
        log.push(format!(
            "已创建 {} 个默认角色目录（Mods\\<角色名>\\）",
            created
        ));
    }
    let migrated = crate::mods::migrate_character_dirs(&mods_root);
    if migrated > 0 {
        log.push(format!(
            "已迁移 {} 个角色目录（去掉「角色_」前缀）",
            migrated
        ));
    }
    log
}

/// 解压 + 校验 + 覆盖写入（不联网，便于测试）
fn install_from_zip(
    zip_path: &Path,
    data_dir: &Path,
    loader_dir: &Path,
    manifest: &Manifest,
) -> Result<Vec<String>, String> {
    let staging = data_dir.join(".apmi").join("staging");
    let _ = fs::remove_dir_all(&staging);
    extract_zip(zip_path, &staging)?;

    // 容忍包内多套一层目录（例如 APMI-1.3.3/ 开头）
    let mut root = staging.clone();
    if !root.join("d3d11.dll").is_file() {
        let mut children = fs::read_dir(&root)
            .map_err(|e| format!("读取暂存目录失败: {}", e))?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir());
        if let (Some(first), None) = (children.next(), children.next()) {
            root = first;
        }
    }
    for rel in REQUIRED {
        if !root.join(rel).is_file() {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("APMI 包缺少必要文件: {}", rel));
        }
    }

    fs::create_dir_all(loader_dir).map_err(|e| format!("创建运行时目录失败: {}", e))?;
    let mut log: Vec<String> = Vec::new();
    // 覆盖前备份现有 d3dx.ini：用户可能在这份配置里调过狩猎 / 日志开关
    match crate::apmi_custom::backup_ini(data_dir, loader_dir, "runtime") {
        Ok(Some(backup)) => log.push(format!("已备份旧 d3dx.ini 到 {}", backup.path)),
        Ok(None) => {}
        Err(e) => log.push(format!("备份旧 d3dx.ini 失败（继续覆盖）: {}", e)),
    }
    let copied = copy_tree_overwrite(&root, loader_dir)?;
    write_record(data_dir, manifest)?;

    let _ = fs::remove_dir_all(&staging);
    log.push(format!(
        "已写入 {} 个运行时文件（Mods / ShaderFixes 保留）",
        copied
    ));
    Ok(log)
}

/// 递归覆盖写入：Mods / ShaderFixes / d3dx_user.ini 不在包里，因此天然保留
fn copy_tree_overwrite(src: &Path, dst: &Path) -> Result<usize, String> {
    let mut count = 0usize;
    let entries = fs::read_dir(src).map_err(|e| format!("读取 {} 失败: {}", src.display(), e))?;
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            fs::create_dir_all(&to).map_err(|e| format!("创建 {} 失败: {}", to.display(), e))?;
            count += copy_tree_overwrite(&from, &to)?;
        } else {
            if to.is_file() {
                let _ = fs::remove_file(&to);
            }
            fs::copy(&from, &to)
                .map_err(|e| format!("写入 {} 失败: {}", to.display(), e))?;
            count += 1;
        }
    }
    Ok(count)
}

/// 解压 zip（拒绝 `..` 与绝对路径）
fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("打开 APMI 包失败: {}", e))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("读取 APMI 包失败: {}", e))?;
    fs::create_dir_all(dest).map_err(|e| format!("创建解压目录失败: {}", e))?;

    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("读取压缩包条目失败: {}", e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if name.starts_with("__MACOSX/") {
            continue;
        }
        let rel = entry
            .enclosed_name()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| format!("压缩包内含非法路径: {}", name))?;
        let out = dest.join(&rel);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建 {} 失败: {}", parent.display(), e))?;
        }
        let mut writer = fs::File::create(&out)
            .map_err(|e| format!("创建 {} 失败: {}", out.display(), e))?;
        std::io::copy(&mut entry, &mut writer)
            .map_err(|e| format!("解压 {} 失败: {}", rel.display(), e))?;
    }
    Ok(())
}

/// 流式下载并上报进度
fn download_to(app: &AppHandle, url: &str, dest: &Path, fallback_total: u64) -> Result<(), String> {
    let response = ureq::get(url)
        .set("User-Agent", net::USER_AGENT)
        .timeout(Duration::from_secs(600))
        .call()
        .map_err(|e| format!("下载 APMI 失败（{}）: {}", url, e))?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(fallback_total);

    let mut reader = response.into_reader();
    let mut file = fs::File::create(dest).map_err(|e| format!("创建临时文件失败: {}", e))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut done: u64 = 0;
    let mut last_emit: u64 = 0;
    loop {
        let read = reader
            .read(&mut buf)
            .map_err(|e| format!("下载中断: {}", e))?;
        if read == 0 {
            break;
        }
        file.write_all(&buf[..read])
            .map_err(|e| format!("写入下载内容失败: {}", e))?;
        done += read as u64;
        if done - last_emit >= PROGRESS_STEP {
            last_emit = done;
            emit_progress(app, "download", done, total);
        }
    }
    file.flush().map_err(|e| format!("写入下载内容失败: {}", e))?;
    emit_progress(app, "download", done, total);
    Ok(())
}

fn emit_progress(app: &AppHandle, stage: &'static str, downloaded: u64, total: u64) {
    let percent = if total > 0 {
        (downloaded as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let _ = app.emit(
        "apmi-progress",
        Progress {
            stage,
            downloaded,
            total,
            percent,
        },
    );
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("打开下载文件失败: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf).map_err(|e| format!("读取下载文件失败: {}", e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn record_path(data_dir: &Path) -> PathBuf {
    data_dir.join("apmi.json")
}

pub fn read_record(data_dir: &Path) -> Option<Record> {
    let text = fs::read_to_string(record_path(data_dir)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_record(data_dir: &Path, manifest: &Manifest) -> Result<(), String> {
    write_record_raw(data_dir, &manifest.version, &manifest.url)
}

/// 写版本记录（接管本地已有安装时也用这里登记版本与来源）
pub fn write_record_raw(data_dir: &Path, version: &str, source: &str) -> Result<(), String> {
    let record = Record {
        version: version.to_string(),
        installed_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        source: source.to_string(),
    };
    let text = serde_json::to_string_pretty(&record).map_err(|e| format!("序列化记录失败: {}", e))?;
    let _ = fs::create_dir_all(data_dir);
    fs::write(record_path(data_dir), text).map_err(|e| format!("写入版本记录失败: {}", e))
}

/// 删除版本记录（切换到没有运行时的目录时调用，避免状态栏显示过期版本）
pub fn clear_record(data_dir: &Path) {
    let _ = fs::remove_file(record_path(data_dir));
}

/// 同步 `config.json` 的 loader_version（设置页 / 状态栏展示用）
fn config_set_version(app: &AppHandle, version: &str) -> Result<(), String> {
    crate::config::set_loader_version(app, version)
}

/// 简易版本比较：1.3.10 > 1.3.9；非数字段按字符串比较
pub(crate) fn version_lt(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<String> {
        v.trim_start_matches('v')
            .split(['.', '-', '+'])
            .map(|s| s.to_string())
            .collect()
    };
    let (left, right) = (parse(a), parse(b));
    for (x, y) in left.iter().zip(right.iter()) {
        match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(nx), Ok(ny)) if nx != ny => return nx < ny,
            (Ok(_), Ok(_)) => {}
            _ => {
                if x != y {
                    return x < y;
                }
            }
        }
    }
    left.len() < right.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in files {
            zip.start_file(*name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    /// 解压安装：必需文件写入 APMI 目录，用户的 Mods / d3dx_user.ini 不被覆盖
    #[test]
    fn install_zip_keeps_user_data() {
        let base = std::env::temp_dir().join(format!("apmanager-apmi-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data = base.join("data");
        let loader = data.join("Loader");
        fs::create_dir_all(loader.join("Mods").join("佩佩")).unwrap();
        fs::write(loader.join("Mods").join("佩佩").join("model.ini"), b"user").unwrap();
        fs::write(loader.join("d3dx_user.ini"), b"user-ini").unwrap();
        fs::create_dir_all(&data).unwrap();

        let zip_path = base.join("apmi.zip");
        write_zip(
            &zip_path,
            &[
                ("d3d11.dll", b"dll"),
                ("d3dcompiler_47.dll", b"dll2"),
                ("d3dx.ini", b"ini"),
                ("Core/APMI/main.ini", b"main"),
            ],
        );

        let manifest = Manifest {
            version: "1.3.3".to_string(),
            url: "https://example.com/APMI-1.3.3.zip".to_string(),
            sha256: String::new(),
            size: 0,
            notes: String::new(),
            min_app_version: None,
        };
        let log = install_from_zip(&zip_path, &data, &loader, &manifest).unwrap();
        assert!(!log.is_empty());

        assert!(loader.join("d3d11.dll").is_file());
        assert!(loader.join("Core").join("APMI").join("main.ini").is_file());
        assert_eq!(
            fs::read(loader.join("Mods").join("佩佩").join("model.ini")).unwrap(),
            b"user"
        );
        assert_eq!(fs::read(loader.join("d3dx_user.ini")).unwrap(), b"user-ini");

        let record = read_record(&data).unwrap();
        assert_eq!(record.version, "1.3.3");

        let _ = fs::remove_dir_all(&base);
    }

    /// 必需文件缺失时整体失败，且不动已有的 APMI 目录
    #[test]
    fn install_zip_rejects_incomplete_package() {
        let base = std::env::temp_dir().join(format!("apmanager-apmi-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data = base.join("data");
        let loader = data.join("Loader");
        fs::create_dir_all(&loader).unwrap();
        fs::write(loader.join("d3d11.dll"), b"old").unwrap();
        fs::create_dir_all(&data).unwrap();

        let zip_path = base.join("bad.zip");
        write_zip(&zip_path, &[("d3d11.dll", b"new")]);

        let manifest = Manifest {
            version: "9.9.9".to_string(),
            url: String::new(),
            sha256: String::new(),
            size: 0,
            notes: String::new(),
            min_app_version: None,
        };
        assert!(install_from_zip(&zip_path, &data, &loader, &manifest).is_err());
        assert_eq!(fs::read(loader.join("d3d11.dll")).unwrap(), b"old");
        assert!(read_record(&data).is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn version_compare() {
        assert!(version_lt("1.3.2", "1.3.3"));
        assert!(version_lt("1.3.9", "1.3.10"));
        assert!(!version_lt("1.3.3", "1.3.3"));
        assert!(!version_lt("1.4.0", "1.3.9"));
    }
}
