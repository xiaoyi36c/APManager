//! 3DMigoto 注入（进程注入，**不改动游戏目录**）
//!
//! 加载器全部留在 APManager 侧的工作目录（`.../APManager/Loader`），
//! 由内置原生注入器（[`crate::injector`]，SSMT4 验证过的注入语义）把
//! `d3d11.dll` 送进游戏进程：
//!
//! | 方式 | 时机 | 说明 |
//! | --- | --- | --- |
//! | Direct | 进程一出现立即注入 | 远程线程 `LoadLibraryW`，kernel32 就绪后马上执行 |
//! | Hook | 已移除 | 配置遗留的 `hook` 解析为 Direct 行为 |
//!
//! - 启动前 [`prepare`]：就绪检查
//! - 主线程放行后 [`inject_into`]：立即注入；首进程秒退换代时由
//!   [`confirm`] 的快速轮询追赶新进程
//! - 启动器/手动模式下 [`confirm`]：按当前方式等游戏进程出现并注入
//! - 取消 [`stop`]：只清注入状态（dll 随游戏进程退出卸载）
//! - 旧版本（拷贝代理 dll）留下的残留由 [`cleanup_legacy`] 清掉
//!
//! **注入时序（2026-11-27 官网版实测）**：反作弊句柄保护在进程诞生约 1 秒后上线，
//! 注入必须抢在窗口内；「等 UnityPlayer 就绪再注入」会整段错过窗口
//! （首进程秒退后干等 15s+10s，追到换代进程时只剩拒绝访问）。
//! SSMT4 在同版本上进程出现后 ~1s 内注入成功且 EFMI 正常渲染。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::game;
use crate::injector::{self, InjectMode};

/// 待注入的加载器 dll
pub const LOADER_DLL: &str = "d3d11.dll";

/// 单次远程注入的超时（秒）
///
/// 健康进程的 kernel32 毫秒级就绪；超时短一些，首进程秒退换代时能尽快
/// 转入追赶下一个进程（追赶窗口总共约 1s，见 [`confirm`]）。
const INJECT_TIMEOUT_SECS: u32 = 3;

/// 注入追赶窗口（秒）：新进程只在诞生约 1s 内可注入，轮询间隔必须足够小
pub const CHASE_SECS: u64 = 30;

/// 旧版方案会放进游戏目录的加载器文件
const LEGACY_FILES: [&str; 4] = [
    "d3d11.dll",
    "d3dcompiler_46.dll",
    "d3dcompiler_47.dll",
    "d3dx.ini",
];

/// 旧版的注入记录 / 备份目录
const APMANAGER_DIR: &str = "_APManager";

/// 已注入成功的游戏进程 pid（0 = 未注入）
///
/// 记 pid 而不是布尔值：直接启动失败换成启动器拉起时，旧进程的注入状态
/// 不能算到新进程头上。
static INJECTED_PID: AtomicU32 = AtomicU32::new(0);

/// 后台看护的代次：每次 prepare / stop 自增，旧看护线程据此自行退出
static WATCH_GEN: AtomicU64 = AtomicU64::new(0);

/// 后台看护最长等多久（启动器模式下用户可能很久才点「开始游戏」）
const WATCH_MAX_SECS: u64 = 600;

/// 当前是否已注入成功（且注入的正是现在跑着的这个游戏进程）
pub fn is_active() -> bool {
    let pid = INJECTED_PID.load(Ordering::Relaxed);
    pid != 0 && game::find_game_pid() == Some(pid)
}

/// 最近一次成功注入的 pid（0 = 未注入）
pub fn injected_pid() -> u32 {
    INJECTED_PID.load(Ordering::Relaxed)
}

/// 启动前：就绪检查
pub fn prepare(loader_dir: &Path, mode: InjectMode) -> Result<Vec<String>, String> {
    if game::is_game_running() {
        return Err("游戏正在运行，无法注入加载器，请先退出游戏".to_string());
    }
    let dll_path = loader_dir.join(LOADER_DLL);
    if !dll_path.is_file() {
        return Err(format!("缺少待注入的加载器: {}", dll_path.display()));
    }

    INJECTED_PID.store(0, Ordering::Relaxed);
    WATCH_GEN.fetch_add(1, Ordering::Relaxed);

    let mode_text = match mode {
        InjectMode::Direct | InjectMode::Hook => "Direct（原生远程线程）",
    };
    Ok(vec![
        format!("注入器已就绪（{}，内置后端）", mode_text),
        "游戏目录不落任何文件，加载器在游戏进程出现后注入".to_string(),
    ])
}

/// Direct：注入到指定进程
///
/// SSMT4 实测语义：进程一出现就注入（3DMigoto 的 d3d11 包装 dll 在
/// `DllMain` 挂钩，不依赖 Unity 模块；等 UnityPlayer 就绪反而会错过
/// 反作弊句柄保护上线前的窗口）。kernel32 就绪检查在注入器内部完成。
pub fn inject_into(loader_dir: &Path, pid: u32) -> Result<String, String> {
    let dll_path = loader_dir.join(LOADER_DLL);
    t_debug(&format!("开始注入 pid={pid}"));
    injector::inject_native(pid, &dll_path, (INJECT_TIMEOUT_SECS as u64) * 1000)?;
    INJECTED_PID.store(pid, Ordering::Relaxed);
    t_debug(&format!("注入成功 pid={pid}"));
    Ok(format!(
        "已注入 3DMigoto（Direct，目标 pid={}，加载器 {}）",
        pid,
        dll_path.display()
    ))
}

