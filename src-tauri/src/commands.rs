use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::AppHandle;

use crate::apmi;
use crate::apmi_custom;
use crate::config;
use crate::debug;
use crate::game;
use crate::hotkeys;
use crate::inject;
use crate::injector;
use crate::install;
use crate::keys;
use crate::loader;
use crate::modmeta;
use crate::mods;
use crate::patcher;
use crate::paths;
use crate::previews;
use crate::spawn;

pub type CmdResult<T> = Result<T, String>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub game_exe: String,
    /// APMI 运行时是否已就绪（安装包不再随附，由用户在软件内下载）
    pub apmi_ready: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub game_path: Option<String>,
    pub installed: bool,
    /// 加载器当前是否已注入游戏目录
    pub injected: bool,
    /// 3DMigoto 是否已真正加载进游戏进程（注入成功）
    pub mod_loaded: bool,
    /// 游戏目录里是否残留旧版常驻部署的加载器文件
    pub legacy_resident: bool,
    pub game_running: bool,
    pub installed_at: Option<u64>,
    pub apmanager_version: Option<String>,
    /// 当前生效的加载器版本（无网络查询，直接读安装记录 / 配置）
    pub loader_version: String,
}

#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        game_exe: game::GAME_EXE.to_string(),
        apmi_ready: apmi::status(&app).installed,
    }
}

#[tauri::command]
pub fn get_status(app: AppHandle) -> Status {
    let cfg = config::load(&app);
    let game_path = cfg.game_path.filter(|p| !p.is_empty());
    let root = PathBuf::from(game_path.clone().unwrap_or_default());
    let manifest = install::read_manifest(&app);

    // 注入状态来自注入器：只有「游戏在跑 + 注入成功」才算已注入
    let injected = inject::is_active();
    let game_running = game::is_game_running();
    Status {
        installed: install::is_installed(&app, &root),
        injected,
        // 只有游戏在跑时才枚举进程模块，避免空转
        mod_loaded: injected
            && game_running
            && game::is_loader_loaded(&paths::loader_dir(&app).join(inject::LOADER_DLL)),
        legacy_resident: !injected && inject::has_resident_files(&root),
        game_running,
        installed_at: manifest.as_ref().map(|m| m.installed_at),
        apmanager_version: manifest.map(|m| m.apmanager_version),
        loader_version: crate::loader::installed_version(&app),
        game_path,
    }
}

/// 自动定位全部游戏安装（多平台：TapTap 渠道版 / 官网直装版，含归属渠道；
/// 当前渠道的安装排最前，供「自动检测」优先选中）
#[tauri::command]
pub fn detect_games(app: AppHandle) -> Vec<serde_json::Value> {
    let cfg = config::load(&app);
    let current_channel = config::channel(&app);
    let mut installs = game::find_game_installs(cfg.game_path.as_deref());
    installs.sort_by_key(|install| install.channel_id != current_channel.id);
    installs
        .into_iter()
        .map(|install| {
            serde_json::json!({
                "path": install.root.to_string_lossy(),
                "channel": install.channel_id,
            })
        })
        .collect()
}

