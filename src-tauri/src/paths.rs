use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use tauri::{AppHandle, Manager};

/// APMI 运行时目录（`d3dx.ini` / `Mods` / `ShaderFixes` / `Core` 直接放在这里）
///
/// 与 3DMigoto / XXMI 等工具装好后的结构一致，不再套一层 `Loader`。
/// 默认 `<数据根>\APMI`，可在设置里指到任意位置（如 `E:\MOD\APMI`），
/// 也可以直接指向已经安装好的 APMI 目录；运行时可变，因此用 `RwLock`。
static APMI_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

/// 应用数据根目录（`<安装目录>\data` 或 `%APPDATA%\APManager`），只解析一次
static DATA_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// 应用数据目录：
/// - 安装版优先 `<exe 同级>\data`，让 Mods / ShaderFixes / 配置都跟着安装目录走
/// - 开发期（debug 构建）或安装目录不可写（如 perMachine 装进 Program Files）时，
///   回退 `%APPDATA%\APManager`
///
/// 首次切到便携目录时会把 `%APPDATA%\APManager` 里的旧数据搬过去，见 [`migrate_legacy`]。
pub fn config_dir(app: &AppHandle) -> PathBuf {
    if let Some(root) = DATA_ROOT.get() {
        return root.clone();
    }
    let legacy = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default());
    let root = match portable_data_dir() {
        Some(dir) => {
            for line in migrate_legacy(&legacy, &dir) {
                eprintln!("[apmanager] {}", line);
            }
            dir
        }
        None => legacy,
    };
    let _ = std::fs::create_dir_all(&root);
    let _ = DATA_ROOT.set(root.clone());
    root
}

/// 便携数据目录：`<exe 目录>\data`。
/// 开发期沿用 `%APPDATA%`，避免把运行数据写进 target 目录；目录不可写时返回 None。
fn portable_data_dir() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        return None;
    }
    let dir = std::env::current_exe().ok()?.parent()?.join("data");
    if !dir_writable(&dir) {
        return None;
    }
    Some(dir)
}

/// 目录可写探测：创建目录并试写一个探针文件
fn dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".apmanager-write-test");
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 首次启用便携目录时，把 `%APPDATA%\APManager` 的旧数据搬过来：
/// 先复制（逐个文件校验失败即整体放弃），全部成功后再删旧目录，避免搬一半丢数据。
fn migrate_legacy(legacy: &Path, target: &Path) -> Vec<String> {
    let mut log: Vec<String> = Vec::new();
    if !legacy.is_dir() || legacy == target {
        return log;
    }
    // 目标里已经有数据就不再迁移，防止覆盖用户后续的改动
    if target.join("Loader").is_dir()
        || target.join("APMI").is_dir()
        || target.join("config.json").is_file()
    {
        return log;
    }

    let legacy_loader = legacy.join("Loader");
    if legacy_loader.is_dir() {
        let dst = target.join("Loader");
        match sync_dir(&legacy_loader, &dst) {
            Ok(files) => match std::fs::remove_dir_all(&legacy_loader) {
                Ok(()) => log.push(format!(
                    "已将 {} 个加载器 / Mod 文件迁移到 {}",
                    files.len(),
                    dst.display()
                )),
                Err(e) => log.push(format!(
                    "已复制到 {}，但清理旧目录失败（不影响使用）: {}",
                    dst.display(),
                    e
                )),
            },
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dst);
                log.push(format!("迁移旧数据失败，继续使用 %APPDATA%: {}", e));
            }
        }
    }

    for name in ["config.json", "state.json"] {
        let from = legacy.join(name);
        if from.is_file() && std::fs::copy(&from, target.join(name)).is_ok() {
            let _ = std::fs::remove_file(&from);
        }
    }

    // 搬空后旧目录若为空则顺手删掉，别在 C 盘留个空壳（非空时 remove_dir 会失败，安全）
    let _ = std::fs::remove_dir(legacy);
    log
}

pub fn config_file(app: &AppHandle) -> PathBuf {
    config_dir(app).join("config.json")
}

/// 默认 APMI 目录：`<数据根>\APMI`
pub fn default_apmi_dir(app: &AppHandle) -> PathBuf {
    config_dir(app).join("APMI")
}

