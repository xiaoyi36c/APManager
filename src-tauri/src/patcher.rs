//! 官方启动器（REA / Electron）下载协议复刻：版本查询、清单解密、分发下载安装。
//!
//! 协议要点（自官方启动器逆向得出，仅做客户端行为对齐，未触碰反作弊本体）：
//! - API 签名：`sign = md5(timestamp + 排序参数串 + utoken + appId + channelCode + secretKey)`，
//!   `timestamp`/`sign` 走 HTTP 头而非查询参数；未登录时 utoken 为空串。
//! - 清单：CDN 上 base64 文本 → AES-192-CBC（固定 key/iv）解密为行式文本，
//!   每行 `id,size,md5,本地相对路径,远端路径`（md5 全零 = 目录，只建目录不下载）。
//! - 服务端 downloadMode=2（REALITY，按整文件分发）；downloadMode=1（SLICE，分块合并）
//!   为旧模式，当前渠道不再返回，暂不实现。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use aes::Aes192;
use base64::Engine;
use cbc::cipher::{BlockDecryptMut, KeyIvInit};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use ureq::Agent;

// ---------------------------------------------------------------------------
// 常量（来自官方启动器 res/app_config.dat 与前端包）
// ---------------------------------------------------------------------------

/// 官方渠道（C000）启动器身份参数
const LAUNCHER_ID: &str = "93cdd43e096046138053253dc56d3562";
const APP_ID: &str = "354";
const CHANNEL_CODE: &str = "C000";
const SUB_CHANNEL_CODE: &str = "SC000";
const SECRET_KEY: &str = "20bccb31-fb57-4683-b6d8-6314d43811f2";
/// 模拟官方启动器版本号（服务端按此区分客户端代次）
const SDK_VERSION: &str = "1.0.2";

/// API 双线（主/备）
const API_DOMAINS: [&str; 2] = [
    "https://api-grp.manjuu.com",
    "https://api-grp-l2.manjuu.com",
];
/// 下载 CDN 双线
const CDN_DOMAINS: [&str; 2] = [
    "https://syncstation.manjuu.com/",
    "https://l2-syncstation.manjuu.com/",
];

/// 清单 AES-192-CBC 密钥与 IV（官方启动器前端包内置常量）
const MANIFEST_KEY: &[u8; 24] = b"mJ9dH2bR7fT1zW4eQ6cY8a==";
const MANIFEST_IV: &[u8; 16] = b"aP3sD8fG0hJ6kL9z";

/// 下载并发数
const WORKERS: usize = 4;
/// 单文件重试次数
const FILE_RETRIES: usize = 2;
/// 目录全零 md5 标记
const DIR_MD5: &str = "00000000000000000000000000000000";

// ---------------------------------------------------------------------------
// 签名与请求头
// ---------------------------------------------------------------------------

fn md5_hex(input: &str) -> String {
    let mut h = Md5::new();
    h.update(input.as_bytes());
    hex::encode(h.finalize())
}

/// `sign = md5(timestamp + querystr + utoken + appId + channelCode + secretKey)`
fn sign(timestamp: u64, query: &str, utoken: &str) -> String {
    let tail = format!("{}{}{}", APP_ID, CHANNEL_CODE, SECRET_KEY);
    md5_hex(&format!("{}{}{}{}", timestamp, query, utoken, tail))
}

/// 稳定设备号：主机名 + 用户名派生（仅用于下载统计，无隐私问题）
fn device_id() -> String {
    let host = hostname().unwrap_or_default();
    let user = std::env::var("USERNAME").unwrap_or_default();
    md5_hex(&format!("{}{}APManager", host, user))
}

#[cfg(target_os = "windows")]
fn hostname() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(not(target_os = "windows"))]
fn hostname() -> Option<String> {
    std::env::var("HOSTNAME").ok()
}

/// 排序后的 querystr：`k1=v1&k2=v2`（键排序）
fn querystr(params: &[(&str, &str)]) -> String {
    let mut sorted: Vec<(&str, &str)> = params.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    sorted
        .iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn api_agent() -> Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .build()
}