/// 弹出系统文件夹选择框
#[tauri::command]
pub fn pick_game_folder(app: AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;

    let mut dialog = app.dialog().file();
    if let Some(dir) = start.filter(|s| !s.is_empty()) {
        dialog = dialog.set_directory(dir);
    }

    dialog
        .blocking_pick_folder()
        .and_then(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

/// 校验目录是否为合法游戏根目录
#[tauri::command]
pub fn validate_game_root(game_root: String) -> bool {
    game::is_valid_root(Path::new(&game_root))
}

#[tauri::command]
pub fn save_game_path(app: AppHandle, path: String) -> CmdResult<()> {
    config::save_game_path(&app, &path)
}

/// 当前自定义背景图路径
#[tauri::command]
pub fn get_wallpaper(app: AppHandle) -> Option<String> {
    config::load(&app)
        .wallpaper_path
        .filter(|p| !p.is_empty())
        .filter(|p| std::path::Path::new(p).is_file())
}

#[tauri::command]
pub fn set_wallpaper(app: AppHandle, path: Option<String>) -> CmdResult<()> {
    config::set_wallpaper(&app, path)
}

/// 界面设置（主题 + 字号 + 自动更新 + 开发者模式）
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSettings {
    pub theme: String,
    pub font_size: u8,
    pub auto_update: bool,
    pub developer: bool,
}

#[tauri::command]
pub fn get_ui_settings(app: AppHandle) -> UiSettings {
    let cfg = config::load(&app);
    UiSettings {
        theme: cfg.theme.unwrap_or_else(|| "dark".to_string()),
        font_size: cfg.font_size.unwrap_or(14),
        auto_update: cfg.auto_update.unwrap_or(false),
        developer: cfg.developer_mode.unwrap_or(false),
    }
}

#[tauri::command]
pub fn set_ui_settings(
    app: AppHandle,
    theme: String,
    font_size: u8,
    auto_update: bool,
    developer: bool,
) -> CmdResult<()> {
    config::set_ui_settings(&app, &theme, font_size, auto_update, developer)
}

/// 检查 3DMigoto 更新
#[tauri::command]
pub fn check_loader_update(app: AppHandle) -> CmdResult<loader::UpdateInfo> {
    loader::check(&app)
}

/// 在线更新 3DMigoto 加载器
#[tauri::command]
pub fn update_loader(app: AppHandle) -> CmdResult<Vec<String>> {
    loader::update(&app)
}

/// APMI 运行时安装状态（版本 / 缺失文件 / 目录）
#[tauri::command]
pub fn apmi_status(app: AppHandle) -> apmi::ApmiStatus {
    apmi::status(&app)
}

/// 下载并安装最新 APMI 运行时
///
/// 下载是阻塞操作，放到阻塞线程池执行，避免占住主线程导致界面卡住。
#[tauri::command]
pub async fn apmi_install(app: AppHandle) -> CmdResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || apmi::install(&app))
        .await
        .map_err(|e| format!("下载任务异常: {}", e))?
}

/// APMI 运行时检测：APMI 目录里是否已有实例、版本、用户数据量
#[tauri::command]
pub fn apmi_inspect(app: AppHandle) -> apmi_custom::Instance {
    let game_root = config::load(&app).game_path.map(PathBuf::from);
    apmi_custom::inspect(
        &paths::config_dir(&app),
        &paths::apmi_dir(),
        game_root.as_deref(),
    )
}

/// 读取 d3dx.ini 里的可自定义开关
#[tauri::command]
pub fn apmi_read_options() -> CmdResult<apmi_custom::Options> {
    apmi_custom::read_options(&paths::apmi_dir())
}

/// 写入自定义开关（写前自动备份 d3dx.ini）
#[tauri::command]
pub fn apmi_write_options(
    app: AppHandle,
    options: apmi_custom::Options,
) -> CmdResult<apmi_custom::ApplyOutcome> {
    apmi_custom::write_options(&paths::config_dir(&app), &paths::apmi_dir(), &options)
}

/// 接管已有 APMI：source 为空时接管当前 APMI 目录现有文件，否则从该目录导入运行时
#[tauri::command]
pub fn apmi_adopt(app: AppHandle, source: Option<String>) -> CmdResult<apmi_custom::AdoptOutcome> {
    if game::is_game_running() {
        return Err("游戏正在运行，运行时文件被占用；请先退出游戏再接管 / 导入".to_string());
    }
    let game_root = config::load(&app).game_path.map(PathBuf::from);
    let source = source.map(PathBuf::from);
    apmi_custom::adopt(
        &paths::config_dir(&app),
        &paths::apmi_dir(),
        source.as_deref(),
        game_root.as_deref(),
    )
}