/// 当前 APMI 目录：注入式加载的关键是 `d3dx.ini` 里的 `include_recursive = Mods`、
/// `override_directory=ShaderFixes` 都相对 ini，因此 Mods 始终在 APMI 目录下。
///
/// 目录可配置（设置页切换），运行时用读写锁保存；初始化前被调用时退回
/// exe 同级目录，避免在源码目录里长出脏目录。
pub fn apmi_dir() -> PathBuf {
    if let Ok(guard) = APMI_DIR.read() {
        if let Some(dir) = guard.as_ref() {
            return dir.clone();
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("APMI")))
        .unwrap_or_else(|| PathBuf::from("APMI"))
}

/// 初始化 APMI 目录（启动时调用一次），并返回该目录
///
/// 顺序：
/// 1. 未配置自定义目录时，把旧版 `<数据根>\Loader` 迁移成 `<数据根>\APMI`
/// 2. 配置了自定义目录（安装版可选任意盘）则直接使用
/// 3. 补齐 `Mods` / `ShaderFixes` 骨架
pub fn init_apmi_dir(app: &AppHandle) -> PathBuf {
    let data = config_dir(app);
    let configured = crate::config::load(app)
        .apmi_dir
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());

    let dir = match configured {
        Some(path) => path,
        None => {
            let target = data.join("APMI");
            let legacy = data.join("Loader");
            for line in migrate_loader_dir(&legacy, &target) {
                eprintln!("[apmanager] {}", line);
            }
            // 迁移失败时继续用旧目录，避免用户 Mods 失联
            if !target.is_dir() && legacy.is_dir() {
                legacy
            } else {
                target
            }
        }
    };
    let _ = prepare_apmi_dir(&dir);
    if let Ok(mut guard) = APMI_DIR.write() {
        *guard = Some(dir.clone());
    }
    dir
}

/// 准备 APMI 目录骨架：目录本身 + `Mods` / `ShaderFixes`
pub fn prepare_apmi_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("创建 APMI 目录失败 {}: {}", dir.display(), e))?;
    for sub in ["Mods", "ShaderFixes"] {
        std::fs::create_dir_all(dir.join(sub))
            .map_err(|e| format!("创建 {} 失败: {}", sub, e))?;
    }
    Ok(())
}

/// 切换 APMI 目录（`None` = 回到默认目录），返回实际生效的目录
///
/// 只做校验与骨架创建，不搬动已有 Mods：指向已安装的 APMI 目录时原地接管。
pub fn switch_apmi_dir(app: &AppHandle, dir: Option<&str>) -> Result<PathBuf, String> {
    let target = match dir.map(|d| d.trim()).filter(|d| !d.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => default_apmi_dir(app),
    };
    if !target.is_absolute() {
        return Err("请选择绝对路径".to_string());
    }
    if target.exists() && !target.is_dir() {
        return Err(format!("{} 不是目录", target.display()));
    }
    prepare_apmi_dir(&target)?;
    // 写权限探测：切换后要能建角色目录、写入运行时
    let probe = target.join(".apmanager-write-test");
    if let Err(e) = std::fs::File::create(&probe) {
        return Err(format!("目录不可写 {}: {}", target.display(), e));
    }
    let _ = std::fs::remove_file(&probe);

    if let Ok(mut guard) = APMI_DIR.write() {
        *guard = Some(target.clone());
    }
    Ok(target)
}

/// 旧版 `<数据根>\Loader` → `<数据根>\APMI`：
/// 目标不存在时直接改名；目标已存在时只补搬缺失项，同名项保留目标里的
fn migrate_loader_dir(legacy: &Path, target: &Path) -> Vec<String> {
    let mut log: Vec<String> = Vec::new();
    if !legacy.is_dir() || legacy == target {
        return log;
    }
    if !target.exists() {
        match std::fs::rename(legacy, target) {
            Ok(()) => log.push(format!(
                "已将 APMI 目录从 {} 迁移到 {}",
                legacy.display(),
                target.display()
            )),
            Err(e) => log.push(format!(
                "迁移旧 APMI 目录失败，继续使用 {}: {}",
                legacy.display(),
                e
            )),
        }
        return log;
    }

    let mut moved = 0;
    let mut skipped = 0;
    merge_missing(legacy, target, &mut moved, &mut skipped);
    if moved > 0 {
        log.push(format!(
            "已把旧 APMI 目录里的 {} 个文件 / 文件夹合并到 {}",
            moved,
            target.display()
        ));
    }
    if skipped > 0 {
        log.push(format!(
            "旧 APMI 目录里有 {} 个同名项未迁移（保留新目录中的版本）",
            skipped
        ));
    }
    remove_empty_dirs(legacy);
    log
}

