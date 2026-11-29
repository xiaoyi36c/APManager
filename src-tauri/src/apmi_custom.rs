//! APMI 自定义：接管已有安装 + 读写 d3dx.ini 运行时配置
//!
//! APManager 只提供图形化外壳：运行时文件、配置项都来自 APMI 本身
//! （3DMigoto fork）。这里负责：
//!
//! - 检测工作目录里是否已有一份 APMI（本程序安装 / 手动解压 / 其他启动器部署）
//! - 原地接管或从指定目录导入运行时文件（Mods / ShaderFixes / d3dx_user.ini 一律不动）
//! - 改写 `[Hunting]` / `[Logging]` / `[Include]` 里的常用开关，写前自动备份
//!
//! 所有写操作都先校验取值范围再落盘；版本记录写在 `<数据根>\apmi.json`。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::apmi;
use crate::debug;

const INI_FILE: &str = "d3dx.ini";
/// 内置调试器（d3dx.ini [Include] 里默认被注释掉的一行）
const DEBUGGER_INCLUDE: &str = "Core\\Debugger\\Debugger.ini";
/// 保留的最近备份数量
const MAX_BACKUPS: usize = 5;
/// 接管导入的运行时条目白名单：只带这些，避免用户误选游戏目录时把游戏本体复制进来
const RUNTIME_ENTRIES: [&str; 4] = ["d3d11.dll", "d3dcompiler_47.dll", "d3dx.ini", "Core"];

/// 可自定义的 APMI 运行时配置（对应 d3dx.ini 的固定几个键）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// [Hunting] hunting：0 关闭 / 1 开启 / 2 软开关（游戏内小键盘 0 切换）
    pub hunting: u8,
    /// [Logging] debug：详细日志（警告与错误写入 d3d11_log.txt）
    pub debug_log: bool,
    /// [Logging] calls：记录全部 API 调用（日志可能膨胀到数 GB，仅排查用）
    pub log_calls: bool,
    /// [Logging] show_warnings：ini 解析警告与提示音
    pub warnings: bool,
    /// [Logging] crash：崩溃时写 minidump
    pub crash_handler: bool,
    /// [Include] include = Core\Debugger\Debugger.ini
    pub debugger: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileState {
    pub rel: String,
    pub present: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub name: String,
    pub created_at: u64,
    pub path: String,
}

/// 一次检测的结果（渲染设置页的「接管与自定义」）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub dir: String,
    /// apmanager：本程序安装且有记录；foreign：文件齐全但无记录（手动 / 其他启动器）；
    /// partial：只有部分运行时文件；none：没有运行时
    pub origin: String,
    pub installed: bool,
    /// 版本记录里的版本（接管后可为空，表示未识别）
    pub version: Option<String>,
    /// 从 Core\APMI\main.ini 里读到的版本
    pub detected_version: Option<String>,
    pub files: Vec<FileState>,
    pub mod_folders: usize,
    pub mod_files: usize,
    pub shader_fixes: usize,
    pub user_ini: bool,
    /// 游戏目录里是否还留着常驻部署（旧版 / 其他启动器）
    pub game_dir_deployed: bool,
    pub backups: Vec<BackupInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOutcome {
    pub options: Options,
    pub backup: Option<BackupInfo>,
    pub log: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptOutcome {
    pub instance: Instance,
    pub log: Vec<String>,
    pub backup: Option<BackupInfo>,
    pub copied: usize,
}

// ---------------------------------------------------------------- 检测

/// 检测工作目录里的 APMI 实例
pub fn inspect(data_dir: &Path, loader_dir: &Path, game_root: Option<&Path>) -> Instance {
    let files: Vec<FileState> = apmi::REQUIRED
        .iter()
        .map(|rel| FileState {
            rel: (*rel).to_string(),
            present: loader_dir.join(rel).is_file(),
        })
        .collect();
    let installed = files.iter().all(|file| file.present);
    let any_runtime = files.iter().any(|file| file.present)
        || loader_dir.join("Core").join("APMI").is_dir();
    let record = apmi::read_record(data_dir);

    let origin = if installed {
        if record.is_some() { "apmanager" } else { "foreign" }
    } else if any_runtime {
        "partial"
    } else {
        "none"
    };

    let mods_root = loader_dir.join("Mods");
    Instance {
        dir: loader_dir.display().to_string(),
        origin: origin.to_string(),
        installed,
        version: record
            .as_ref()
            .map(|r| r.version.clone())
            .filter(|v| !v.is_empty()),
        detected_version: detect_version(loader_dir),
        files,
        mod_folders: count_children(&mods_root),
        mod_files: count_files(&mods_root, Some("ini")),
        shader_fixes: count_files(&loader_dir.join("ShaderFixes"), None),
        user_ini: loader_dir.join("d3dx_user.ini").is_file(),
        game_dir_deployed: game_root.map(game_dir_deployed).unwrap_or(false),
        backups: backups(data_dir),
    }
}

fn game_dir_deployed(root: &Path) -> bool {
    ["d3d11.dll", "d3dx.ini"]
        .iter()
        .any(|file| root.join(file).is_file())
        || root.join("Core").join("APMI").is_dir()
}

fn count_children(dir: &Path) -> usize {
    fs::read_dir(dir)
        .map(|entries| entries.flatten().count())
        .unwrap_or(0)
}

/// 递归统计文件数；`ext` 给定时只统计该扩展名（不区分大小写，跳过 desktop.ini）
fn count_files(dir: &Path, ext: Option<&str>) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total += count_files(&path, ext);
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        match ext {
            Some(want) => {
                let lower = name.to_lowercase();
                if lower != "desktop.ini" && lower.ends_with(&format!(".{}", want)) {
                    total += 1;
                }
            }
            None => total += 1,
        }
    }
    total
}