/// 选择 APMI 目录（用于接管已有安装，或指定运行时的安装位置）
#[tauri::command]
pub fn pick_apmi_dir(app: AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;

    let mut dialog = app.dialog().file();
    if let Some(dir) = start.filter(|s| !s.is_empty()) {
        dialog = dialog.set_directory(dir);
    }
    dialog
        .blocking_pick_folder()
        .and_then(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

/// 切换 APMI 运行时目录（空串 = 恢复默认 `<数据根>\APMI`）
///
/// 指向已安装的 APMI 目录（含 d3dx.ini / Core\APMI）时原地接管并登记版本；
/// 指向空目录时后续把运行时下载到那里。Mods / ShaderFixes 骨架会一并补齐。
#[tauri::command]
pub fn set_apmi_dir(app: AppHandle, path: String) -> CmdResult<Vec<String>> {
    if game::is_game_running() {
        return Err("游戏正在运行，APMI 目录被占用；请先退出游戏再切换".to_string());
    }

    let requested = path.trim();
    let chosen = if requested.is_empty() {
        None
    } else {
        Some(requested)
    };
    let dir = paths::switch_apmi_dir(&app, chosen)?;
    config::set_apmi_dir(&app, chosen)?;

    let data_dir = paths::config_dir(&app);
    let mut log = vec![format!("APMI 目录已切换到 {}", dir.display())];
    match apmi_custom::detect_version(&dir) {
        Some(version) => {
            let _ = apmi::write_record_raw(&data_dir, &version, &format!("dir:{}", dir.display()));
            let _ = config::set_loader_version(&app, &version);
            log.push(format!("已识别本机 APMI 运行时 {}", version));
        }
        None => apmi::clear_record(&data_dir),
    }
    log.extend(apmi::ensure_workspace());
    Ok(log)
}

/// 列出各角色已保存的预览图（folder → 本地绝对路径）
#[tauri::command]
pub fn list_character_previews(game_root: String) -> Vec<previews::Preview> {
    let root = mods::mods_dir(Path::new(&game_root));
    let folders = mods::list_folders(Path::new(&game_root));
    previews::list(&root, &folders)
}

/// 3DMigoto 调试开关当前状态（读 d3dx.ini）
#[tauri::command]
pub fn get_debug_state(game_root: String) -> CmdResult<debug::DebugState> {
    debug::read_state(Path::new(&game_root))
}

/// 显隐调试悬浮窗
///
/// 必须为 async：同步命令运行在主线程，若在主线程里同步 build() 新窗口，
/// 会等待事件循环处理创建请求而事件循环正被本命令阻塞 → 整个应用死锁。
/// 因此把窗口创建放到后台线程，由其转发回主线程完成。
#[tauri::command]
pub async fn toggle_overlay(app: AppHandle) -> CmdResult<bool> {
    tauri::async_runtime::spawn_blocking(move || crate::overlay::toggle(&app))
        .await
        .map_err(|e| format!("悬浮窗任务失败: {}", e))?
}

/// 读取 3DMigoto 日志尾部（d3d11_log.txt 末尾若干行）
#[tauri::command]
pub fn read_loader_log(game_root: String, lines: Option<usize>) -> CmdResult<Vec<String>> {
    let _ = &game_root;
    let path = paths::apmi_dir().join("d3d11_log.txt");
    let take = lines.unwrap_or(40).min(400);

    // 只 seek 读取文件尾部 64KB：开启 calls 日志时文件每秒膨胀数 MB，
    // 整文件读入会拖死悬浮窗（未响应）。seek 读与文件总体积无关。
    const TAIL: u64 = 64 * 1024;
    let mut file = std::fs::File::open(&path)
        .map_err(|_| "未找到 d3d11_log.txt（需开启详细日志并在游戏内产生输出）".to_string())?;
    let len = file
        .metadata()
        .map_err(|e| format!("读取日志信息失败: {}", e))?
        .len();
    let start = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start))
        .map_err(|e| format!("读取日志失败: {}", e))?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    file.read_to_end(&mut buf)
        .map_err(|e| format!("读取日志失败: {}", e))?;

    let tail = String::from_utf8_lossy(&buf);
    let mut out: Vec<String> = tail
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.to_string())
        .collect();
    // 从中间起读时首行大概率是半行，丢弃
    if start > 0 && !out.is_empty() {
        out.remove(0);
    }
    if out.len() > take {
        out = out.split_off(out.len() - take);
    }
    Ok(out)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DumpFile {
    pub name: String,
    pub size: u64,
    pub modified: Option<u64>,
    pub note: Option<String>,
}

fn notes_path(_game_root: &Path) -> std::path::PathBuf {
    paths::apmi_dir().join("ShaderFixes").join("_apmanager_notes.json")
}

fn load_notes(game_root: &Path) -> std::collections::HashMap<String, String> {
    fs::read_to_string(notes_path(game_root))
        .ok()
        .and_then(|raw| serde_json::from_str::<std::collections::HashMap<String, String>>(&raw).ok())
        .unwrap_or_default()
}

