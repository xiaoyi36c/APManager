use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use sysinfo::{ProcessesToUpdate, System};

pub const GAME_EXE: &str = "AzurPromilia.exe";
/// 平台进程名注意：必须写全 `xxx.exe`。sysinfo 的 `processes_by_name` 是**子串匹配**，
/// 统一用 `processes_by_exact_name` 精确匹配，避免误判。
/// 各分发渠道的平台 exe 见 [`Channel::launcher_exe`]。
const DIR_PATTERNS: [&str; 4] = [
    "taptap\\PC Games",
    "TapTap\\PC Games",
    "PC Games",
    // 官网直装版的默认安装目录形如 `X:\AzurPromilia\AzurPromilia_Game\`
    "AzurPromilia",
];

/// 判断目录是否为合法游戏根目录（含 AzurPromilia.exe）
pub fn is_valid_root(root: &Path) -> bool {
    !root.as_os_str().is_empty() && root.join(GAME_EXE).is_file()
}

/// 游戏进程是否正在运行（`AzurPromilia.exe` 精确匹配）
pub fn is_game_running() -> bool {
    find_game_pid().is_some()
}

/// 游戏进程 id
pub fn find_game_pid() -> Option<u32> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    // 精确匹配：`processes_by_name` 是子串匹配，可能把启动器类进程算进来
    let pid = sys
        .processes_by_exact_name(OsStr::new(GAME_EXE))
        .next()
        .map(|p| p.pid().as_u32());
    pid
}

/// 3DMigoto 是否真的加载进了游戏进程
///
/// 注入成功后，游戏进程里会多出一个模块，路径就是工作目录下的
/// `Loader\d3d11.dll`（不是游戏目录里的代理 dll）。
#[cfg(windows)]
pub fn is_loader_loaded(dll_path: &Path) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W, TH32CS_SNAPMODULE,
        TH32CS_SNAPMODULE32,
    };

    let Some(pid) = find_game_pid() else {
        return false;
    };
    let expected = normalize_path(&dll_path.to_string_lossy());

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
        if snapshot.is_null() || snapshot == INVALID_HANDLE_VALUE {
            return false;
        }

        let mut entry: MODULEENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
        let mut found = false;
        if Module32FirstW(snapshot, &mut entry) != 0 {
            loop {
                if normalize_path(&wide_to_string(&entry.szExePath)) == expected {
                    found = true;
                    break;
                }
                entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
                if Module32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        found
    }
}

#[cfg(not(windows))]
pub fn is_loader_loaded(_dll_path: &Path) -> bool {
    false
}