/// 从 main.ini 识别版本：
/// 优先 `ResourceVersionNotification` 的 `"APMI 1.5.0 (...)"`，其次 `global $version = 1.50`
pub fn detect_version(loader_dir: &Path) -> Option<String> {
    let main = fs::read_to_string(loader_dir.join("Core").join("APMI").join("main.ini")).ok()?;

    for line in main.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("data") {
            continue;
        }
        let Some((_, value)) = trimmed.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        let Some(index) = value.find("APMI ") else {
            continue;
        };
        let version = value[index + 5..]
            .split([' ', '(', ')'])
            .next()
            .unwrap_or("")
            .trim();
        if !version.is_empty() {
            return Some(version.to_string());
        }
    }

    main.lines().find_map(|line| {
        let trimmed = line.trim();
        if !trimmed.starts_with("global $version") {
            return None;
        }
        let (_, value) = trimmed.split_once('=')?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// 按时间倒序列出备份目录
pub fn backups(data_dir: &Path) -> Vec<BackupInfo> {
    let root = data_dir.join("backup");
    let mut list: Vec<BackupInfo> = fs::read_dir(&root)
        .map(|entries| entries.flatten())
        .into_iter()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let created_at = name
                .split('-')
                .next()
                .and_then(|stamp| stamp.parse::<u64>().ok())
                .unwrap_or(0);
            BackupInfo {
                name,
                created_at,
                path: entry.path().display().to_string(),
            }
        })
        .collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.name.cmp(&a.name)));
    list
}

// ---------------------------------------------------------------- 配置读写

/// 读取 d3dx.ini 里的自定义配置项
pub fn read_options(loader_dir: &Path) -> Result<Options, String> {
    let raw = read_ini(loader_dir)?;
    Ok(parse_options(&raw))
}

/// 校验后写入配置项；返回新配置、备份信息与变更说明
pub fn write_options(
    data_dir: &Path,
    loader_dir: &Path,
    next: &Options,
) -> Result<ApplyOutcome, String> {
    validate(next)?;
    let raw = read_ini(loader_dir)?;
    let previous = parse_options(&raw);
    if previous == *next {
        return Ok(ApplyOutcome {
            options: previous,
            backup: None,
            log: vec!["配置未变化，未写入 d3dx.ini".to_string()],
        });
    }

    let mut updated = raw.clone();
    updated = debug::set_ini_value(&updated, "Hunting", "hunting", &next.hunting.to_string());
    updated = debug::set_ini_value(&updated, "Logging", "debug", flag(next.debug_log));
    updated = debug::set_ini_value(&updated, "Logging", "calls", flag(next.log_calls));
    updated = debug::set_ini_value(
        &updated,
        "Logging",
        "show_warnings",
        flag(next.warnings),
    );
    updated = debug::set_ini_value(&updated, "Logging", "crash", flag(next.crash_handler));
    updated = set_debugger_include(&updated, next.debugger);

    let backup = backup_ini(data_dir, loader_dir, "options")?;
    fs::write(loader_dir.join(INI_FILE), &updated)
        .map_err(|e| format!("写入 d3dx.ini 失败: {}", e))?;

    let mut log = describe(&previous, next);
    if let Some(info) = &backup {
        log.push(format!("已备份原 d3dx.ini 到 {}", info.path));
    }
    log.push("部分开关需在游戏内按 F10 重载，或重启游戏后生效".to_string());
    Ok(ApplyOutcome {
        options: next.clone(),
        backup,
        log,
    })
}