/// 列出 ShaderFixes 下 3DMigoto 抓取的 dump 文件（shader .txt / 贴图 .dds）
#[tauri::command]
pub fn list_dumps(game_root: String) -> CmdResult<Vec<DumpFile>> {
    let root = Path::new(&game_root);
    let dir = paths::apmi_dir().join("ShaderFixes");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let notes = load_notes(root);
    let mut out: Vec<DumpFile> = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| format!("读取 ShaderFixes 失败: {}", e))?.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "_apmanager_notes.json" || name == "example.hlsl" {
            continue;
        }
        let lower = name.to_lowercase();
        if !(lower.ends_with(".txt") || lower.ends_with(".dds")) {
            continue;
        }
        let meta = entry.metadata().ok();
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        out.push(DumpFile {
            name: name.clone(),
            size: meta.map(|m| m.len()).unwrap_or(0),
            modified,
            note: notes.get(&name).cloned(),
        });
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// 为 dump 文件添加备注（模型命名），并按备注在 ShaderFixes 下创建归档文件夹
#[tauri::command]
pub fn save_model_note(game_root: String, file: String, note: String) -> CmdResult<Vec<DumpFile>> {
    let root = Path::new(&game_root);
    let note = note.trim().to_string();
    if note.is_empty() {
        return Err("备注不能为空".to_string());
    }
    if note.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("备注不能包含 \\ / : * ? \" < > | 等字符".to_string());
    }

    let mut notes = load_notes(root);
    notes.insert(file.clone(), note.clone());
    let raw = serde_json::to_string_pretty(&notes).map_err(|e| format!("序列化备注失败: {}", e))?;
    fs::create_dir_all(paths::apmi_dir().join("ShaderFixes"))
        .map_err(|e| format!("创建 ShaderFixes 失败: {}", e))?;
    fs::write(notes_path(root), raw).map_err(|e| format!("写入备注失败: {}", e))?;

    // 按备注创建归档文件夹
    fs::create_dir_all(paths::apmi_dir().join("ShaderFixes").join(&note))
        .map_err(|e| format!("创建文件夹失败: {}", e))?;

    list_dumps(game_root)
}

/// 切换 3DMigoto 调试开关（hunting | logging）
#[tauri::command]
pub fn set_debug_option(
    game_root: String,
    option: String,
    enabled: bool,
) -> CmdResult<debug::DebugState> {
    debug::set_option(Path::new(&game_root), &option, enabled)
}

/// 向游戏发送一次按键（没有小键盘时的替代方案）
///
/// 内部含进程枚举与短暂等待，放到阻塞线程执行，避免卡住 UI 线程。
#[tauri::command]
pub async fn send_game_key(key: String) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || keys::send_key(&key))
        .await
        .map_err(|e| format!("发送按键任务失败: {}", e))?
}

/// 壁纸标题栏区域（右上角）是否为浅色——是则前端用深色图标
#[tauri::command]
pub fn wallpaper_titlebar_light(app: AppHandle) -> bool {
    let Some(path) = config::load(&app).wallpaper_path else {
        return false;
    };
    let Ok(img) = image::open(&path) else {
        return false;
    };

    // 采样标题栏覆盖的区域：宽度右 40%、高度前 6%（即右上角）
    let (width, height) = (img.width(), img.height());
    let x_from = (width as f32 * 0.6) as u32;
    let x_to = width;
    let y_to = ((height as f32 * 0.06) as u32).max(1);

    let mut total = 0.0f64;
    let mut count = 0u64;
    for (x, y, pixel) in img.to_rgba8().enumerate_pixels() {
        if x < x_from || x >= x_to || y >= y_to {
            continue;
        }
        let (r, g, b) = (
            pixel[0] as f64,
            pixel[1] as f64,
            pixel[2] as f64,
        );
        total += 0.2126 * r + 0.7152 * g + 0.0722 * b;
        count += 1;
    }
    if count == 0 {
        return false;
    }
    total / count as f64 > 150.0
}