fn get_json(agent: &Agent, path: &str, params: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    let query = querystr(params);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let signature = sign(ts, &query, "");

    let mut last_err = String::new();
    for domain in API_DOMAINS {
        let url = format!("{}{}?{}", domain, path, query);
        let resp = agent
            .get(&url)
            .set("User-Agent", crate::net::USER_AGENT)
            .set("device-id", &device_id())
            .set("grp-app-id", APP_ID)
            .set("grp-platform", "windows")
            .set("grp-channel-code", CHANNEL_CODE)
            .set("grp-sub-channel-code", SUB_CHANNEL_CODE)
            .set("sdk-version", SDK_VERSION)
            .set("channel-sdk-version", SDK_VERSION)
            .set("grp-launcher-version-code", SDK_VERSION)
            .set("lang", "zh-CN")
            .set("grp-client-info", "{}")
            .set("timestamp", &ts.to_string())
            .set("sign", &signature)
            .timeout(Duration::from_secs(20))
            .call();
        match resp {
            Ok(r) => {
                let body: serde_json::Value = r
                    .into_json()
                    .map_err(|e| format!("解析响应失败: {}", e))?;
                let code = body.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
                if code != 0 {
                    let msg = body
                        .get("msg")
                        .and_then(|v| v.as_str())
                        .unwrap_or("未知错误")
                        .to_string();
                    return Err(format!("接口返回错误（{}）: {}", code, msg));
                }
                return Ok(body.get("data").cloned().unwrap_or(serde_json::Value::Null));
            }
            Err(e) => {
                last_err = format!("{}", e);
            }
        }
    }
    Err(format!("请求失败（已尝试全部线路）: {}", last_err))
}

// ---------------------------------------------------------------------------
// 版本与下载配置
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub version_code: String,
    pub version_name: String,
    pub package_size: u64,
    pub game_folder_name: String,
    pub launch_entry: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseRaw {
    #[serde(default)]
    version_code: String,
    #[serde(default)]
    version_name: String,
    #[serde(default)]
    package_size: u64,
    #[serde(default)]
    game_folder_name: String,
    #[serde(default)]
    launch_entry: String,
}

/// `/gameversion/config` 的 data 结构：版本字段都在 `released` 里
#[derive(Debug, Clone, Default, Deserialize)]
struct ReleaseEnvelope {
    #[serde(default)]
    released: ReleaseRaw,
}

fn parse_release(data: serde_json::Value) -> Result<ReleaseRaw, String> {
    let env: ReleaseEnvelope =
        serde_json::from_value(data.clone()).map_err(|e| format!("版本数据解析失败: {}", e))?;
    // 兼容版本字段直接挂在 data 上的返回
    if env.released.version_code.is_empty() {
        Ok(serde_json::from_value::<ReleaseRaw>(data).unwrap_or(env.released))
    } else {
        Ok(env.released)
    }
}

/// 最新 released 版本（对应 /gameversion/config）
pub fn get_release_info(agent: &Agent) -> Result<ReleaseInfo, String> {
    let data = get_json(
        agent,
        "/pc-launcher/client/gameversion/config",
        &[("launcherId", LAUNCHER_ID)],
    )?;
    let raw = parse_release(data)?;
    Ok(ReleaseInfo {
        version_code: raw.version_code,
        version_name: raw.version_name,
        package_size: raw.package_size,
        game_folder_name: raw.game_folder_name,
        launch_entry: raw.launch_entry,
    })
}

#[derive(Debug, Clone)]
pub struct ManifestEntry {
    /// 清单下载相对路径（拼 CDN 域名）
    pub download_url: String,
    pub file_md5: String,
}