fn validate(next: &Options) -> Result<(), String> {
    if next.hunting > 2 {
        return Err(format!(
            "狩猎模式只能是 0（关闭）/ 1（开启）/ 2（软开关），收到 {}",
            next.hunting
        ));
    }
    Ok(())
}

fn read_ini(loader_dir: &Path) -> Result<String, String> {
    let path = loader_dir.join(INI_FILE);
    fs::read_to_string(&path).map_err(|_| {
        format!(
            "未找到 {}，请先安装或接管 APMI 运行时",
            path.display()
        )
    })
}

fn parse_options(raw: &str) -> Options {
    Options {
        hunting: debug::current_value(raw, "Hunting", "hunting")
            .and_then(|value| value.trim().parse::<u8>().ok())
            .map(|value| value.min(2))
            .unwrap_or(0),
        debug_log: debug::value_enabled(raw, "Logging", "debug"),
        log_calls: debug::value_enabled(raw, "Logging", "calls"),
        warnings: debug::value_enabled(raw, "Logging", "show_warnings"),
        crash_handler: debug::value_enabled(raw, "Logging", "crash"),
        debugger: debugger_enabled(raw),
    }
}

fn flag(enabled: bool) -> &'static str {
    if enabled {
        "1"
    } else {
        "0"
    }
}

fn hunting_label(value: u8) -> &'static str {
    match value {
        1 => "开启",
        2 => "软开关",
        _ => "关闭",
    }
}

fn describe(previous: &Options, next: &Options) -> Vec<String> {
    let mut log: Vec<String> = Vec::new();
    if previous.hunting != next.hunting {
        log.push(format!(
            "狩猎模式：{} → {}",
            hunting_label(previous.hunting),
            hunting_label(next.hunting)
        ));
    }
    for (label, before, after) in [
        ("详细日志", previous.debug_log, next.debug_log),
        ("API 调用日志", previous.log_calls, next.log_calls),
        ("ini 警告", previous.warnings, next.warnings),
        ("崩溃转储", previous.crash_handler, next.crash_handler),
        ("内置调试器", previous.debugger, next.debugger),
    ] {
        if before != after {
            log.push(format!("{}：{} → {}", label, on_off(before), on_off(after)));
        }
    }
    log
}

fn on_off(value: bool) -> &'static str {
    if value {
        "开"
    } else {
        "关"
    }
}

// ---------------------------------------------------------------- 内置调试器

fn normalize_path(value: &str) -> String {
    value.replace('/', "\\").to_lowercase()
}

fn matches_debugger_include(line: &str) -> bool {
    let Some((key, value)) = line.split_once('=') else {
        return false;
    };
    key.trim().eq_ignore_ascii_case("include")
        && normalize_path(value.trim()) == normalize_path(DEBUGGER_INCLUDE)
}

fn debugger_enabled(raw: &str) -> bool {
    raw.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed.starts_with(';') || trimmed.starts_with('#') {
            return false;
        }
        matches_debugger_include(trimmed)
    })
}