/// 弹出系统文件选择框挑选背景图
#[tauri::command]
pub fn pick_wallpaper(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;

    let picked = app
        .dialog()
        .file()
        .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp"])
        .blocking_pick_file();

    picked
        .and_then(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
pub fn install(app: AppHandle, game_root: String) -> CmdResult<Vec<String>> {
    install::install(&app, Path::new(&game_root))
}

#[tauri::command]
pub fn uninstall(app: AppHandle, game_root: String) -> CmdResult<Vec<String>> {
    let mut log = inject::stop();
    log.extend(install::uninstall(&app, Path::new(&game_root))?);
    Ok(log)
}

/// 启动游戏（注入 3DMigoto，游戏退出后自动释放）
///
/// 未准备加载器时自动先准备一次（免去手动点「安装 / 更新」）；
/// 启动方式与超时取自设置；内部含轮询等待，放到阻塞线程执行。
#[tauri::command]
pub async fn launch_game(app: AppHandle, game_root: String) -> CmdResult<install::LaunchOutcome> {
    let (mode, timeout) = config::launch_settings(&app);
    let channel = config::channel(&app);
    let launch_mode = install::LaunchMode::parse(&mode);
    // 「直接启动」不需要管理员权限；
    // 只有经官方平台客户端（可能要求提权，其拉起的游戏也是提权进程）时才必须提权。
    if !spawn::is_elevated() && matches!(launch_mode, install::LaunchMode::Launcher | install::LaunchMode::Shell)
    {
        return Err(
            "「启动器 / Shell」方式可能需要管理员权限（若官方平台以提权运行，其拉起的游戏也是提权进程）。\
             可以改用「直接启动」，或点「设置 - 启动」里的「以管理员身份重启」。"
                .to_string(),
        );
    }
    let loader_dir = paths::loader_dir(&app);
    let inject_mode = injector::InjectMode::parse(&config::inject_mode(&app));
    let prep_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = Path::new(&game_root);
        let mut prep: Vec<String> = Vec::new();
        if !install::is_installed(&prep_app, root) {
            prep.push("首次启动：自动准备加载器".to_string());
            prep.extend(install::install(&prep_app, root)?);
        }
        let mut outcome =
            install::launch_game(root, &loader_dir, channel, launch_mode, inject_mode, timeout)?;
        prep.extend(outcome.lines);
        outcome.lines = prep;
        Ok(outcome)
    })
    .await
    .map_err(|e| format!("启动游戏任务失败: {}", e))?
}

/// 取消注入：清掉注入状态，并清理旧版留在游戏目录里的加载器
#[tauri::command]
pub fn restore_loader(game_root: String) -> CmdResult<Vec<String>> {
    let mut log = inject::stop();
    log.extend(inject::cleanup_legacy(Path::new(&game_root)));
    Ok(log)
}

/// 读取启动设置（方式 + 超时）
#[tauri::command]
pub fn get_launch_settings(app: AppHandle) -> (String, u64) {
    config::launch_settings(&app)
}

#[tauri::command]
pub fn set_launch_settings(app: AppHandle, mode: String, timeout: u64) -> CmdResult<()> {
    config::set_launch_settings(&app, &mode, timeout)
}

/// 当前分发渠道 id（taptap | official）
#[tauri::command]
pub fn get_channel(app: AppHandle) -> String {
    config::channel(&app).id.to_string()
}

/// 可选渠道清单（id + 名称）
#[tauri::command]
pub fn list_channels() -> Vec<(String, String)> {
    crate::game::CHANNELS
        .iter()
        .map(|c| (c.id.to_string(), c.name.to_string()))
        .collect()
}

/// 切换分发渠道
#[tauri::command]
pub fn set_channel(app: AppHandle, id: String) -> CmdResult<()> {
    config::set_channel(&app, &id)
}

/// 读取注入方式（direct | hook）
#[tauri::command]
pub fn get_inject_mode(app: AppHandle) -> String {
    config::inject_mode(&app)
}

#[tauri::command]
pub fn set_inject_mode(app: AppHandle, mode: String) -> CmdResult<()> {
    config::set_inject_mode(&app, &mode)
}

/// 注入器信息，用于设置页展示（注入器已内置原生实现，无外部 dll）
#[tauri::command]
pub fn get_injector_info() -> serde_json::Value {
    serde_json::json!({
        "name": "内置原生注入器",
        "supportsDirect": true,
        "supportsHook": false,
        "diagnostics": null,
    })
}

/// 在文件管理器中打开游戏目录下的 Mods
#[tauri::command]
pub fn open_mods_dir(app: AppHandle, game_root: String) -> CmdResult<()> {
    let dir = mods::mods_dir(Path::new(&game_root));
    if !dir.is_dir() {
        return Err("Mods 目录不存在，请先安装".to_string());
    }
    open_dir(&app, &dir)
}

