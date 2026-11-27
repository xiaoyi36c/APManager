use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::config;
use crate::game::{
    find_game_pid, find_official_launcher, is_game_running, is_launcher_running, is_valid_root,
    Channel, GAME_EXE,
};
use crate::inject;
use crate::injector::InjectMode;
use crate::mods;
use crate::paths;
use crate::spawn;
use crate::window::{focus_by_title_keyword, wait_for_game_window};

/// 官方启动器窗口标题关键字（TapTap PC 游戏平台窗口标题）
const LAUNCHER_WINDOW_KEYWORD: &str = "TapTap";

const APMANAGER_DIR: &str = "_APManager";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub file: String,
    pub had_backup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub apmanager_version: String,
    pub installed_at: u64,
    pub game_root: String,
    pub files: Vec<ManifestEntry>,
}

/// 准备记录放配置目录（`%APPDATA%\APManager\state.json`），游戏目录保持零文件
pub fn manifest_path(app: &AppHandle) -> PathBuf {
    paths::config_dir(app).join("state.json")
}

pub fn read_manifest(app: &AppHandle) -> Option<Manifest> {
    let raw = fs::read_to_string(manifest_path(app)).ok()?;
    serde_json::from_str::<Manifest>(&raw).ok()
}

/// 路径比较用：统一分隔符、去掉结尾分隔符、忽略大小写
fn same_path(a: &str, b: &Path) -> bool {
    let norm = |s: &str| {
        s.replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    norm(a) == norm(&b.to_string_lossy())
}

/// 「已准备」= 存在准备记录且指向当前游戏目录
///
/// 兜底：早期版本把记录写在 `游戏目录\_APManager\` 且可能写失败，这里以
/// 「工作目录里的加载器文件是否齐全」作为等价判据，避免界面出现
/// 「文件都在却一直显示未准备」。
pub fn is_installed(app: &AppHandle, game_root: &Path) -> bool {
    match read_manifest(app) {
        Some(manifest) => same_path(&manifest.game_root, game_root),
        None => paths::loader_files_ready(),
    }
}

/// 准备注入式加载（参考 XXMI）
///
/// 3DMigoto 的 dll / d3dx.ini / Mods / ShaderFixes 全部放在 APManager 侧的工作目录，
/// 启动游戏时把 dll 注入进程即可；**游戏目录不落任何文件**。
pub fn install(app: &AppHandle, game_root: &Path) -> Result<Vec<String>, String> {
    let mut log: Vec<String> = Vec::new();

    if !is_valid_root(game_root) {
        return Err(format!(
            "未在指定目录找到 {}: {}",
            GAME_EXE,
            game_root.display()
        ));
    }
    if is_game_running() {
        return Err("游戏正在运行，请先退出游戏再准备".to_string());
    }

    log.push(format!(
        "加载器版本: 3DMigoto {}",
        crate::loader::installed_version(app)
    ));

    // 1) 准备 APManager 侧工作目录（d3d11.dll / d3dx.ini / d3dcompiler）
    for line in paths::ensure_loader_files(app)? {
        log.push(line);
    }

    let d3m = paths::d3m_dir();
    let resources = paths::resources_dir(app);

    // 2) 工作目录骨架（APMI 从 d3dx.ini 同级目录找 Mods / ShaderFixes）
    for sub in ["Mods", "ShaderFixes"] {
        fs::create_dir_all(d3m.join(sub)).map_err(|e| format!("创建 {} 失败: {}", sub, e))?;
    }
    // 默认角色目录：Mods\角色_<角色名>\（promilia.wiki 角色图鉴中文名），
    // 并顺手清掉旧版无前缀的空角色目录，避免侧栏出现两套条目
    let created_dirs = mods::ensure_character_dirs(&d3m.join("Mods"));
    let removed_dirs = mods::cleanup_legacy_character_dirs(&d3m.join("Mods"));
    if created_dirs > 0 {
        log.push(format!(
            "已创建 {} 个角色目录（Mods\\角色_<角色名>\\）",
            created_dirs
        ));
    }
    if removed_dirs > 0 {
        log.push(format!("已清理 {} 个旧版空角色目录", removed_dirs));
    }
    // 清理历史遗留的大日志（calls=1 排查日志可能膨胀到数 GB）
    let stale_log = d3m.join("d3d11_log.txt");
    if stale_log.is_file() {
        match fs::remove_file(&stale_log) {
            Ok(()) => log.push("已清理上次运行留下的 d3d11_log.txt".to_string()),
            Err(_) => log.push("d3d11_log.txt 被占用（游戏未退出？），跳过清理".to_string()),
        }
    }
    let readme = resources.join("Loader").join("Mods").join("README.txt");
    let readme_dst = d3m.join("Mods").join("README.txt");
    if readme.is_file() && !readme_dst.is_file() {
        let _ = fs::copy(&readme, &readme_dst);
    }

    // 3) 迁移游戏目录里已有的 Mods / ShaderFixes（复制，不删原文件）
    for sub in ["Mods", "ShaderFixes"] {
        let src = game_root.join(sub);
        if !src.is_dir() {
            continue;
        }
        match copy_dir_missing(&src, &d3m.join(sub)) {
            Ok(0) => {}
            Ok(count) => log.push(format!(
                "已从游戏目录迁移 {} 个文件到 APManager\\Loader\\{}",
                count, sub
            )),
            Err(e) => log.push(format!("迁移 {} 时出错: {}", sub, e)),
        }
    }

    // 4) 清理游戏目录里旧版常驻部署的加载器文件
    for file in ["d3d11.dll", "d3dcompiler_46.dll", "d3dcompiler_47.dll", "d3dx.ini"] {
        let stale = game_root.join(file);
        if stale.is_file() {
            fs::remove_file(&stale).map_err(|e| format!("移除 {} 失败: {}", file, e))?;
            log.push(format!("已从游戏目录撤出 {}", file));
        }
    }
    let old_backup = game_root.join(APMANAGER_DIR).join("backup");
    if old_backup.is_dir() {
        let _ = fs::remove_dir_all(&old_backup);
        log.push("已清理旧版原版备份（注入式加载不再需要）".to_string());
    }

    // 5) 写清单（记录准备时间，用于状态展示）
    let manifest = Manifest {
        apmanager_version: env!("CARGO_PKG_VERSION").to_string(),
        installed_at: config::now_secs(),
        game_root: game_root.to_string_lossy().to_string(),
        files: Vec::new(),
    };
    let raw = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("生成清单失败: {}", e))?;
    fs::write(manifest_path(app), raw).map_err(|e| format!("写入准备记录失败: {}", e))?;

    config::save_game_path(app, &game_root.to_string_lossy())?;
    log.push(format!(
        "准备完成：游戏目录零文件，3Dm 工作目录 {}（Mods / ShaderFixes 都在这里）",
        d3m.display()
    ));
    Ok(log)
}