fn set_debugger_include(raw: &str, enabled: bool) -> String {
    if !enabled && !debugger_enabled(raw) {
        return raw.to_string();
    }
    let header = "[Include]";
    let line_for = |on: bool| {
        if on {
            format!("include = {}", DEBUGGER_INCLUDE)
        } else {
            format!(";include = {}", DEBUGGER_INCLUDE)
        }
    };

    let mut out: Vec<String> = Vec::new();
    let mut in_section = false;
    let mut done = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            // 目标节结束仍没找到：开启时补到节尾
            if in_section && !done && enabled {
                out.push(line_for(true));
                done = true;
            }
            in_section = trimmed.eq_ignore_ascii_case(header);
            out.push(line.to_string());
            continue;
        }
        if in_section && !done {
            let uncommented = trimmed.trim_start_matches([';', '#']).trim();
            if matches_debugger_include(uncommented) {
                out.push(line_for(enabled));
                done = true;
                continue;
            }
        }
        out.push(line.to_string());
    }

    if in_section && !done && enabled {
        out.push(line_for(true));
        done = true;
    }
    if !done && enabled {
        out.push(String::new());
        out.push(header.to_string());
        out.push(line_for(true));
    }

    let mut result = out.join("\r\n");
    if raw.ends_with('\n') {
        result.push('\n');
    }
    result
}

// ---------------------------------------------------------------- 接管 / 导入

/// 接管已有的 APMI：
/// - `source` 为空：工作目录里的运行时文件本来就是齐全的，只补版本记录
/// - `source` 指定：把该目录的运行时（白名单）复制进来，Mods / ShaderFixes / d3dx_user.ini 保留
pub fn adopt(
    data_dir: &Path,
    loader_dir: &Path,
    source: Option<&Path>,
    game_root: Option<&Path>,
) -> Result<AdoptOutcome, String> {
    let mut log: Vec<String> = Vec::new();
    let mut backup: Option<BackupInfo> = None;
    let mut copied = 0usize;

    match source {
        Some(src) => {
            if !src.is_dir() {
                return Err(format!("{} 不是有效目录", src.display()));
            }
            if same_dir(src, loader_dir) {
                return Err("所选目录就是当前工作目录，无需导入".to_string());
            }
            let missing = missing_required(src);
            if !missing.is_empty() {
                return Err(format!(
                    "所选目录不是可用的 APMI 运行时，缺少：{}",
                    missing.join("、")
                ));
            }
            if loader_dir.join(INI_FILE).is_file() {
                backup = backup_ini(data_dir, loader_dir, "adopt")?;
                if let Some(info) = &backup {
                    log.push(format!("已备份现有 d3dx.ini 到 {}", info.path));
                }
            }
            copied = copy_runtime(src, loader_dir)?;
            log.push(format!(
                "已从 {} 导入 {} 个运行时文件（Mods / ShaderFixes / d3dx_user.ini 未改动）",
                src.display(),
                copied
            ));
            log.push(
                "如需把源目录里的 Mods 一并搬过来，接着点「准备运行环境」即可（只补缺失文件）"
                    .to_string(),
            );
        }
        None => {
            let missing = missing_required(loader_dir);
            if !missing.is_empty() {
                return Err(format!(
                    "当前工作目录没有可接管的运行时（缺少：{}），请改用「从目录导入」",
                    missing.join("、")
                ));
            }
            log.push("已接管工作目录里现有的 APMI 运行时文件".to_string());
        }
    }

    let version = detect_version(loader_dir).unwrap_or_default();
    let source_tag = match source {
        Some(path) => format!("adopt:{}", path.display()),
        None => format!("adopt:{}", loader_dir.display()),
    };
    apmi::write_record_raw(data_dir, &version, &source_tag)?;
    for sub in ["Mods", "ShaderFixes"] {
        let _ = fs::create_dir_all(loader_dir.join(sub));
    }
    log.push(if version.is_empty() {
        "未能识别 APMI 版本，已记为自定义安装（「检查更新」会提示可更新）".to_string()
    } else {
        format!("已记录 APMI 版本 {}", version)
    });

    Ok(AdoptOutcome {
        instance: inspect(data_dir, loader_dir, game_root),
        log,
        backup,
        copied,
    })
}

fn missing_required(dir: &Path) -> Vec<&'static str> {
    apmi::REQUIRED
        .iter()
        .copied()
        .filter(|rel| !dir.join(rel).is_file())
        .collect()
}

fn same_dir(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => left == right,
    }
}

/// 只复制白名单里的运行时条目（不会带进游戏本体等无关文件）
fn copy_runtime(src: &Path, dst: &Path) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建运行时目录失败: {}", e))?;
    let mut count = 0usize;
    for name in RUNTIME_ENTRIES {
        let from = src.join(name);
        if !from.exists() {
            continue;
        }
        let to = dst.join(name);
        if from.is_dir() {
            count += copy_tree(&from, &to)?;
        } else {
            // fs::copy 会直接覆盖目标文件，避免「先删后拷」留下半截状态
            fs::copy(&from, &to)
                .map_err(|e| format!("写入 {} 失败: {}", to.display(), e))?;
            count += 1;
        }
    }
    Ok(count)
}