/// 路径比较用：统一分隔符并忽略大小写
fn normalize_path(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

#[cfg(windows)]
fn wide_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// 查找官方启动器（按优先级：上级目录的平台客户端 → 游戏目录 → 平台根目录）
///
/// 只在「启动器 / Shell / 手动」这几种启动方式里用到；「直接启动」不需要它
/// （见 [`crate::install::launch_game`]）。
pub fn find_official_launcher(game_root: &Path, channel: &Channel) -> Option<PathBuf> {
    let parent = game_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| game_root.to_path_buf());
    // 平台根目录（上级的上级，游戏在 <taptap>\PC Games\<id> 下）
    let platform_root = parent
        .parent()
        .map(|p| p.join(channel.launcher_exe));
    let mut candidates = vec![
        parent.join(channel.launcher_exe),
        game_root.join(channel.launcher_exe),
    ];
    if let Some(path) = platform_root {
        candidates.push(path);
    }

    // 官方直装版把 launcher.exe 放在版本号子目录中，例如
    // D:\AzurPromilia\1.0.2.2\launcher.exe。只扫描游戏根目录的同级目录，
    // 不递归整个磁盘，避免误命中其它程序的同名 launcher.exe。
    if let Ok(entries) = std::fs::read_dir(&parent) {
        let mut version_dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        version_dirs.sort();
        candidates.extend(
            version_dirs
                .into_iter()
                .map(|dir| dir.join(channel.launcher_exe)),
        );
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// 分发渠道定义：每个渠道一套「启动参数 + 平台进程」
///
/// 实测结论（2026-11-27）：
/// - 官网直装版**没有独立启动器也能直启**（游戏目录只有游戏本体），
///   不校验父进程，只要带 [`Channel::launch_arg`] 参数即 SDK Init code 0；
///   因此官网渠道 `find_official_launcher` 找不到启动器时直接纯挂起启动即可。
/// - TapTap 渠道版校验与 TapTap 客户端的会话握手，必须走 [`Channel::deep_link`]。
pub struct Channel {
    pub id: &'static str,
    pub name: &'static str,
    /// 平台拉起游戏时追加的启动参数（SDK 校验标记）
    pub launch_arg: &'static str,
    /// 渠道平台主进程 exe（「启动器」模式拉起的目标）
    pub launcher_exe: &'static str,
    /// deep link 启动（部分渠道 SDK 需与平台客户端握手会话，
    /// 直启/父进程伪装都绕不过，只能由真客户端拉起）
    pub deep_link: Option<&'static str>,
}

pub const CHANNELS: [Channel; 3] = [
    Channel {
        id: "taptap",
        name: "TapTap",
        launch_arg: "-start=azurpromilia_launcher",
        launcher_exe: "TapTap.exe",
        // 实测（2026-11-27）：伪装父进程挂起注入后游戏仍 SDK 校验失败自杀重启，
        // 只有真 TapTap 客户端经此 deep link 拉起才能过会话握手（SDK Init code:0）
        deep_link: Some("taptap://taptap.com/app?app_id=593829&auto_launch=true&ch_src=desktop---&game_type=pc&platform=pc"),
    },
    Channel {
        id: "official",
        name: "官方",
        launch_arg: "-start=azurpromilia_launcher",
        // 官方直装版的实际文件名是小写 launcher.exe，位于版本号子目录
        launcher_exe: "launcher.exe",
        deep_link: None,
    },
    Channel {
        id: "global",
        name: "国际服",
        // 国际服渠道未实测：先按官网直装同款参数处理，拿到国际服客户端后再验证
        launch_arg: "-start=azurpromilia_launcher",
        launcher_exe: "launcher.exe",
        deep_link: None,
    },
];

/// 按 id 查渠道（未知 id 回退 TapTap）
pub fn channel_by_id(id: &str) -> &'static Channel {
    CHANNELS
        .iter()
        .find(|c| c.id == id)
        .unwrap_or(&CHANNELS[0])
}

/// 渠道平台是否已在运行
pub fn is_launcher_running(channel: &Channel) -> bool {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let name = OsStr::new(channel.launcher_exe);
    let running = sys.processes_by_exact_name(name).next().is_some();
    running
}

/// 自动定位**全部**游戏安装（多平台识别：TapTap 渠道版 + 官网直装版）
///
/// 候选来源：上次记录 → 注册表卸载项 → 各盘符常见路径；去重后标注归属渠道。
pub fn find_game_installs(stored: Option<&str>) -> Vec<GameInstall> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = stored {
        candidates.push(PathBuf::from(path));
    }
    candidates.extend(registry_candidates());
    candidates.extend(drive_candidates());

    let mut installs: Vec<GameInstall> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for path in candidates {
        if !is_valid_root(&path) {
            continue;
        }
        let key = normalize_path(&path.to_string_lossy());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let channel_id = guess_channel_id(&path);
        installs.push(GameInstall { root: path, channel_id });
    }
    installs
}

/// 一个已识别的游戏安装（目录 + 归属渠道）
pub struct GameInstall {
    pub root: PathBuf,
    /// 归属渠道 id（[`CHANNELS`] 里的 `id`："taptap" / "official"）
    pub channel_id: &'static str,
}

/// 推断安装目录的归属渠道：祖先目录里出现 TapTap 平台特征
/// （`TapTap.exe` 或名为 `taptap` 的目录）→ TapTap 渠道版；否则按官网直装处理
pub fn guess_channel_id(root: &Path) -> &'static str {
    let mut dir = Some(root);
    while let Some(path) = dir {
        if path.join("TapTap.exe").is_file() {
            return "taptap";
        }
        if let Some(name) = path.file_name() {
            if name.to_string_lossy().eq_ignore_ascii_case("taptap") {
                return "taptap";
            }
        }
        dir = path.parent();
    }
    "official"
}

#[cfg(windows)]
fn registry_candidates() -> Vec<PathBuf> {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::{HKEY, RegKey};

    const BASES: [(HKEY, &str); 3] = [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];
    const VIEWS: [u32; 2] = [KEY_WOW64_64KEY, KEY_WOW64_32KEY];

    let mut out: Vec<PathBuf> = Vec::new();

    for (hkey, base) in BASES {
        for view in VIEWS {
            let root = RegKey::predef(hkey);
            let Ok(key) = root.open_subkey_with_flags(base, KEY_READ | view) else {
                continue;
            };
            for name in key.enum_keys().flatten() {
                let Ok(entry) = key.open_subkey_with_flags(&name, KEY_READ | view) else {
                    continue;
                };
                let display: Option<String> = entry.get_value("DisplayName").ok();
                let display = display.unwrap_or_default();
                if !display.contains("蓝色星原") && !display.contains("Azur Promilia") && !display.contains("TapTap") {
                    continue;
                }
                if let Some(location) = entry.get_value::<String, _>("InstallLocation").ok() {
                    // TapTap 平台的卸载项 InstallLocation 指向平台根目录，
                    // 游戏在其下的 `PC Games\<数字ID>\` 子目录
                    out.extend(game_dirs_under(PathBuf::from(location)));
                }
            }
        }
    }

    out
}