/// 在文件管理器中打开游戏目录下的 ShaderFixes
#[tauri::command]
pub fn open_shaderfixes_dir(app: AppHandle, game_root: String) -> CmdResult<()> {
    let dir = mods::shaderfixes_dir(Path::new(&game_root));
    if !dir.is_dir() {
        return Err("ShaderFixes 目录不存在，请先安装".to_string());
    }
    open_dir(&app, &dir)
}

/// 在文件管理器中打开任意目录
#[tauri::command]
pub fn open_folder(app: AppHandle, path: String) -> CmdResult<()> {
    let dir = PathBuf::from(path);
    if !dir.is_dir() {
        return Err(format!("目录不存在: {}", dir.display()));
    }
    open_dir(&app, &dir)
}

#[tauri::command]
pub fn list_mods(game_root: String) -> CmdResult<Vec<mods::ModInfo>> {
    mods::list_mods(Path::new(&game_root))
}

/// Mods 下的一级目录（含空目录），侧栏据此显示用户手动新建的目录
#[tauri::command]
pub fn list_mod_folders(game_root: String) -> Vec<String> {
    mods::list_folders(Path::new(&game_root))
}

/// 在桌面创建「APManager 快速启动」快捷方式（双击即自动执行启动注入）
#[tauri::command]
pub fn create_desktop_shortcut() -> CmdResult<String> {
    crate::shortcut::create_desktop_shortcut()
}

// ---------------------------------------------------------------------------
// 游戏下载安装（官方启动器协议，见 patcher.rs）
// ---------------------------------------------------------------------------

use tauri::State as TauriState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatcherCheck {
    /// not_installed | outdated | latest | busy | unsupported（非官方渠道不参与）
    pub state: String,
    pub release_version_code: Option<String>,
    pub release_version_name: Option<String>,
    /// 服务端标称包体大小（字节）
    pub package_size: u64,
    pub game_folder_name: String,
    pub launch_entry: String,
    pub local_version: Option<String>,
    pub install_path: Option<String>,
    pub free_space: Option<u64>,
    /// 预计需要空间（包体 * 1.1）
    pub need_space: u64,
    pub paused: bool,
}

/// 查询服务端最新版本 + 本地状态 + 磁盘空间
#[tauri::command]
pub fn patcher_check(app: AppHandle, patcher: TauriState<'_, patcher::PatcherState>) -> CmdResult<PatcherCheck> {
    let cfg = config::load(&app);
    let install_path = cfg
        .install_path
        .filter(|p| !p.is_empty())
        .or_else(|| cfg.game_path.filter(|p| !p.is_empty()));

    let root = install_path.as_ref().map(std::path::PathBuf::from);
    let local_version = root.as_deref().and_then(patcher::local_version);
    let free_space = root
        .as_deref()
        .map(patcher::free_space)
        .unwrap_or_else(|| None);

    // TapTap 等非官方渠道的版本更新由对应客户端负责，本启动器不参与比较与下载
    if cfg.channel.as_deref().unwrap_or("taptap") != "official" {
        return Ok(PatcherCheck {
            state: "unsupported".to_string(),
            release_version_code: None,
            release_version_name: None,
            package_size: 0,
            game_folder_name: String::new(),
            launch_entry: String::new(),
            local_version,
            install_path,
            free_space,
            need_space: 0,
            paused: patcher.is_paused(),
        });
    }

    let agent = patcher::api_agent();
    let release = patcher::get_release_info(&agent)?;

    let state = if patcher.is_running() {
        "busy"
    } else if local_version.is_none() {
        "not_installed"
    } else if local_version.as_deref() != Some(release.version_code.as_str()) {
        "outdated"
    } else {
        "latest"
    };

    Ok(PatcherCheck {
        state: state.to_string(),
        release_version_code: Some(release.version_code),
        release_version_name: Some(release.version_name),
        package_size: release.package_size,
        game_folder_name: release.game_folder_name,
        launch_entry: release.launch_entry,
        local_version,
        install_path,
        free_space,
        need_space: ((release.package_size as f64) * 1.1) as u64,
        paused: patcher.is_paused(),
    })
}