fn copy_tree(src: &Path, dst: &Path) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建 {} 失败: {}", dst.display(), e))?;
    let mut count = 0usize;
    for entry in fs::read_dir(src)
        .map_err(|e| format!("读取 {} 失败: {}", src.display(), e))?
        .flatten()
    {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            count += copy_tree(&from, &to)?;
        } else {
            fs::copy(&from, &to)
                .map_err(|e| format!("写入 {} 失败: {}", to.display(), e))?;
            count += 1;
        }
    }
    Ok(count)
}

// ---------------------------------------------------------------- 备份

/// 备份当前 d3dx.ini；文件不存在时返回 None
pub(crate) fn backup_ini(
    data_dir: &Path,
    loader_dir: &Path,
    label: &str,
) -> Result<Option<BackupInfo>, String> {
    let ini = loader_dir.join(INI_FILE);
    if !ini.is_file() {
        return Ok(None);
    }
    let raw = fs::read(&ini).map_err(|e| format!("读取 d3dx.ini 失败: {}", e))?;
    let root = data_dir.join("backup");
    fs::create_dir_all(&root).map_err(|e| format!("创建备份目录失败: {}", e))?;

    let created_at = now_secs();
    let dir = unique_dir(&root, &format!("{}-{}", created_at, label));
    fs::create_dir_all(&dir).map_err(|e| format!("创建备份目录失败: {}", e))?;
    fs::write(dir.join(INI_FILE), &raw).map_err(|e| format!("写入备份失败: {}", e))?;

    let info = BackupInfo {
        name: dir
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default(),
        created_at,
        path: dir.display().to_string(),
    };
    prune_backups(&root);
    Ok(Some(info))
}

fn unique_dir(root: &Path, base: &str) -> PathBuf {
    let mut candidate = root.join(base);
    let mut index = 2;
    while candidate.exists() {
        candidate = root.join(format!("{}-{}", base, index));
        index += 1;
    }
    candidate
}

