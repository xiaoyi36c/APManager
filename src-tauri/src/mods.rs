use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

const DISABLED_PREFIX: &str = "DISABLED_";

/// 默认角色目录（前置「角色_」+ promilia.wiki 角色图鉴中文名，与前端 src/lib/characters.ts 保持一致）。
/// 准备 Mods 时铺好 `Mods\角色_<角色名>\` 二级目录，mod 按角色归档。
pub const CHARACTER_FOLDERS: [&str; 25] = [
    "角色_星临者（女）",
    "角色_星临者（男）",
    "角色_寒悠悠",
    "角色_洛卿",
    "角色_芃芃",
    "角色_佩佩",
    "角色_涂山小玉",
    "角色_兰香子",
    "角色_莉莉",
    "角色_红宝石",
    "角色_源千代",
    "角色_西芙莉雅",
    "角色_米砂",
    "角色_阿比",
    "角色_忒拉拉",
    "角色_璐璐卡",
    "角色_米蒂",
    "角色_卡塔露",
    "角色_末音",
    "角色_夏儿",
    "角色_法兰塔",
    "角色_姬瑟贝露",
    "角色_艾妮丝",
    "角色_枫糖",
    "角色_诺诺",
];

/// 在 Mods 下创建缺失的角色目录，返回本次新建的数量
pub fn ensure_character_dirs(mods_root: &Path) -> usize {
    let mut created = 0;
    for name in CHARACTER_FOLDERS {
        let dir = mods_root.join(name);
        if !dir.is_dir() && fs::create_dir_all(&dir).is_ok() {
            created += 1;
        }
    }
    created
}

/// 清理旧版无前缀的纯中文名角色目录（仅当目录为空时移除，避免侧栏出现重复条目）
pub fn cleanup_legacy_character_dirs(mods_root: &Path) -> usize {
    let mut removed = 0;
    for name in CHARACTER_FOLDERS {
        // 剥掉「角色_」前缀得到旧目录名
        let legacy = match name.strip_prefix("角色_") {
            Some(rest) => rest,
            None => continue,
        };
        let dir = mods_root.join(legacy);
        let is_empty_dir = dir.is_dir()
            && fs::read_dir(&dir)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false);
        if is_empty_dir && fs::remove_dir(&dir).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Mods / ShaderFixes 都在 APManager 侧的工作目录里（注入式加载，游戏目录零文件），
/// 因此这里忽略传入的游戏目录，统一指向 3Dm 工作目录
fn work_dir(_game_root: &Path) -> PathBuf {
    crate::paths::d3m_dir()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    /// 相对 Mods 目录的路径（POSIX 分隔符）
    pub name: String,
    /// 文件绝对路径
    pub path: String,
    pub enabled: bool,
    pub size: u64,
}

/// 列出工作目录 Mods 下所有 .ini（递归），停用 = DISABLED_ 前缀
pub fn list_mods(game_root: &Path) -> Result<Vec<ModInfo>, String> {
    let root = work_dir(game_root).join("Mods");
    if !root.is_dir() {
        return Ok(Vec::new());
    }

    let mut items: Vec<ModInfo> = Vec::new();
    collect_mods(&root, &root, &mut items)?;
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(items)
}

fn collect_mods(dir: &Path, root: &Path, out: &mut Vec<ModInfo>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("读取目录失败 {}: {}", dir.display(), e))?;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_mods(&path, root, out)?;
            continue;
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("ini"))
            != Some(true)
        {
            continue;
        }

        let file_name = entry.file_name().to_string_lossy().to_string();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);

        out.push(ModInfo {
            enabled: !file_name.starts_with(DISABLED_PREFIX),
            name: relative,
            path: path.to_string_lossy().to_string(),
            size,
        });
    }

    Ok(())
}

/// 列出 Mods 下的一级目录名（含空目录）：
/// 用户手动新建的目录即使还没有 mod，也要能在侧栏显示
pub fn list_folders(game_root: &Path) -> Vec<String> {
    let root = work_dir(game_root).join("Mods");
    let mut names: Vec<String> = Vec::new();
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                names.push(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    names
}

/// 切换单个 mod 的启用状态（重命名加/去 DISABLED_ 前缀）
pub fn toggle_mod(game_root: &Path, name: &str) -> Result<Vec<ModInfo>, String> {
    let relative = name.replace('/', "\\");
    let target = work_dir(game_root).join("Mods").join(&relative);

    if !target.is_file() {
        return Err(format!("未找到 mod 文件: {}", name));
    }

    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| "文件名无效".to_string())?;
    let enabled = !file_name.starts_with(DISABLED_PREFIX);

    let new_file_name = if enabled {
        format!("{}{}", DISABLED_PREFIX, file_name)
    } else {
        file_name
            .strip_prefix(DISABLED_PREFIX)
            .unwrap_or(&file_name)
            .to_string()
    };

    let parent = target
        .parent()
        .ok_or_else(|| "路径无效".to_string())?
        .to_path_buf();
    let new_path = parent.join(&new_file_name);

    if new_path.exists() {
        return Err(format!("目标文件已存在: {}", new_file_name));
    }

    fs::rename(&target, &new_path)
        .map_err(|e| format!("重命名 {} 失败: {}", file_name, e))?;

    list_mods(game_root)
}

/// 打开系统文件管理器（Windows 使用 explorer，其他平台交给 opener 插件）
pub fn mods_dir(game_root: &Path) -> PathBuf {
    work_dir(game_root).join("Mods")
}

pub fn shaderfixes_dir(game_root: &Path) -> PathBuf {
    work_dir(game_root).join("ShaderFixes")
}