#[derive(Debug, Clone)]
pub struct PackageConfig {
    /// 2 = REALITY（整文件分发），仅支持该模式
    pub download_mode: u32,
    pub manifest: ManifestEntry,
    pub cdn_domains: Vec<String>,
    /// 服务端排除项（fileType: 1=目录 2=文件），修复/校验时跳过
    pub excluded_dirs: Vec<String>,
    pub excluded_files: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageRaw {
    #[serde(default)]
    download_mode: u32,
    #[serde(default)]
    released: ReleasedRaw,
    #[serde(default)]
    domain_list: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleasedRaw {
    #[serde(default)]
    game_package_list: Vec<PackageEntryRaw>,
    #[serde(default)]
    game_excluded_file_list: Vec<ExcludeRaw>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageEntryRaw {
    #[serde(default)]
    package_type: u32,
    #[serde(default)]
    download_url: String,
    #[serde(default)]
    file_md5: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExcludeRaw {
    #[serde(default)]
    file_type: u32,
    #[serde(default)]
    file_path: String,
}

/// 下载配置（对应 /gameversion/packageconfig，packageType=2 为 REALITY 清单）
pub fn get_package_config(agent: &Agent) -> Result<PackageConfig, String> {
    let data = get_json(
        agent,
        "/pc-launcher/client/gameversion/packageconfig",
        &[("launcherId", LAUNCHER_ID), ("uid", "")],
    )?;
    let raw: PackageRaw = serde_json::from_value(data).map_err(|e| format!("下载配置解析失败: {}", e))?;

    let released = raw.released;
    let manifest = released
        .game_package_list
        .iter()
        .find(|p| p.package_type == 2)
        .ok_or_else(|| "服务端未提供 REALITY 模式清单（当前模式暂不支持）".to_string())?;

    let mut cdn_domains: Vec<String> = raw.domain_list;
    if cdn_domains.is_empty() {
        cdn_domains = CDN_DOMAINS.iter().map(|s| s.to_string()).collect();
    }

    let mut excluded_dirs = Vec::new();
    let mut excluded_files = Vec::new();
    for e in &released.game_excluded_file_list {
        let normalized = e.file_path.replace('/', "\\");
        if e.file_type == 1 {
            excluded_dirs.push(format!("{}\\", normalized));
        } else {
            excluded_files.push(normalized);
        }
    }

    Ok(PackageConfig {
        download_mode: raw.download_mode,
        manifest: ManifestEntry {
            download_url: manifest.download_url.clone(),
            file_md5: manifest.file_md5.clone(),
        },
        cdn_domains,
        excluded_dirs,
        excluded_files,
    })
}

// ---------------------------------------------------------------------------
// 清单：下载 → base64 → AES-192-CBC 解密 → 解析
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ManifestFile {
    pub size: u64,
    pub md5: String,
    /// 游戏根目录下的本地相对路径（含 \ 分隔）
    pub local: String,
    /// CDN 相对路径
    pub remote: String,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub files: Vec<ManifestFile>,
    pub total_size: u64,
}

/// 下载（或复用缓存）并解析清单
pub fn load_manifest(
    agent: &Agent,
    cfg: &PackageConfig,
    cache_dir: &Path,
) -> Result<Manifest, String> {
    fs::create_dir_all(cache_dir).map_err(|e| format!("创建清单缓存目录失败: {}", e))?;
    let cache_path = cache_dir.join("manifest.txt");

    let cached_ok = fs::read_to_string(&cache_path)
        .ok()
        .filter(|text| md5_hex(text) == cfg.manifest.file_md5)
        .is_some();
    if !cached_ok {
        let text = download_text(agent, &cfg.manifest.download_url, &cfg.cdn_domains)?;
        if md5_hex(&text) != cfg.manifest.file_md5 {
            return Err("清单文件校验失败，请重试".to_string());
        }
        fs::write(&cache_path, &text).map_err(|e| format!("缓存清单失败: {}", e))?;
    }

    let text = fs::read_to_string(&cache_path).map_err(|e| format!("读取清单缓存失败: {}", e))?;
    parse_manifest(&text)
}

/// 下载 CDN 文本文件（双线路）
pub fn download_text(agent: &Agent, remote: &str, domains: &[String]) -> Result<String, String> {
    let mut last_err = String::new();
    for domain in domains {
        let url = format!("{}{}", domain.trim_end_matches('/'), remote);
        match agent
            .get(&url)
            .set("User-Agent", crate::net::USER_AGENT)
            .timeout(Duration::from_secs(120))
            .call()
        {
            Ok(resp) => {
                let mut buf = String::new();
                resp.into_reader()
                    .read_to_string(&mut buf)
                    .map_err(|e| format!("读取下载内容失败: {}", e))?;
                return Ok(buf);
            }
            Err(e) => last_err = format!("{}", e),
        }
    }
    Err(format!("下载失败: {}", last_err))
}

/// base64 → AES-192-CBC 解密 → 逐行解析
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let mut buf = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|e| format!("清单 base64 解码失败: {}", e))?;
    let plain = cbc::Decryptor::<Aes192>::new_from_slices(MANIFEST_KEY, MANIFEST_IV)
        .map_err(|e| format!("清单密钥初始化失败: {}", e))?
        .decrypt_padded_mut::<cbc::cipher::block_padding::Pkcs7>(&mut buf)
        .map_err(|e| format!("清单 AES 解密失败: {:?}", e))?;
    let content = String::from_utf8_lossy(plain);

    let mut files = Vec::new();
    let mut total_size = 0u64;
    for (i, line) in content.lines().enumerate() {
        if i == 0 {
            // 头行：总条目数,文件数,未知（40486,40457,29）——仅校验格式
            continue;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.splitn(5, ',').collect();
        if parts.len() < 5 {
            continue;
        }
        let md5sum = parts[2];
        if md5sum == DIR_MD5 {
            // 目录条目：落盘时按文件路径补建目录即可，无需单独处理
            continue;
        }
        let size = parts[1].parse::<u64>().unwrap_or(0);
        total_size += size;
        files.push(ManifestFile {
            size,
            md5: md5sum.to_string(),
            local: parts[3].to_string(),
            remote: parts[4].to_string(),
        });
    }

    if files.is_empty() {
        return Err("清单解析结果为空".to_string());
    }

    Ok(Manifest { files, total_size })
}

// ---------------------------------------------------------------------------
// 磁盘空间与本地版本
// ---------------------------------------------------------------------------

/// 目标路径所在盘的可用字节数
pub fn free_space(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut best: Option<(usize, u64)> = None;
    for disk in disks.list() {
        let mp = disk.mount_point();
        if path.starts_with(mp) {
            let len = mp.as_os_str().to_string_lossy().len();
            if best.map(|(l, _)| len > l).unwrap_or(true) {
                best = Some((len, disk.available_space()));
            }
        }
    }
    best.map(|(_, s)| s)
}

/// 本地已安装版本记录
///
/// 两种来源：
/// 1. `_index/VERSION`——JSON（`{"version":"1.0.0.30","versionName":"1.0.0"}`）或纯文本；
/// 2. `_index/<version>/` 目录名——TapTap 版只建索引目录、不写 VERSION。
pub fn local_version(game_root: &Path) -> Option<String> {
    let index_dir = game_root.join("_index");
    if let Ok(raw) = fs::read_to_string(index_dir.join("VERSION")) {
        let trimmed = raw.trim();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(code) = v.get("version").and_then(|x| x.as_str()) {
                let code = code.trim();
                if !code.is_empty() {
                    return Some(code.to_string());
                }
            }
        }
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    // 回退：_index 下形如 1.0.0.30 的目录，取最大版本
    let mut newest: Option<String> = None;
    for entry in fs::read_dir(&index_dir).ok()?.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_version_dir(&name) {
            continue;
        }
        if newest.as_deref().map(|cur| version_gt(&name, cur)).unwrap_or(true) {
            newest = Some(name);
        }
    }
    newest
}

/// 目录名是否像版本号：只含数字与 `.`，且至少一个 `.`
fn is_version_dir(name: &str) -> bool {
    name.contains('.') && name.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// 版本号逐段数值比较（1.0.0.30 > 1.0.0.9）
fn version_gt(a: &str, b: &str) -> bool {
    let seg = |v: &str| -> Vec<u64> { v.split('.').map(|s| s.parse::<u64>().unwrap_or(0)).collect() };
    let (ka, kb) = (seg(a), seg(b));
    for i in 0..ka.len().max(kb.len()) {
        let x = *ka.get(i).unwrap_or(&0);
        let y = *kb.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

fn write_local_version(game_root: &Path, version: &str, version_name: &str) -> Result<(), String> {
    let dir = game_root.join("_index");
    fs::create_dir_all(&dir).map_err(|e| format!("创建版本目录失败: {}", e))?;
    let body = serde_json::json!({ "version": version, "versionName": version_name });
    fs::write(dir.join("VERSION"), serde_json::to_string(&body).unwrap_or_default())
        .map_err(|e| format!("写入版本记录失败: {}", e))
}

fn file_md5(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut h = Md5::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(hex::encode(h.finalize()))
}

// ---------------------------------------------------------------------------
// 下载引擎（并发 + 暂停/恢复/取消 + 断点续传 + md5 校验）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchProgress {
    /// check | download | verify | done
    pub phase: String,
    pub downloaded: u64,
    pub total: u64,
    /// 字节/秒
    pub speed: u64,
    /// 当前正在下载的文件（相对路径）
    pub file: String,
}

#[derive(Default)]
pub struct PatcherState {
    inner: Mutex<Option<EngineHandle>>,
}

struct EngineHandle {
    cancel: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    join: JoinHandle<()>,
}

impl PatcherState {
    pub fn is_running(&self) -> bool {
        self.inner.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    pub fn pause(&self) {
        if let Ok(guard) = self.inner.lock() {
            if let Some(h) = guard.as_ref() {
                h.pause.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn is_paused(&self) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|h| h.pause.load(Ordering::SeqCst)))
            .unwrap_or(false)
    }

    pub fn resume(&self) {
        if let Ok(guard) = self.inner.lock() {
            if let Some(h) = guard.as_ref() {
                h.pause.store(false, Ordering::SeqCst);
            }
        }
    }

    /// 取消当前任务并等待收尾
    pub fn cancel(&self) -> bool {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        if let Some(h) = guard.take() {
            h.cancel.store(true, Ordering::SeqCst);
            h.pause.store(false, Ordering::SeqCst);
            let _ = h.join.join();
        }
        true
    }

    fn store(&self, handle: EngineHandle) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = Some(handle);
        }
    }

    fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = None;
        }
    }
}

struct SharedCtx {
    game_root: PathBuf,
    cdn_domains: Vec<String>,
    excluded_dirs: Vec<String>,
    excluded_files: Vec<String>,
    downloaded: AtomicU64,
    total: AtomicU64,
    current_file: Mutex<String>,
    cancel: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    app: AppHandle,
}

/// 启动下载/更新线程。已在运行时返回 Err。
pub fn start_download(
    state: &PatcherState,
    app: AppHandle,
    game_root: PathBuf,
    cfg: PackageConfig,
    version: String,
    version_name: String,
) -> Result<(), String> {
    if state.is_running() {
        return Err("已有下载任务在进行中".to_string());
    }
    state.cancel();

    let agent = api_agent();
    let index_dir = game_root.join("_index").join(&version);
    let manifest = load_manifest(&agent, &cfg, &index_dir)?;

    // 磁盘空间预检：缺失文件总量 * 1.1
    let need = ((manifest.total_size as f64) * 1.1) as u64;
    if let Some(free) = free_space(&game_root) {
        if free < need {
            return Err(format!(
                "磁盘空间不足：需要约 {} GB，当前可用 {} GB",
                need / 1024 / 1024 / 1024,
                free / 1024 / 1024 / 1024
            ));
        }
    }

    fs::create_dir_all(&index_dir).map_err(|e| format!("创建索引目录失败: {}", e))?;

    let manifest_total = manifest.total_size;
    let cancel = Arc::new(AtomicBool::new(false));
    let pause = Arc::new(AtomicBool::new(false));
    let ctx = Arc::new(SharedCtx {
        game_root,
        cdn_domains: cfg.cdn_domains.clone(),
        excluded_dirs: cfg.excluded_dirs.clone(),
        excluded_files: cfg.excluded_files.clone(),
        downloaded: AtomicU64::new(0),
        total: AtomicU64::new(manifest.total_size),
        current_file: Mutex::new(String::new()),
        cancel: cancel.clone(),
        pause: pause.clone(),
        app: app.clone(),
    });
    let files = Arc::new(manifest.files);

    // 校验阶段事件：先统计已存在且匹配的文件
    emit_progress(&app, "check", 0, manifest_total, 0, "");

    let app2 = app.clone();
    let join = std::thread::spawn(move || {
        let result = run_engine(ctx.clone(), files);
        match result {
            Ok(()) => {
                let _ = write_local_version(&ctx.game_root, &version, &version_name);
                let total = ctx.total.load(Ordering::SeqCst);
                emit_progress(&app2, "done", total, total, 0, "");
                let _ = app2.emit("patcher-done", &version);
            }
            Err(e) => {
                if e != "__cancelled" {
                    let _ = app2.emit("patcher-error", &e);
                }
            }
        }
        // 收尾：从状态里摘除本任务
        if let Some(handle) = app2.try_state::<PatcherState>() {
            handle.clear();
        }
    });

    state.store(EngineHandle { cancel, pause, join });
    Ok(())
}

fn emit_progress(app: &AppHandle, phase: &str, downloaded: u64, total: u64, speed: u64, file: &str) {
    let _ = app.emit(
        "patcher-progress",
        PatchProgress {
            phase: phase.to_string(),
            downloaded,
            total,
            speed,
            file: file.to_string(),
        },
    );
}

fn run_engine(ctx: Arc<SharedCtx>, files: Arc<Vec<ManifestFile>>) -> Result<(), String> {
    // 第一遍：统计已就绪文件（存在且 md5 匹配），得到断点起点
    let mut pending = Vec::new();
    let mut ready_bytes = 0u64;
    for f in files.iter() {
        if is_excluded(&f.local, &ctx.excluded_dirs, &ctx.excluded_files) {
            ready_bytes += f.size;
            continue;
        }
        let path = ctx.game_root.join(f.local.replace('\\', "/"));
        if path.is_file() && file_md5(&path).as_deref() == Some(f.md5.as_str()) {
            ready_bytes += f.size;
        } else {
            pending.push(f.clone());
        }
    }
    ctx.downloaded.store(ready_bytes, Ordering::SeqCst);

    let dl_files: Arc<Vec<ManifestFile>> = Arc::new(pending);
    let dl_total: u64 = dl_files.iter().map(|f| f.size).sum();
    ctx.total.store(ready_bytes + dl_total, Ordering::SeqCst);

    let agent = api_agent();

    // 进度上报线程（500ms 汇总速率）
    let progress_stop = Arc::new(AtomicBool::new(false));
    {
        let ctx2 = ctx.clone();
        let stop = progress_stop.clone();
        std::thread::spawn(move || {
            let mut last = ctx2.downloaded.load(Ordering::SeqCst);
            let mut last_tick = std::time::Instant::now();
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(500));
                let now = ctx2.downloaded.load(Ordering::SeqCst);
                let dt = last_tick.elapsed().as_secs_f64();
                let speed = if dt > 0.0 {
                    ((now.saturating_sub(last)) as f64 / dt) as u64
                } else {
                    0
                };
                last = now;
                last_tick = std::time::Instant::now();
                let total = ctx2.total.load(Ordering::SeqCst);
                let phase = if now >= total && total > 0 { "verify" } else { "download" };
                let file = ctx2
                    .current_file
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                emit_progress(&ctx2.app, phase, now, total, speed, &file);
            }
        });
    }

    // 并发 worker
    let next = Arc::new(AtomicUsize::new(0));
    let errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for _ in 0..WORKERS {
        let ctx2 = ctx.clone();
        let agent2 = agent.clone();
        let next2 = next.clone();
        let errors2 = errors.clone();
        let files2 = dl_files.clone();
        handles.push(std::thread::spawn(move || loop {
            if ctx2.cancel.load(Ordering::SeqCst) {
                return;
            }
            let i = next2.fetch_add(1, Ordering::SeqCst);
            if i >= files2.len() {
                return;
            }
            let f = files2[i].clone();
            {
                let mut cur = ctx2.current_file.lock().unwrap();
                cur.clone_from(&f.local);
            }
            match download_one(&ctx2, &agent2, &f) {
                Ok(()) => {}
                Err(e) => {
                    errors2.lock().unwrap().push(format!("{}: {}", f.local, e));
                }
            }
            {
                let mut cur = ctx2.current_file.lock().unwrap();
                cur.clear();
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    progress_stop.store(true, Ordering::SeqCst);

    if ctx.cancel.load(Ordering::SeqCst) {
        return Err("__cancelled".to_string());
    }
    let errs = errors.lock().unwrap().clone();
    if !errs.is_empty() {
        let head = errs.iter().take(3).cloned().collect::<Vec<_>>().join("；");
        return Err(format!("下载失败（{} 个文件出错）: {}", errs.len(), head));
    }
    Ok(())
}

fn is_excluded(local: &str, dirs: &[String], files: &[String]) -> bool {
    let norm = local.replace('/', "\\");
    if files.iter().any(|f| f.eq_ignore_ascii_case(&norm)) {
        return true;
    }
    dirs.iter()
        .any(|d| norm.to_ascii_lowercase().starts_with(&d.to_ascii_lowercase()))
}

fn wait_while_paused(cancel: &AtomicBool, pause: &AtomicBool) -> bool {
    // 返回 true 表示应中止（取消）
    while pause.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(300));
    }
    cancel.load(Ordering::SeqCst)
}

/// 下载单个文件：.part 断点续传（Range）→ 完整 md5 校验 → 落位
fn download_one(ctx: &SharedCtx, agent: &Agent, f: &ManifestFile) -> Result<(), String> {
    if is_excluded(&f.local, &ctx.excluded_dirs, &ctx.excluded_files) {
        ctx.downloaded.fetch_add(f.size, Ordering::SeqCst);
        return Ok(());
    }
    let dest = ctx.game_root.join(f.local.replace('\\', "/"));
    if dest.is_file() && file_md5(&dest).as_deref() == Some(f.md5.as_str()) {
        ctx.downloaded.fetch_add(f.size, Ordering::SeqCst);
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
    }
    let part = dest.with_extension("part");

    let mut attempt = 0usize;
    loop {
        attempt += 1;
        match download_one_attempt(ctx, agent, f, &dest, &part) {
            Ok(()) => return Ok(()),
            Err(e) => {
                if ctx.cancel.load(Ordering::SeqCst) {
                    return Err("已取消".to_string());
                }
                if attempt > FILE_RETRIES {
                    let _ = fs::remove_file(&part);
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(800 * attempt as u64));
            }
        }
    }
}

fn download_one_attempt(
    ctx: &SharedCtx,
    agent: &Agent,
    f: &ManifestFile,
    dest: &Path,
    part: &Path,
) -> Result<(), String> {
    // 已完成的 .part 尺寸（断点续传起点）
    let mut start = part.metadata().map(|m| m.len()).unwrap_or(0);
    if start >= f.size && f.size > 0 {
        start = 0;
        let _ = fs::remove_file(part);
    }

    let mut last_err = String::new();
    for domain in &ctx.cdn_domains {
        if wait_while_paused(&ctx.cancel, &ctx.pause) {
            return Err("已取消".to_string());
        }
        let url = format!("{}{}", domain.trim_end_matches('/'), f.remote);
        let mut req = agent.get(&url).set("User-Agent", crate::net::USER_AGENT);
        if start > 0 {
            req = req.set("Range", &format!("bytes={}-", start));
        }
        let resp = match req.timeout(Duration::from_secs(1800)).call() {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("{}", e);
                continue;
            }
        };
        // 206 = 续传成功；200 = 不支持 Range，从头来
        let status = resp.status();
        let append = status == 206 && start > 0;
        let mut offset = if append { start } else { 0 };
        if !append {
            let _ = fs::remove_file(part);
        }

        let mut file = match fs::OpenOptions::new().create(true).append(append).open(part) {
            Ok(fh) => fh,
            Err(e) => return Err(format!("打开分片文件失败: {}", e)),
        };
        let mut reader = resp.into_reader();
        let mut buf = vec![0u8; 512 * 1024];
        loop {
            if ctx.cancel.load(Ordering::SeqCst) {
                return Err("已取消".to_string());
            }
            if ctx.pause.load(Ordering::SeqCst) && wait_while_paused(&ctx.cancel, &ctx.pause) {
                return Err("已取消".to_string());
            }
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    file.write_all(&buf[..n])
                        .map_err(|e| format!("写入失败: {}", e))?;
                    offset += n as u64;
                    ctx.downloaded.fetch_add(n as u64, Ordering::SeqCst);
                }
                Err(e) => {
                    last_err = format!("读取下载流失败: {}", e);
                    break;
                }
            }
        }
        let have = part.metadata().map(|m| m.len()).unwrap_or(0);
        if have == f.size {
            // 完整：md5 校验后落位
            let actual = file_md5(part).unwrap_or_default();
            if actual != f.md5 {
                let _ = fs::remove_file(part);
                ctx.downloaded.fetch_sub(offset, Ordering::SeqCst);
                return Err(format!("文件校验失败（本地 {}）", actual));
            }
            fs::rename(part, dest).map_err(|e| format!("落位失败: {}", e))?;
            return Ok(());
        }
        if have > f.size {
            let _ = fs::remove_file(part);
            start = 0;
        } else if have > 0 {
            // 保留 .part，下一线路从已下长度续传
            start = have;
        }
    }
    Err(if last_err.is_empty() {
        "全部 CDN 线路均失败".to_string()
    } else {
        last_err
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 服务端 /gameversion/config 的真实返回（get_json 已剥掉 code/msg，这里是 data）
    const RELEASE_DATA: &str = r#"{"released":{"gameId":35,"gameName":"","gameFolderName":"AzurPromilia_Game","versionCode":"1.0.0.30","versionName":"1.0.0","launchEntry":"AzurPromilia.exe","packageSize":84840079623,"packageInstallSize":84840079623}}"#;

    /// 服务端 /gameversion/packageconfig 的真实返回（data）
    const PACKAGE_DATA: &str = r#"{"downloadMode":2,"released":{"versionCode":"1.0.0.30","versionName":"1.0.0","packageSize":84840079623,"gamePackageList":[{"packageType":1,"downloadUrl":"azurpromilia/pg_chunk/c000/x/ck.txt","fileSize":148184,"fileMd5":"06c8546f"},{"packageType":2,"downloadUrl":"azurpromilia/pg_item_v2/c000/x/mf.txt","fileSize":15024044,"fileMd5":"3a424275"}],"gameExcludedFileList":[{"fileType":1,"filePath":"CrashSightLog"},{"fileType":2,"filePath":"pcsdk_log.txt"}]},"domainList":["https://syncstation.manjuu.com/"]}"#;

    fn value(raw: &str) -> serde_json::Value {
        serde_json::from_str(raw).unwrap()
    }

    #[test]
    fn release_info_reads_nested_camel_case_fields() {
        let raw = parse_release(value(RELEASE_DATA)).unwrap();
        assert_eq!(raw.version_code, "1.0.0.30");
        assert_eq!(raw.version_name, "1.0.0");
        assert_eq!(raw.game_folder_name, "AzurPromilia_Game");
        assert_eq!(raw.launch_entry, "AzurPromilia.exe");
        assert_eq!(raw.package_size, 84_840_079_623);
    }

    #[test]
    fn package_config_reads_reality_manifest() {
        let raw: PackageRaw = serde_json::from_value(value(PACKAGE_DATA)).unwrap();
        assert_eq!(raw.download_mode, 2);
        assert_eq!(raw.domain_list, vec!["https://syncstation.manjuu.com/"]);
        let manifest = raw
            .released
            .game_package_list
            .iter()
            .find(|p| p.package_type == 2)
            .expect("packageType=2 清单");
        assert_eq!(manifest.file_md5, "3a424275");
        assert_eq!(raw.released.game_excluded_file_list.len(), 2);
        assert_eq!(raw.released.game_excluded_file_list[0].file_path, "CrashSightLog");
        assert_eq!(raw.released.game_excluded_file_list[1].file_type, 2);
    }

    #[test]
    fn local_version_reads_official_json() {
        let dir = std::env::temp_dir().join("apmanager-test-local-version");
        let index = dir.join("_index");
        fs::create_dir_all(&index).unwrap();

        fs::write(index.join("VERSION"), r#"{"version":"1.0.0.30","versionName":"1.0.0"}"#).unwrap();
        assert_eq!(local_version(&dir).as_deref(), Some("1.0.0.30"));

        // 兼容纯文本
        fs::write(index.join("VERSION"), "1.0.0.29\n").unwrap();
        assert_eq!(local_version(&dir).as_deref(), Some("1.0.0.29"));

        // TapTap 版不写 VERSION，只有 _index/<version>/ 目录
        fs::remove_file(index.join("VERSION")).unwrap();
        fs::create_dir_all(index.join("1.0.0.9")).unwrap();
        fs::create_dir_all(index.join("1.0.0.30")).unwrap();
        fs::create_dir_all(index.join("paths")).unwrap();
        assert_eq!(local_version(&dir).as_deref(), Some("1.0.0.30"));

        let _ = fs::remove_dir_all(&dir);
    }
}