/// 开始下载/更新（path = 安装根目录）
#[tauri::command]
pub fn patcher_start(
    app: AppHandle,
    patcher: TauriState<'_, patcher::PatcherState>,
    path: String,
) -> CmdResult<String> {
    // 只有官方渠道由本启动器负责下载/更新；TapTap 等的版本由对应客户端管理
    if config::load(&app).channel.as_deref().unwrap_or("taptap") != "official" {
        return Err("该渠道的版本更新由对应客户端负责（TapTap 版请在 TapTap 中更新）".to_string());
    }

    let root = std::path::PathBuf::from(&path);
    if !root.is_dir() {
        fs::create_dir_all(&root).map_err(|e| format!("创建安装目录失败: {}", e))?;
    }
    config::save_install_path(&app, &path)?;

    let agent = patcher::api_agent();
    let cfg = patcher::get_package_config(&agent)?;
    if cfg.download_mode != 2 {
        return Err(format!("暂不支持服务端下载模式 {}（需要 REALITY=2）", cfg.download_mode));
    }
    let release = patcher::get_release_info(&agent)?;
    if release.version_code.is_empty() {
        return Err("服务端未返回版本号，请稍后重试".to_string());
    }

    let version = release.version_code.clone();
    patcher::start_download(
        &patcher,
        app,
        root,
        cfg,
        version.clone(),
        release.version_name.clone(),
    )?;
    Ok(version)
}

/// 下载引擎状态：idle | running | paused
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatcherRunState {
    pub state: String,
}

#[tauri::command]
pub fn patcher_state(patcher: TauriState<'_, patcher::PatcherState>) -> PatcherRunState {
    let state = if !patcher.is_running() {
        "idle"
    } else if patcher.is_paused() {
        "paused"
    } else {
        "running"
    };
    PatcherRunState {
        state: state.to_string(),
    }
}

#[tauri::command]
pub fn patcher_pause(patcher: TauriState<'_, patcher::PatcherState>) {
    patcher.pause();
}

#[tauri::command]
pub fn patcher_resume(patcher: TauriState<'_, patcher::PatcherState>) {
    patcher.resume();
}

#[tauri::command]
pub fn patcher_cancel(patcher: TauriState<'_, patcher::PatcherState>) -> CmdResult<()> {
    patcher.cancel();
    Ok(())
}

/// 保存游戏下载安装目录
#[tauri::command]
pub fn save_install_path(app: AppHandle, path: String) -> CmdResult<()> {
    config::save_install_path(&app, &path)
}

#[tauri::command]
pub fn toggle_mod(game_root: String, name: String) -> CmdResult<mods::ModToggle> {
    mods::toggle_mod(Path::new(&game_root), &name)
}

/// 新建角色 / 场景等目录（角色用原名，场景 / 武器 / 特效补分类前缀）
#[tauri::command]
pub fn create_mod_folder(
    game_root: String,
    name: String,
    category: Option<String>,
) -> CmdResult<Vec<String>> {
    mods::create_folder(
        Path::new(&game_root),
        &name,
        category.as_deref().unwrap_or("角色"),
    )
}

#[tauri::command]
pub fn rename_mod_folder(
    game_root: String,
    from: String,
    to: String,
) -> CmdResult<Vec<String>> {
    mods::rename_folder(Path::new(&game_root), &from, &to)
}

#[tauri::command]
pub fn delete_mod_folder(game_root: String, name: String) -> CmdResult<Vec<String>> {
    mods::delete_folder(Path::new(&game_root), &name)
}

/// 在资源管理器中打开某个角色目录（空目录名 = Mods 根）
#[tauri::command]
pub fn open_mod_folder(app: AppHandle, game_root: String, folder: String) -> CmdResult<()> {
    let dir = mods::folder_path(Path::new(&game_root), &folder)?;
    if !dir.is_dir() {
        return Err(format!("目录不存在: {}", dir.display()));
    }
    open_dir(&app, &dir)
}

#[tauri::command]
pub fn rename_mod(
    game_root: String,
    name: String,
    new_name: String,
) -> CmdResult<Vec<mods::ModInfo>> {
    mods::rename_mod(Path::new(&game_root), &name, &new_name)
}

#[tauri::command]
pub fn delete_mod(game_root: String, name: String) -> CmdResult<Vec<mods::ModInfo>> {
    mods::delete_mod(Path::new(&game_root), &name)
}