/// 关键路径耗时日志（stderr；dev 控制台与探针测试可见）
fn t_debug(msg: &str) {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let t0 = T0.get_or_init(Instant::now);
    eprintln!("[inject +{:.3}s] {}", t0.elapsed().as_secs_f64(), msg);
}

/// 等游戏进程出现并注入（追赶窗口轮询 100ms：新进程只在诞生 ~1s 内可注入）
///
/// 首进程秒退换代时也能追上：死掉的 pid 会从进程快照里消失，
/// 循环自然转投新出现的 pid。
pub fn confirm(loader_dir: &Path, _mode: InjectMode, timeout_secs: u64) -> Vec<String> {
    let mut log: Vec<String> = Vec::new();
    if is_active() {
        log.push("3DMigoto 已注入，Mods 已生效".to_string());
        return log;
    }

    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    let mut seen = false;
    let mut attempts = 0u32;
    let mut last_error: Option<(u32, String)> = None;

    loop {
        if let Some(pid) = game::find_game_pid() {
            if !seen {
                log.push(format!("检测到游戏进程（pid={}），开始注入 3DMigoto", pid));
                seen = true;
            }
            match inject_into(loader_dir, pid) {
                Ok(line) => {
                    log.push(line);
                    log.push("3DMigoto 注入成功，Mods 已生效".to_string());
                    return log;
                }
                Err(e) => {
                    attempts += 1;
                    t_debug(&format!("注入失败（pid={pid}，第 {attempts} 次）: {e}"));
                    last_error = Some((pid, e));
                }
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    match last_error {
        Some((pid, err)) => {
            log.push(format!(
                "注入失败: {}（目标 pid={}，共尝试 {} 次）",
                err, pid, attempts
            ));
            if game::find_game_pid() == Some(pid) {
                log.push(
                    "游戏仍在运行但注入未成功：可能被反作弊拦截，或注入时机太晚"
                        .to_string(),
                );
            } else {
                log.push("游戏进程已退出，注入未完成".to_string());
            }
        }
        None => log.push(format!(
            "{} 秒内未检测到游戏进程（{}），未注入 3DMigoto",
            timeout_secs,
            game::GAME_EXE
        )),
    }
    log
}

/// 后台看护：等 `AzurPromilia.exe` 出现就注入
///
/// 启动器模式下 APManager 只能把启动器拉起来，游戏要等用户点「开始游戏」才出现，
/// 可能超出 `wait_for_game` 的等待窗口；这里继续盯最多 [`WATCH_MAX_SECS`] 秒。
pub fn watch_and_inject(loader_dir: PathBuf, _mode: InjectMode) {
    let gen = WATCH_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(WATCH_MAX_SECS);

        while Instant::now() < deadline {
            if WATCH_GEN.load(Ordering::Relaxed) != gen || is_active() {
                return;
            }
            if let Some(pid) = game::find_game_pid() {
                match inject_into(&loader_dir, pid) {
                    Ok(line) => {
                        eprintln!("[apmanager] {}", line);
                        return;
                    }
                    Err(e) => eprintln!("[apmanager] {}", e),
                }
            }
            // 新进程只在诞生 ~1s 内可注入，轮询必须快
            std::thread::sleep(Duration::from_millis(100));
        }
    });
}

/// 取消注入
///
/// 已注入的 `d3d11.dll` 无法从游戏进程里撤出，只能随游戏退出一起卸载，
/// 这里只清注入状态，并让后台看护线程退出。
pub fn stop() -> Vec<String> {
    INJECTED_PID.store(0, Ordering::Relaxed);
    WATCH_GEN.fetch_add(1, Ordering::Relaxed);
    vec!["已停止注入状态（加载器随游戏退出自动卸载）".to_string()]
}

/// 游戏目录里是否残留旧版加载器（`d3dx.ini` 是 3DMigoto 独有文件）
pub fn has_resident_files(game_root: &Path) -> bool {
    game_root.join("d3dx.ini").is_file()
}

/// 清理旧版本拷进游戏目录的加载器与注入记录
pub fn cleanup_legacy(game_root: &Path) -> Vec<String> {
    let mut log: Vec<String> = Vec::new();
    for file in LEGACY_FILES {
        let path = game_root.join(file);
        if path.is_file() && fs::remove_file(&path).is_ok() {
            log.push(format!("已从游戏目录撤出 {}", file));
        }
    }
    let old = game_root.join(APMANAGER_DIR);
    if old.is_dir() && fs::remove_dir_all(&old).is_ok() {
        log.push("已清理旧版注入记录 _APManager\\".to_string());
    }
    log
}