/// 递归补搬缺失项：目标已有同名项时跳过（目录会继续往下比对）
fn merge_missing(src: &Path, dst: &Path, moved: &mut usize, skipped: &mut usize) {
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let dest = dst.join(entry.file_name());
        if dest.exists() {
            if path.is_dir() && dest.is_dir() {
                merge_missing(&path, &dest, moved, skipped);
            } else {
                *skipped += 1;
            }
            continue;
        }
        if std::fs::rename(&path, &dest).is_ok() {
            *moved += 1;
        } else {
            *skipped += 1;
        }
    }
}

/// 自底向上删除空目录（有内容时保留）
fn remove_empty_dirs(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                remove_empty_dirs(&path);
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// 加载器目录（与 APMI 目录相同：两者必须是同一个可写目录，
/// 否则注入的 DLL 与 d3dx.ini 会分家，3DMigoto 找不到配置）
pub fn loader_dir(_app: &AppHandle) -> PathBuf {
    apmi_dir()
}

/// 工作目录里的加载器文件是否齐全（运行时由 [`crate::apmi`] 下载安装）
pub fn loader_files_ready() -> bool {
    let dir = apmi_dir();
    LOADER_FILES.iter().all(|file| dir.join(file).is_file())
}

/// APMI 运行时所需文件（3DMigoto fork，含 APMIv1 API）
///
/// 注意：注入器（原 h3dloader.dll）已改为 APManager 内置原生实现，不再分发；
/// 也不含 `d3dcompiler_46.dll` 与 `3dmloader.dll`（NSMMI 遗留）、bo3b 原版
/// 3DMigoto——APMI 框架的 `namespace = APMIv1` API 依赖本 fork 构建。
const LOADER_FILES: [&str; 3] = [
    "d3d11.dll",
    "d3dcompiler_47.dll",
    "d3dx.ini",
];

/// 清理旧版随包资源遗留在工作目录里的文件：
/// - `Core\EFMI`：APMI 框架 fork 自 EFMI 后废弃
/// - `h3dloader.dll`：注入器已内置原生实现
pub fn cleanup_legacy_loader(dir: &Path) -> Vec<String> {
    let mut log: Vec<String> = Vec::new();

    let legacy_efmi = dir.join("Core").join("EFMI");
    if legacy_efmi.is_dir() {
        match std::fs::remove_dir_all(&legacy_efmi) {
            Ok(()) => log.push("已清理旧版 Core\\EFMI 框架（已迁移为 Core\\APMI）".to_string()),
            Err(e) => log.push(format!("清理旧 Core\\EFMI 失败（不影响运行）: {}", e)),
        }
    }

    let legacy_h3d = dir.join("h3dloader.dll");
    if legacy_h3d.is_file() {
        match std::fs::remove_file(&legacy_h3d) {
            Ok(()) => log.push("已清理旧版 h3dloader.dll（注入器已内置原生实现）".to_string()),
            Err(e) => log.push(format!("清理旧 h3dloader.dll 失败（不影响运行）: {}", e)),
        }
    }

    log
}

/// 递归同步目录：复制缺失或大小不一致的文件（绝不删除工作目录里的用户文件）
fn sync_dir(src: &Path, dst: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("创建目录失败 {}: {}", dst.display(), e))?;
    let mut copied: Vec<String> = Vec::new();
    let entries =
        std::fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {}", src.display(), e))?;
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copied.extend(sync_dir(&from, &to)?);
        } else {
            let same = to
                .metadata()
                .ok()
                .zip(from.metadata().ok())
                .map(|(a, b)| a.len() == b.len())
                .unwrap_or(false);
            if same {
                continue;
            }
            let name = to.to_string_lossy().to_string();
            std::fs::copy(&from, &to)
                .map_err(|e| format!("准备 {} 失败: {}", name, e))?;
            copied.push(name);
        }
    }
    Ok(copied)
}