/// 备注 / 置顶：存在配置目录的 mod_meta.json，不改动 Mod 文件夹内容
#[tauri::command]
pub fn get_mod_meta(app: AppHandle) -> modmeta::ModMeta {
    modmeta::load(&app)
}

#[tauri::command]
pub fn set_mod_note(app: AppHandle, name: String, note: String) -> CmdResult<modmeta::ModMeta> {
    modmeta::set_note(&app, &name, &note)
}

#[tauri::command]
pub fn set_mod_pinned(app: AppHandle, name: String, pinned: bool) -> CmdResult<modmeta::ModMeta> {
    modmeta::set_pinned(&app, &name, pinned)
}

/// 新建自定义外观分区（分区只做整理与筛选，不分移动文件）
#[tauri::command]
pub fn create_mod_section(
    app: AppHandle,
    character: String,
    name: String,
    subtitle: String,
) -> CmdResult<modmeta::ModMeta> {
    modmeta::create_section(&app, &character, &name, &subtitle)
}

/// 删除自定义分区：分区里的 Mod 归回「原角色」，不删除任何文件
#[tauri::command]
pub fn delete_mod_section(app: AppHandle, id: String) -> CmdResult<modmeta::ModMeta> {
    modmeta::delete_section(&app, &id)
}

/// 归档：把 Mod 归到某个分区（`base` = 归回原角色）
#[tauri::command]
pub fn set_mod_section(app: AppHandle, name: String, section: String) -> CmdResult<modmeta::ModMeta> {
    modmeta::assign_section(&app, &name, &section)
}

/// 保存某个角色目录的自定义 Mod 顺序（「自定义」排序）
#[tauri::command]
pub fn set_mod_order(
    app: AppHandle,
    folder: String,
    order: Vec<String>,
) -> CmdResult<modmeta::ModMeta> {
    modmeta::set_mod_order(&app, &folder, &order)
}

/// 只读解析 Mod 目录里 ini 声明的快捷键，读不到就返回空表
#[tauri::command]
pub fn list_mod_hotkeys(name: String) -> Vec<hotkeys::Hotkey> {
    match mods::mod_dir(Path::new(""), &name) {
        Ok(dir) => hotkeys::for_mod(&dir),
        Err(_) => Vec::new(),
    }
}

/// 整组启用 / 停用
#[tauri::command]
pub fn set_folder_enabled(
    game_root: String,
    folder: String,
    enabled: bool,
) -> CmdResult<Vec<mods::ModInfo>> {
    mods::set_folder_enabled(Path::new(&game_root), &folder, enabled)
}

/// 单选模式：启用目标并停用同目录其它 mod
#[tauri::command]
pub fn toggle_mod_single(game_root: String, name: String) -> CmdResult<Vec<mods::ModInfo>> {
    mods::toggle_single(Path::new(&game_root), &name)
}

/// 选择要导入的 mod 文件（多选 ini/zip）或文件夹，返回绝对路径
#[tauri::command]
pub fn pick_mod_sources(app: AppHandle, mode: String) -> Vec<String> {
    use tauri_plugin_dialog::DialogExt;

    let dialog = app.dialog().file();
    if mode == "folder" {
        dialog
            .blocking_pick_folder()
            .and_then(|f| f.into_path().ok())
            .map(|p| vec![p.to_string_lossy().to_string()])
            .unwrap_or_default()
    } else {
        dialog
            .add_filter("Mod 文件", &["ini", "zip", "7z", "rar"])
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|f| f.into_path().ok())
            .map(|p| p.to_string_lossy().to_string())
            .collect()
    }
}

/// 把 ini / 文件夹 / zip 导入到指定角色目录，返回最新 mod 列表
#[tauri::command]
pub fn import_mods(
    game_root: String,
    folder: String,
    sources: Vec<String>,
) -> CmdResult<Vec<mods::ModInfo>> {
    mods::import_mods(Path::new(&game_root), &folder, &sources)
}

#[cfg(windows)]
fn open_dir(_app: &AppHandle, dir: &Path) -> CmdResult<()> {
    std::process::Command::new("explorer")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开目录失败: {}", e))
}

#[cfg(not(windows))]
fn open_dir(app: &AppHandle, dir: &Path) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(dir, None::<&str>)
        .map_err(|e| format!("打开目录失败: {}", e))
}