/// 递归复制缺失的文件（已存在的跳过，绝不覆盖用户文件）
fn copy_dir_missing(src: &Path, dst: &Path) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败: {}", e))?;
    let mut count = 0usize;
    for entry in fs::read_dir(src)
        .map_err(|e| format!("读取 {} 失败: {}", src.display(), e))?
        .flatten()
    {
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            count += copy_dir_missing(&path, &target)?;
        } else if !target.exists() {
            fs::copy(&path, &target).map_err(|e| format!("复制 {} 失败: {}", path.display(), e))?;
            count += 1;
        }
    }
    Ok(count)
}

/// 卸载：清掉游戏目录里 APManager 曾经放过的文件（注入式下应已为零文件）
///
/// 不再动 `Mods\` / `ShaderFixes\`，也保留 APManager 侧工作目录里的用户 mod。
pub fn uninstall(app: &AppHandle, game_root: &Path) -> Result<Vec<String>, String> {
    let mut log: Vec<String> = Vec::new();

    if !is_installed(app, game_root) {
        return Err(format!(
            "未在 {} 找到 APManager 准备记录",
            game_root.display()
        ));
    }
    if is_game_running() {
        return Err("游戏正在运行，请先退出游戏再卸载".to_string());
    }

    for file in ["d3d11.dll", "d3dcompiler_46.dll", "d3dcompiler_47.dll", "d3dx.ini"] {
        let dst = game_root.join(file);
        if dst.is_file() {
            fs::remove_file(&dst).map_err(|e| format!("删除 {} 失败: {}", file, e))?;
            log.push(format!("已删除游戏目录中的 {}", file));
        }
    }

    let apmanager_dir = game_root.join(APMANAGER_DIR);
    if apmanager_dir.is_dir() {
        fs::remove_dir_all(&apmanager_dir).map_err(|e| format!("删除 _APManager 失败: {}", e))?;
        log.push("已删除 _APManager\\".to_string());
    }

    if fs::remove_file(manifest_path(app)).is_ok() {
        log.push("已移除准备记录".to_string());
    }

    log.push("卸载完成：游戏目录保持原版；工作目录里的 Mods / ShaderFixes 保留".to_string());
    Ok(log)
}