/// 只保留最近 MAX_BACKUPS 份，避免备份目录无限增长
fn prune_backups(root: &Path) {
    let mut dirs: Vec<PathBuf> = fs::read_dir(root)
        .map(|entries| entries.flatten())
        .into_iter()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    if dirs.len() <= MAX_BACKUPS {
        return;
    }
    dirs.sort();
    let remove = dirs.len() - MAX_BACKUPS;
    for path in dirs.into_iter().take(remove) {
        let _ = fs::remove_dir_all(path);
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, data: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, data).unwrap();
    }

    fn temp_root(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "apmanager-apmi-custom-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        base
    }

    const SAMPLE_INI: &str = "; sample\r\n[Include]\r\ninclude = Core\\APMI\\main.ini\r\n;include = Core\\Debugger\\Debugger.ini\r\ninclude_recursive = Mods\r\n\r\n[Hunting]\r\nhunting = 2\r\n\r\n[Logging]\r\ncalls = 0\r\ndebug = 0\r\nshow_warnings = 1\r\ncrash = 0\r\n";

    #[test]
    fn options_roundtrip_and_backup() {
        let root = temp_root("options");
        let data = root.join("data");
        let loader = root.join("Loader");
        write(&loader.join(INI_FILE), SAMPLE_INI.as_bytes());

        let current = read_options(&loader).unwrap();
        assert_eq!(current.hunting, 2);
        assert!(current.warnings);
        assert!(!current.debug_log);
        assert!(!current.debugger);

        let next = Options {
            hunting: 0,
            debug_log: true,
            log_calls: false,
            warnings: true,
            crash_handler: true,
            debugger: true,
        };
        let outcome = write_options(&data, &loader, &next).unwrap();
        assert!(outcome.backup.is_some());
        assert_eq!(read_options(&loader).unwrap(), next);

        let raw = fs::read_to_string(loader.join(INI_FILE)).unwrap();
        assert!(raw.contains("hunting = 0"));
        assert!(raw.contains("\r\ninclude = Core\\Debugger\\Debugger.ini"));
        assert!(!raw.contains(";include = Core\\Debugger\\Debugger.ini"));

        // 备份保留的是写之前的原文
        let backup = outcome.backup.unwrap();
        assert_eq!(
            fs::read_to_string(Path::new(&backup.path).join(INI_FILE)).unwrap(),
            SAMPLE_INI
        );

        // 关闭调试器：把这一行重新注释掉
        let off = Options {
            debugger: false,
            ..next
        };
        write_options(&data, &loader, &off).unwrap();
        let raw = fs::read_to_string(loader.join(INI_FILE)).unwrap();
        assert!(raw.contains(";include = Core\\Debugger\\Debugger.ini"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_hunting_is_rejected_without_writing() {
        let root = temp_root("invalid");
        let data = root.join("data");
        let loader = root.join("Loader");
        write(&loader.join(INI_FILE), SAMPLE_INI.as_bytes());

        let next = Options {
            hunting: 3,
            debug_log: false,
            log_calls: false,
            warnings: true,
            crash_handler: false,
            debugger: false,
        };
        assert!(write_options(&data, &loader, &next).is_err());
        assert_eq!(
            fs::read_to_string(loader.join(INI_FILE)).unwrap(),
            SAMPLE_INI
        );
        assert!(backups(&data).is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn adopt_from_directory_keeps_user_data() {
        let root = temp_root("adopt");
        let data = root.join("data");
        let loader = root.join("Loader");
        let source = root.join("已有APMI");

        // 工作目录里的用户数据
        write(&loader.join("Mods").join("佩佩").join("model.ini"), b"user");
        write(&loader.join("d3dx_user.ini"), b"user-ini");
        write(&loader.join(INI_FILE), b"old-ini");

        // 源目录：运行时 + 一个不该被复制的大文件
        write(&source.join("d3d11.dll"), b"dll");
        write(&source.join("d3dcompiler_47.dll"), b"dll2");
        write(&source.join(INI_FILE), b"new-ini");
        write(
            &source.join("Core").join("APMI").join("main.ini"),
            b"data = \"APMI 1.5.0 (PRESS F12 TO SHOW GUIDE)\"\r\nglobal $version = 1.50\r\n",
        );
        write(&source.join("AzurPromilia.exe"), b"game-binary");

        let outcome = adopt(&data, &loader, Some(&source), None).unwrap();
        assert_eq!(outcome.copied, 4);
        assert!(outcome.instance.installed);
        assert_eq!(outcome.instance.origin, "apmanager");
        assert_eq!(outcome.instance.version.as_deref(), Some("1.5.0"));
        assert_eq!(
            fs::read(loader.join("Mods").join("佩佩").join("model.ini")).unwrap(),
            b"user"
        );
        assert_eq!(fs::read(loader.join("d3dx_user.ini")).unwrap(), b"user-ini");
        assert_eq!(fs::read(loader.join(INI_FILE)).unwrap(), b"new-ini");
        assert!(!loader.join("AzurPromilia.exe").exists());

        let backup = outcome.backup.unwrap();
        assert_eq!(
            fs::read(Path::new(&backup.path).join(INI_FILE)).unwrap(),
            b"old-ini"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn adopt_in_place_requires_complete_runtime() {
        let root = temp_root("inplace");
        let data = root.join("data");
        let loader = root.join("Loader");
        write(&loader.join("d3dx.ini"), b"ini");

        assert!(adopt(&data, &loader, None, None).is_err());
        assert!(apmi::read_record(&data).is_none());

        for file in apmi::REQUIRED {
            write(&loader.join(file), b"x");
        }
        let outcome = adopt(&data, &loader, None, None).unwrap();
        assert!(outcome.instance.installed);
        assert_eq!(outcome.instance.origin, "apmanager");
        // main.ini 里没有版本信息：记为空版本，检查更新会提示可更新
        assert!(apmi::read_record(&data).unwrap().version.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_version_falls_back_to_constant() {
        let root = temp_root("version");
        let loader = root.join("Loader");
        write(
            &loader.join("Core").join("APMI").join("main.ini"),
            b"global $version = 1.50\n",
        );
        assert_eq!(detect_version(&loader).as_deref(), Some("1.50"));
        let _ = fs::remove_dir_all(&root);
    }
}