#[cfg(not(windows))]
fn registry_candidates() -> Vec<PathBuf> {
    Vec::new()
}

/// 收集 `base` 自身及其一级子目录中可能是游戏目录的路径
///
/// TapTap 的游戏安装在 `PC Games\<数字ID>\` 下，目录名无规律，只能扫一级子目录
/// 再由 [`is_valid_root`] 确认是否真的含 `AzurPromilia.exe`。
fn game_dirs_under(base: PathBuf) -> Vec<PathBuf> {
    let mut out = vec![base.clone()];
    if let Ok(entries) = std::fs::read_dir(&base) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                out.push(entry.path());
            }
        }
    }
    out
}

fn drive_candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for letter in 'C'..='Z' {
        let drive = format!("{}:\\", letter);
        let root = Path::new(&drive);
        if !root.exists() {
            continue;
        }
        for pattern in DIR_PATTERNS {
            out.extend(game_dirs_under(root.join(pattern)));
        }
    }
    out
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    #[test]
    fn channel_guess_by_platform_marker() {
        let base = std::env::temp_dir().join(format!(
            "apmanager-channel-guess-{}",
            std::process::id()
        ));
        let taptap_root = base.join("taptap").join("PC Games").join("593829");
        let official_root = base.join("AzurPromilia").join("AzurPromilia_Game");
        // 只建目录结构：guess_channel_id 只看祖先目录的平台特征
        let _ = std::fs::create_dir_all(&taptap_root);
        let _ = std::fs::create_dir_all(&official_root);
        assert_eq!(guess_channel_id(&taptap_root), "taptap");
        assert_eq!(guess_channel_id(&official_root), "official");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn official_launcher_in_version_directory() {
        let base = std::env::temp_dir().join(format!(
            "apmanager-launcher-discovery-{}",
            std::process::id()
        ));
        let game_root = base.join("AzurPromilia_Game");
        let launcher = base.join("1.0.2.2").join("launcher.exe");
        if std::fs::create_dir_all(&game_root).is_err()
            || std::fs::create_dir_all(launcher.parent().unwrap()).is_err()
        {
            return;
        }
        if std::fs::write(&launcher, b"fixture").is_err() {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }

        let found = find_official_launcher(&game_root, channel_by_id("official"));
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(found, Some(launcher), "应发现版本目录中的官方 launcher.exe");
    }

    /// 进程名必须精确匹配：启动器进程不算游戏
    ///
    /// sysinfo 的 `processes_by_name` 是**子串匹配**，曾经用 `"nshm"` 导致
    /// 「启动器一起来就报游戏已启动」，随后去注入启动器进程（`Inject` 返回 100）。
    #[test]
    fn process_match_is_exact() {
        let ping = Path::new("C:\\Windows\\System32\\ping.exe");
        // 机器上正跑着真游戏时不动它，避免误杀 / 误判
        if !ping.is_file() || is_game_running() {
            return;
        }

        let dir = std::env::temp_dir().join(format!("apmanager-proc-match-{}", std::process::id()));
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        // 用系统 ping.exe 改名成目标进程名，起一个能活 20 秒的进程
        let spawn_copy = |name: &str| -> Option<std::process::Child> {
            let exe = dir.join(name);
            std::fs::copy(ping, &exe).ok()?;
            Command::new(&exe)
                .args(["-n", "20", "127.0.0.1"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        };

        // 1) 启动器进程：不算游戏，但要算启动器
        let Some(mut launcher) = spawn_copy("TapTap.exe") else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        std::thread::sleep(Duration::from_millis(700));
        let matched_launcher = find_game_pid();
        let launcher_running = is_launcher_running(channel_by_id("taptap"));
        let _ = launcher.kill();
        let _ = launcher.wait();

        // 2) 游戏进程：必须命中，且 pid 对得上
        let Some(mut game) = spawn_copy(GAME_EXE) else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        let game_id = game.id();
        std::thread::sleep(Duration::from_millis(700));
        let matched_game = find_game_pid();
        let game_running = is_game_running();
        let _ = game.kill();
        let _ = game.wait();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(matched_launcher, None, "TapTap.exe 被误判成游戏进程");
        assert!(launcher_running, "TapTap.exe 应被识别为启动器");
        assert_eq!(matched_game, Some(game_id), "AzurPromilia.exe 应被识别为游戏进程");
        assert!(game_running);
    }
}