/// 启动游戏的结果
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOutcome {
    /// 过程日志
    pub lines: Vec<String>,
    /// 需要用户手动操作时的提示（例如在官方启动器里点「开始游戏」）
    pub hint: Option<String>,
}

/// 启动方式（借鉴 XXMI 的 Native / Shell / Manual）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode {
    /// 直接启动：直接拉起 `AzurPromilia.exe`，跳过平台客户端
    Direct,
    /// deep link：发送渠道 deep link，由渠道客户端拉起游戏
    /// （TapTap 会话握手唯一可行的启动路线）
    DeepLink,
    /// 经官方平台客户端拉起
    Launcher,
    /// 通过系统 shell 拉起启动器（原生方式异常时的备选）
    Shell,
    /// 手动：只注入加载器，用户自己启动游戏
    Manual,
}

impl LaunchMode {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "deeplink" => Self::DeepLink,
            "launcher" => Self::Launcher,
            "shell" => Self::Shell,
            "manual" => Self::Manual,
            _ => Self::Direct,
        }
    }
}

/// 等待游戏进程出现（秒）
fn wait_for_game(seconds: u64) -> bool {
    let rounds = seconds.saturating_mul(2).max(2);
    for _ in 0..rounds {
        if is_game_running() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    is_game_running()
}

/// 挂起创建游戏进程，优先父进程伪装（SSMT4 EfmiParentLaunch 方案移植）
///
/// 官方 SDK 不只校验启动参数，还校验游戏的**父进程**必须是渠道启动器。
/// 所以先挂起创建一个隐藏的渠道启动器当「假父进程」，再以它为父挂起创建游戏；
/// 游戏起来后由调用方把假父进程杀掉。
///
/// 返回 `(游戏进程, 假父进程)`；找不到启动器或伪装失败时回退纯挂起启动
/// （假父进程为 `None`，创建失败会自动清理）。
fn spawn_game_suspended(
    game_root: &Path,
    game_exe: &Path,
    channel: &Channel,
    log: &mut Vec<String>,
) -> Result<(spawn::Child, Option<spawn::Child>), String> {
    // 官网直装版实测不校验父进程，且其 launcher.exe（Electron）清单要求提权，
    // 非提权挂起创建必失败（os error 740）——跳过父进程伪装，直接挂起启动游戏
    if channel.id == "official" {
        log.push("官网直装版不校验父进程，跳过父进程伪装，直接挂起创建游戏".to_string());
    } else if let Some(launcher) = find_official_launcher(game_root, channel) {
        log.push(format!(
            "尝试父进程伪装启动（假父进程: {}）",
            launcher.display()
        ));
        match spawn::spawn_suspended(&launcher, launcher.parent(), &[]) {
            Ok(dummy) => match spawn::spawn_suspended_with_parent(
                game_exe,
                Some(game_root),
                &[channel.launch_arg],
                dummy.process_handle(),
            ) {
                Ok(game) => {
                    log.push(format!(
                        "已伪装父进程挂起创建游戏（pid={}，假父进程 pid={}）",
                        game.pid, dummy.pid
                    ));
                    return Ok((game, Some(dummy)));
                }
                Err(e) => {
                    log.push(format!("伪装父进程创建游戏失败，回退普通挂起启动: {}", e));
                    let _ = dummy.terminate();
                }
            },
            Err(e) => log.push(format!("挂起创建假父进程失败，回退普通挂起启动: {}", e)),
        }
    } else {
        // 官网直装版没有独立启动器（游戏目录只有游戏本体），实测可直接挂起启动
        log.push("未找到渠道启动器（官网直装版属正常情况），直接挂起创建游戏".to_string());
    }
    let game = spawn::spawn_suspended(game_exe, Some(game_root), &[channel.launch_arg])?;
    Ok((game, None))
}

/// 打开 deep link（由渠道客户端拉起游戏）
///
/// 不走 `cmd /C start`：URI 里的 `&` 会被 cmd 当命令分隔符截断
/// （实测丢了 `auto_launch=true` 只打开游戏首页），必须用 ShellExecuteW 原生打开。
#[cfg(windows)]
fn launch_deep_link(uri: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let to_wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let verb = to_wide("open");
    let target = to_wide(uri);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // 返回值 > 32 为成功，<= 32 为 SE_ 错误码
    if result as isize <= 32 {
        return Err(format!(
            "打开 deep link 失败（ShellExecuteW 错误码 {}）",
            result as isize
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn launch_deep_link(_uri: &str) -> Result<(), String> {
    Err("deep link 启动仅支持 Windows".to_string())
}

/// 直接启动游戏（跳过官方启动器）
///
/// 蛮啾 SDK 校验启动来源：必须带渠道的启动器标记参数（见
/// [`crate::game::Channel::launch_arg`]，实测 TapTap 为 `-start=azurpromilia_launcher`），
/// 并校验父进程是渠道启动器（用父进程伪装满足，见 [`spawn_game_suspended`]）。
///
/// 返回 `Ok(false)` 表示「没起来」，调用方应回退到官方启动器。
fn try_direct_launch(
    game_root: &Path,
    game_exe: &Path,
    loader_dir: &Path,
    channel: &Channel,
    inject_mode: InjectMode,
    timeout: u64,
    log: &mut Vec<String>,
) -> Result<bool, String> {
    // 1) 配置兼容：旧的 Hook 模式已并入 Direct（原生注入不再需要窗口钩子）
    if inject_mode == InjectMode::Hook {
        log.push("Hook 模式已并入 Direct（内置原生注入器不再需要窗口钩子）".to_string());
    }

    // 2) 挂起创建游戏进程（带渠道平台的启动器标记参数 + 父进程伪装）
    let (game, dummy) = spawn_game_suspended(game_root, game_exe, channel, log)?;
    let pid = game.pid;

    // 3) 放行主线程后立即进入「追赶注入」（SSMT4 同款时序）：
    //    进程一出现就注入（反作弊句柄保护在进程诞生 ~1s 后上线）；
    //    首进程秒退换代时（2026-11-27 官网版实测：原 pid 秒退、游戏自拉新实例），
    //    100ms 快速轮询会立即转投新进程抢注入窗口。
    //    注意不能「等 UnityPlayer 就绪再注入」——那会整段错过窗口。
    game.resume()?;
    log.push(format!("已放行游戏主线程（pid={}）", pid));
    log.extend(inject::confirm(loader_dir, inject_mode, inject::CHASE_SECS));
    log.push(format!(
        "已直接启动游戏（pid={}，参数 {}），跳过官方启动器",
        pid, channel.launch_arg
    ));

    // 4) 假父进程延迟退场（SSMT4 同款语义）：SDK 初始化可能仍校验父进程存活，
    //    之前 resume 后同一秒就杀掉假父，很可能就是伪装启动失败的原因。
    //    后台线程等游戏窗口出现（最长 120 秒）后再终止，不阻塞启动流程
    if let Some(dummy) = dummy {
        let dummy_pid = dummy.pid;
        std::thread::spawn(move || {
            // 等游戏窗口出现（最长 120 秒）再终止；超时也终止，避免假启动器残留
            let _ = wait_for_game_window(pid, 120);
            let _ = dummy.terminate();
        });
        log.push(format!(
            "假父进程（pid={}）保活中，待游戏窗口出现后自动终止（SSMT4 同款语义）",
            dummy_pid
        ));
    }

    // 5) 等游戏进程出现
    if !wait_for_game(timeout) {
        log.push(format!("已等待 {} 秒，游戏进程未出现", timeout));
        return Ok(false);
    }

    // 6) 稳定性检查：被客户端启动校验拦下时进程会马上退出
    std::thread::sleep(std::time::Duration::from_secs(3));
    if !is_game_running() {
        log.push("游戏进程启动后立即退出（可能被客户端启动校验拦截）".to_string());
        return Ok(false);
    }
    Ok(true)
}

/// 收尾：等游戏起来，确认注入结果（注入器在游戏进程出现后完成）
fn finish_launch(
    loader_dir: &Path,
    inject_mode: InjectMode,
    mut log: Vec<String>,
    timeout: u64,
    hint: String,
) -> Result<LaunchOutcome, String> {
    if wait_for_game(timeout) {
        log.push("游戏已启动".to_string());
        let injected = inject::injected_pid();
        let current = find_game_pid();
        // Direct 与兼容别名 Hook 行为一致，重启检测对两种配置都生效
        if injected != 0 && current != Some(injected) {
            log.push(format!(
                "游戏进程已重启（原注入 pid={}，当前 pid={}），注入已随原进程丢失",
                injected,
                current
                    .map(|pid| pid.to_string())
                    .unwrap_or_else(|| "未知".to_string())
            ));
            log.push(
                "游戏自重启会丢弃已注入的模块，请重新点「启动游戏」重试（注入时序已调整为放行后立即注入）"
                    .to_string(),
            );
        } else {
            log.extend(inject::confirm(loader_dir, inject_mode, 20));
        }
        log.push("提醒: 请自行评估反作弊风险，仅用于合规场景。".to_string());
        return Ok(LaunchOutcome {
            lines: log,
            hint: None,
        });
    }
    log.push(format!("已等待 {} 秒，仍未检测到游戏进程", timeout));
    // 启动器模式下游戏要等用户在启动器里点「开始游戏」才出现，可能晚得多：
    // 交给后台看护继续等，进程一出现就注入（界面靠状态轮询刷新）
    inject::watch_and_inject(loader_dir.to_path_buf(), inject_mode);
    log.push("已转入后台等待：在启动器里点「开始游戏」后会自动注入，无需再点启动".to_string());
    Ok(LaunchOutcome {
        lines: log,
        hint: Some(hint),
    })
}

/// 启动游戏（需已安装）
///
/// 加载器**不常驻**游戏目录：由内置原生注入器把工作目录里的 `d3d11.dll`
/// 注入 `AzurPromilia.exe` 进程，游戏退出即随之卸载。
///
/// 默认的「直接启动」带渠道启动参数拉起游戏 exe；失败时自动回退到渠道平台客户端。
///
/// `channel` 决定启动参数与平台进程（TapTap / 官方启动器，见 [`crate::game::CHANNELS`]）。
/// `inject_mode` 决定 3DMigoto 怎么进游戏：Direct（远程线程）；
/// 遗留的 Hook 配置值按 Direct 执行。
pub fn launch_game(
    game_root: &Path,
    loader_dir: &Path,
    channel: &'static Channel,
    mode: LaunchMode,
    inject_mode: InjectMode,
    timeout_secs: u64,
) -> Result<LaunchOutcome, String> {
    // 反作弊（ACE）要求游戏提权运行（非提权启动时游戏弹「反作弊初始化失败(5)」，
    // 2026-11-27 官网版实测）；注入提权的游戏进程也需要同等权限
    if !spawn::is_elevated() {
        return Err(
            "请以管理员身份运行 APManager：反作弊要求游戏提权启动，注入也需要同等权限"
                .to_string(),
        );
    }
    if !is_valid_root(game_root) {
        return Err(format!(
            "未在指定目录找到 {}: {}",
            GAME_EXE,
            game_root.display()
        ));
    }
    if is_game_running() {
        return Ok(LaunchOutcome {
            lines: vec!["游戏已在运行中".to_string()],
            hint: None,
        });
    }
    let mut log: Vec<String> = Vec::new();
    let game_exe = game_root.join(GAME_EXE);
    let timeout = timeout_secs.clamp(10, 300);

    // 启动前就绪检查（加载器不进游戏目录，注入在游戏进程出现后进行）
    for line in inject::prepare(loader_dir, inject_mode)? {
        log.push(line);
    }

    let timeout_hint = format!(
        "{} 秒内未检测到游戏启动。若已在启动器里点过「开始游戏」，请稍候或在「日志」中查看",
        timeout
    );

    // 直接启动（默认）：先试父进程伪装挂起注入（SSMT4 路线，唯一能赶在 ACE
    // 注册前注入的时机）；被 SDK 拦下时，带 deep link 的渠道（TapTap）自动转
    // 客户端拉起保证能玩（代价：游戏由 TapTap 创建，运行期注入会被 ACE 拦，
    // mod 需走游戏目录部署），其余渠道回退官方启动器
    if mode == LaunchMode::Direct {
        match try_direct_launch(
            game_root,
            &game_exe,
            loader_dir,
            channel,
            inject_mode,
            timeout,
            &mut log,
        ) {
            Ok(true) => return finish_launch(loader_dir, inject_mode, log, timeout, String::new()),
            Ok(false) => {
                if let Some(uri) = channel.deep_link {
                    log.push(format!(
                        "伪装直启被 {} SDK 拦下，自动转 deep link 由客户端拉起游戏（运行期注入会被 ACE 拦截，mod 需游戏目录部署）",
                        channel.name
                    ));
                    launch_deep_link(uri)?;
                    log.push(format!("已发送 deep link（{}）", uri));
                    return finish_launch(loader_dir, inject_mode, log, timeout, String::new());
                }
                log.push("直接启动未成功，自动改用官方启动器".to_string());
            }
            Err(e) => log.push(format!("直接启动失败: {}，自动改用官方启动器", e)),
        }
    }

    // deep link 模式：发送渠道 deep link，由渠道客户端拉起游戏
    //（TapTap 会话握手唯一可行的启动路线；由客户端拉起的游戏运行期注入会被
    // ACE 拦截，finish_launch 会如实报告注入结果）
    if mode == LaunchMode::DeepLink {
        let Some(uri) = channel.deep_link else {
            return Err(format!(
                "{} 渠道不支持 deep link 启动，请改用其他启动方式",
                channel.name
            ));
        };
        log.push(format!("已发送 deep link（{}）", uri));
        launch_deep_link(uri)?;
        return finish_launch(loader_dir, inject_mode, log, timeout, String::new());
    }

    // 手动模式：不动启动器，等用户自己启动
    if mode == LaunchMode::Manual {
        log.push(format!(
            "手动模式：请自行启动游戏（官方启动器 / 桌面快捷方式），最多等待 {} 秒",
            timeout
        ));
        return finish_launch(loader_dir, inject_mode, log, timeout, timeout_hint);
    }

    // Shell 模式：经系统 shell 拉起渠道平台（不做界面自动点击）
    if mode == LaunchMode::Shell {
        let Some(launcher) = find_official_launcher(game_root, channel) else {
            return Err("未找到官方启动器，请改用「手动」启动方式".to_string());
        };
        let cmdline = format!(
            "\"{}\" --game_path=\"{}\"",
            launcher.display(),
            game_exe.display()
        );
        match std::process::Command::new("cmd")
            .args(["/C", "start", "", &cmdline])
            .current_dir(launcher.parent().unwrap_or(game_root))
            .spawn()
        {
            Ok(_) => log.push(format!(
                "已通过 Shell 启动官方启动器: {}",
                launcher.display()
            )),
            Err(e) => return Err(format!("Shell 启动官方启动器失败: {}", e)),
        }
        let _ = focus_by_title_keyword(LAUNCHER_WINDOW_KEYWORD);
        return finish_launch(
            loader_dir,
            inject_mode,
            log,
            timeout,
            format!(
                "请在官方启动器窗口点击「开始游戏」（客户端仅接受由启动器拉起）：{}",
                launcher.display()
            ),
        );
    }

    let Some(launcher) = find_official_launcher(game_root, channel) else {
        // 找不到官方启动器时才退回直接启动
        log.push("未找到官方启动器，改用直接启动".to_string());
        return match try_direct_launch(
            game_root,
            &game_exe,
            loader_dir,
            channel,
            inject_mode,
            timeout,
            &mut log,
        ) {
            Ok(true) => finish_launch(loader_dir, inject_mode, log, timeout, String::new()),
            Ok(false) => Ok(LaunchOutcome {
                lines: log,
                hint: Some(timeout_hint),
            }),
            Err(e) => Err(format!("启动游戏失败: {}", e)),
        };
    };

    if is_launcher_running(channel) {
        log.push(format!("{} 平台已在运行，已将其窗口唤到前台", channel.name));
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if focus_by_title_keyword(LAUNCHER_WINDOW_KEYWORD) {
                break;
            }
        }
        return finish_launch(
            loader_dir,
            inject_mode,
            log,
            timeout,
            format!(
                "请在 {} 平台中启动《蓝色星原：旅谣》：{}",
                channel.name,
                launcher.display()
            ),
        );
    }

    // 启动器没在运行：拉起渠道平台客户端。
    // 暂不做平台界面自动点击，由后台看护等游戏进程出现后注入
    // （见 finish_launch / inject::watch_and_inject）。
    if std::process::Command::new(&launcher)
        .current_dir(launcher.parent().unwrap_or(game_root))
        .spawn()
        .is_ok()
    {
        log.push(format!("已启动 {} 平台: {}", channel.name, launcher.display()));
    }
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if focus_by_title_keyword(LAUNCHER_WINDOW_KEYWORD) {
            break;
        }
    }

    finish_launch(
        loader_dir,
        inject_mode,
        log,
        timeout,
        format!(
            "请在 {} 平台中启动《蓝色星原：旅谣》，游戏进程出现后会自动注入：{}",
            channel.name,
            launcher.display()
        ),
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// 端到端探针：真的按「直接启动」把游戏拉起来（会启动 AzurPromilia.exe，默认跳过）
    ///
    /// ```text
    /// set APManager_PROBE_DIRECT=1
    /// set APManager_PROBE_ROOT=D:\AzurPromilia\AzurPromilia_Game
    /// set APManager_PROBE_LOADER=%APPDATA%\APManager\Loader
    /// set APManager_PROBE_CHANNEL=official
    /// cargo test --lib direct_launch_probe -- --nocapture
    /// ```
    #[test]
    fn direct_launch_probe() {
        if std::env::var("APManager_PROBE_DIRECT").is_err() {
            return;
        }
        let root = std::env::var("APManager_PROBE_ROOT").unwrap_or_default();
        let loader = std::env::var("APManager_PROBE_LOADER").unwrap_or_default();
        if root.is_empty() || loader.is_empty() {
            return;
        }
        let channel_id =
            std::env::var("APManager_PROBE_CHANNEL").unwrap_or_else(|_| "official".to_string());
        let outcome = launch_game(
            Path::new(&root),
            Path::new(&loader),
            crate::game::channel_by_id(&channel_id),
            LaunchMode::Direct,
            InjectMode::Direct,
            30,
        )
        .expect("启动失败");
        for line in &outcome.lines {
            println!("{}", line);
        }
        println!("hint: {:?}", outcome.hint);
    }
}