/// APMI 运行时不再随安装包分发，由 [`crate::apmi`] 从 GitHub Release 下载到
/// 工作目录；因此这里不再需要定位随包 Resources 目录。

#[cfg(test)]
mod tests {
    use super::*;

    /// 首次切到便携目录：Loader（含 Mods）与 config.json 都要搬过去，旧目录清空；
    /// 目标已有数据时不再重复迁移
    #[test]
    fn migrate_legacy_moves_loader_and_config() {
        let base = std::env::temp_dir().join(format!("apmanager-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let legacy = base.join("roaming");
        let target = base.join("data");

        std::fs::create_dir_all(legacy.join("Loader").join("Mods").join("角色_佩佩")).unwrap();
        std::fs::write(legacy.join("Loader").join("Mods").join("角色_佩佩").join("model.ini"), b"m")
            .unwrap();
        std::fs::write(legacy.join("Loader").join("d3dx.ini"), b"ini").unwrap();
        std::fs::write(legacy.join("config.json"), b"{}").unwrap();
        std::fs::create_dir_all(&target).unwrap();

        let log = migrate_legacy(&legacy, &target);
        assert!(!log.is_empty());
        assert!(target
            .join("Loader")
            .join("Mods")
            .join("角色_佩佩")
            .join("model.ini")
            .is_file());
        assert!(target.join("Loader").join("d3dx.ini").is_file());
        assert!(target.join("config.json").is_file());
        assert!(!legacy.join("Loader").exists());
        assert!(!legacy.join("config.json").exists());

        // 目标已有数据：保持原样，不覆盖、不搬新文件
        std::fs::create_dir_all(legacy.join("Loader")).unwrap();
        std::fs::write(legacy.join("Loader").join("later.txt"), b"later").unwrap();
        assert!(migrate_legacy(&legacy, &target).is_empty());
        assert!(!target.join("Loader").join("later.txt").exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    /// 旧布局 `<数据根>\Loader` 迁到 `<数据根>\APMI`；
    /// 目标已存在时只补搬缺失项，同名项保留新目录里的版本
    #[test]
    fn legacy_loader_layout_becomes_apmi_dir() {
        let base = std::env::temp_dir().join(format!("apmanager-apmi-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        // 目标不存在：整目录改名
        let data = base.join("data");
        let legacy = data.join("Loader");
        std::fs::create_dir_all(legacy.join("Mods").join("寒悠悠")).unwrap();
        std::fs::write(legacy.join("d3dx.ini"), b"ini").unwrap();
        let target = data.join("APMI");
        let log = migrate_loader_dir(&legacy, &target);
        assert!(!log.is_empty());
        assert!(target.join("d3dx.ini").is_file());
        assert!(target.join("Mods").join("寒悠悠").is_dir());
        assert!(!legacy.exists());

        // 目标已存在：同名文件保留目标里的，缺失项（含子目录）搬过去
        std::fs::create_dir_all(legacy.join("Mods").join("露米")).unwrap();
        std::fs::write(legacy.join("d3dx.ini"), b"old-ini").unwrap();
        assert!(migrate_loader_dir(&legacy, &target)
            .iter()
            .any(|line| line.contains("合并")));
        assert_eq!(std::fs::read(target.join("d3dx.ini")).unwrap(), b"ini");
        assert!(target.join("Mods").join("露米").is_dir());
        assert!(!legacy.join("Mods").join("露米").exists());
        assert!(legacy.join("d3dx.ini").is_file());

        // 骨架创建：Mods / ShaderFixes 必须存在
        let fresh = base.join("fresh");
        prepare_apmi_dir(&fresh).unwrap();
        assert!(fresh.join("Mods").is_dir());
        assert!(fresh.join("ShaderFixes").is_dir());

        let _ = std::fs::remove_dir_all(&base);
    }
}
