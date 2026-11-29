use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

const DISABLED_PREFIX: &str = "DISABLED_";

/// 目录名前置分类（与前端 src/lib/characters.ts 的 FOLDER_PREFIXES 保持一致）
const FOLDER_PREFIXES: [&str; 4] = ["角色", "场景", "武器", "特效"];

/// 默认角色目录（promilia.wiki 角色图鉴中文名，与前端 src/lib/characters.ts 保持一致）。
/// 直接以角色名作为 `Mods\<角色名>\`，不再加「角色_」前缀。
pub const CHARACTER_FOLDERS: [&str; 26] = [
    "星临者（女）",
    "星临者（男）",
    "寒悠悠",
    "洛卿",
    "芃芃",
    "佩佩",
    "涂山小玉",
    "兰香子",
    "莉莉",
    "红宝石",
    "源千代",
    "西芙莉雅",
    "米砂",
    "阿比",
    "忒拉拉",
    "璐璐卡",
    "米蒂",
    "卡塔露",
    "末音",
    "夏儿",
    "法兰塔",
    "姬瑟贝露",
    "艾妮丝",
    "枫糖",
    "诺诺",
    "露米",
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

/// 旧目录名对应的新目录名（保留 DISABLED 前缀）：`角色_X` → `X`，`DISABLED_角色_X` → `DISABLED_X`
fn migrated_dir_name(name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix("角色_") {
        return (!rest.is_empty()).then(|| rest.to_string());
    }
    if !has_disabled_prefix(name) {
        return None;
    }
    let rest = strip_disabled_prefix(name).strip_prefix("角色_")?;
    (!rest.is_empty()).then(|| format!("{}_{}", DISABLED_HEAD, rest))
}

/// 把旧版 `角色_<名字>` 目录迁移为 `<名字>`（目标已存在时合并子项），返回迁移数量
pub fn migrate_character_dirs(mods_root: &Path) -> usize {
    let Ok(entries) = fs::read_dir(mods_root) else {
        return 0;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| Some(entry.file_name().to_string_lossy().to_string()))
        .collect();
    names.sort();

    let mut migrated = 0;
    for name in names {
        let Some(target_name) = migrated_dir_name(&name) else {
            continue;
        };
        let source = mods_root.join(&name);
        let target = mods_root.join(&target_name);

        if !target.exists() {
            if fs::rename(&source, &target).is_ok() {
                migrated += 1;
            }
            continue;
        }
        if !target.is_dir() {
            continue;
        }

        let Ok(children) = fs::read_dir(&source) else {
            continue;
        };
        let mut moved = true;
        for child in children.flatten() {
            let path = child.path();
            let child_name = child.file_name().to_string_lossy().to_string();
            let dest = if target.join(&child_name).exists() {
                unique_path(&target, &child_name, path.is_dir())
            } else {
                target.join(&child_name)
            };
            if fs::rename(&path, &dest).is_err() {
                moved = false;
                break;
            }
        }
        if moved && fs::remove_dir(&source).is_ok() {
            migrated += 1;
        }
    }
    migrated
}

/// Mods / ShaderFixes 都在可配置的 APMI 目录里（注入式加载，游戏目录零文件），
/// 因此这里忽略传入的游戏目录，统一指向当前 APMI 目录
fn work_dir(_game_root: &Path) -> PathBuf {
    crate::paths::apmi_dir()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    /// 相对 Mods 目录的路径（POSIX 分隔符）：`角色_X/泳装A`
    pub name: String,
    /// 文件夹绝对路径
    pub path: String,
    pub enabled: bool,
    /// 文件夹递归总大小（含贴图、预览）
    pub size: u64,
    /// 递归 ini 数量（含变体备份，仅展示）
    pub ini_count: usize,
    /// Mod 文件夹一级目录里的任意一张图片（绝对路径），没有则为 None
    pub preview: Option<String>,
    /// 文件夹时间（unix 秒）：优先创建时间，拿不到时回退修改时间；仅用于「时间」排序展示
    pub created_at: Option<u64>,
}

/// 单条启停结果：带上方向，前端据此提示「已启用 / 已停用」
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModToggle {
    pub mods: Vec<ModInfo>,
    pub name: String,
    pub enabled: bool,
}

const DISABLED_HEAD: &str = "DISABLED";

fn has_disabled_prefix(name: &str) -> bool {
    name.len() >= DISABLED_HEAD.len()
        && name.is_char_boundary(DISABLED_HEAD.len())
        && name[..DISABLED_HEAD.len()].eq_ignore_ascii_case(DISABLED_HEAD)
}

/// 去掉 `DISABLED` 前缀及其后的一个分隔符（`_` / `-` / 空格）
fn strip_disabled_prefix(name: &str) -> &str {
    if !has_disabled_prefix(name) {
        return name;
    }
    let rest = &name[DISABLED_HEAD.len()..];
    rest.strip_prefix('_')
        .or_else(|| rest.strip_prefix('-'))
        .or_else(|| rest.strip_prefix(' '))
        .unwrap_or(rest)
}

/// 从 Mods 根到目标路径的每一段都不带 DISABLED 前缀才算启用
fn unit_enabled(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return true;
    };
    relative.components().all(|component| match component {
        Component::Normal(part) => !has_disabled_prefix(&part.to_string_lossy()),
        _ => true,
    })
}

/// 第一个带 DISABLED 前缀的上级目录名（不含单元自身）
fn disabled_ancestor(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let mut parts: Vec<String> = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    parts.pop()?;
    parts
        .into_iter()
        .find(|name| has_disabled_prefix(name))
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false)
}

/// 递归统计目录大小与 ini 数量（跳过符号链接，避免环）
/// Mod 预览图：只认 Mod 文件夹**一级目录**里的图片，不递归。
/// 有 `preview.*` 时优先用它，否则取文件名排序后的第一张，保证结果稳定。
const PREVIEW_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];

fn mod_preview(dir: &Path) -> Option<PathBuf> {
    let mut images: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| PREVIEW_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
                .unwrap_or(false)
        })
        .collect();
    if images.is_empty() {
        return None;
    }
    images.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    let preferred = images.iter().find(|path| {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .map(|stem| stem.eq_ignore_ascii_case("preview") || stem.to_ascii_lowercase().contains("preview"))
            .unwrap_or(false)
    });
    preferred.cloned().or_else(|| images.into_iter().next())
}

/// 文件夹时间（unix 秒）：优先创建时间（NTFS 有），拿不到回退修改时间。
/// 只用于「时间」排序展示，FAT32 等场景两者可能相等
fn dir_created_at(path: &Path) -> Option<u64> {
    let meta = fs::metadata(path).ok()?;
    let time = meta.created().or_else(|_| meta.modified()).ok()?;
    time.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|span| span.as_secs())
}

fn dir_stats(path: &Path) -> (u64, usize) {    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return (0, 0),
    };
    if meta.file_type().is_symlink() {
        return (0, 0);
    }
    if meta.is_file() {
        let ini = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("ini"))
            .unwrap_or(false);
        return (meta.len(), usize::from(ini));
    }

    let mut size = 0;
    let mut count = 0;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let (child_size, child_count) = dir_stats(&entry.path());
            size += child_size;
            count += child_count;
        }
    }
    (size, count)
}

/// 列出 Mods 下每个角色目录里的 Mod 文件夹（一个文件夹 = 一个 Mod）
pub fn list_mods(game_root: &Path) -> Result<Vec<ModInfo>, String> {
    list_mods_in(&mods_root(game_root))
}

fn list_mods_in(root: &Path) -> Result<Vec<ModInfo>, String> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }

    let mut items: Vec<ModInfo> = Vec::new();
    let groups =
        fs::read_dir(root).map_err(|e| format!("读取目录失败 {}: {}", root.display(), e))?;
    for group in groups.flatten() {
        let group_path = group.path();
        if !group_path.is_dir() || is_symlink(&group_path) {
            continue;
        }
        let entries = match fs::read_dir(&group_path) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() || is_symlink(&path) {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let (size, ini_count) = dir_stats(&path);
            items.push(ModInfo {
                name: relative,
                path: path.to_string_lossy().to_string(),
                enabled: unit_enabled(root, &path),
                size,
                ini_count,
                preview: mod_preview(&path).map(|p| p.to_string_lossy().to_string()),
                created_at: dir_created_at(&path),
            });
        }
    }
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(items)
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

/// 目录下的直接子目录（跳过符号链接）
fn child_dirs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("读取目录失败 {}: {}", dir.display(), e))?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && !is_symlink(&path) {
            dirs.push(path);
        }
    }
    Ok(dirs)
}

/// 生成改名计划：先检查全部冲突，再交给 apply_renames 执行
fn plan_states(items: &[(PathBuf, bool)]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut conflicts: Vec<String> = Vec::new();

    for (dir, enabled) in items {
        let file_name = dir
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .ok_or_else(|| "名称无效".to_string())?;
        let is_enabled = !has_disabled_prefix(&file_name);
        if is_enabled == *enabled {
            continue;
        }

        let next_name = if *enabled {
            strip_disabled_prefix(&file_name).to_string()
        } else {
            format!("{}{}", DISABLED_PREFIX, file_name)
        };
        if next_name.is_empty() {
            conflicts.push(format!("{} 无法还原名称", file_name));
            continue;
        }

        let parent = dir.parent().ok_or_else(|| "路径无效".to_string())?;
        plan.push((dir.clone(), parent.join(&next_name)));
    }

    for (source, target) in &plan {
        if !target.exists() {
            continue;
        }
        // 目标本身也在本次改名里、且会被移走时才不算冲突
        let will_move_away = plan.iter().any(|(from, _)| from == target);
        if !will_move_away {
            conflicts.push(format!(
                "{} ↔ {}",
                source
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default(),
                target
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default()
            ));
        }
    }

    if !conflicts.is_empty() {
        return Err(format!(
            "有 {} 项名称冲突，未做任何修改: {}",
            conflicts.len(),
            conflicts.join("; ")
        ));
    }

    let mut seen: HashSet<&PathBuf> = HashSet::new();
    for (_, target) in &plan {
        if !seen.insert(target) {
            return Err(format!("目标重复: {}", target.display()));
        }
    }
    Ok(plan)
}

/// 顺序执行改名；任一失败则逆序回滚已完成项
fn apply_renames(plan: Vec<(PathBuf, PathBuf)>) -> Result<(), String> {
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in plan {
        if let Err(error) = fs::rename(&from, &to) {
            let mut rollback_errors: Vec<String> = Vec::new();
            for (original, renamed) in done.iter().rev() {
                if let Err(rollback) = fs::rename(renamed, original) {
                    rollback_errors.push(format!("{}: {}", original.display(), rollback));
                }
            }
            let mut message = format!(
                "重命名 {} 失败: {}",
                from.file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default(),
                error
            );
            if !rollback_errors.is_empty() {
                message.push_str(&format!("；回滚失败: {}", rollback_errors.join(", ")));
            }
            return Err(message);
        }
        done.push((from, to));
    }
    Ok(())
}

/// 切换单个 Mod 的启用状态（只改文件夹名）
pub fn toggle_mod(game_root: &Path, name: &str) -> Result<ModToggle, String> {
    toggle_mod_in(&mods_root(game_root), name)
}

fn toggle_mod_in(root: &Path, name: &str) -> Result<ModToggle, String> {
    let target = mod_path_in(root, name)?;
    if !target.is_dir() {
        return Err(format!("未找到 Mod 文件夹: {}", name));
    }

    let currently_enabled = unit_enabled(root, &target);
    if !currently_enabled {
        if let Some(ancestor) = disabled_ancestor(root, &target) {
            return Err(format!("上级目录已停用: {}，请先恢复目录名", ancestor));
        }
    }

    let next_enabled = !currently_enabled;
    apply_renames(plan_states(&[(target, next_enabled)])?)?;
    Ok(ModToggle {
        mods: list_mods_in(root)?,
        name: name.to_string(),
        enabled: next_enabled,
    })
}

/// Mods 根目录（工作目录下的 Mods）
fn mods_root(game_root: &Path) -> PathBuf {
    work_dir(game_root).join("Mods")
}

/// 名称校验：拒绝空、保留名、Windows 非法字符、结尾点/空格
fn validate_name(name: &str, allow_sep: bool) -> Result<(), String> {
    if name.is_empty() {
        return Err("名称不能为空".to_string());
    }
    if name.chars().count() > 60 {
        return Err("名称过长（最多 60 个字符）".to_string());
    }
    if name == "." || name == ".." {
        return Err("名称为保留名称".to_string());
    }
    for ch in name.chars() {
        if ch.is_control() {
            return Err("名称不能包含控制字符".to_string());
        }
        match ch {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => {
                return Err(format!("名称不能包含字符 {}", ch));
            }
            '/' | '\\' if !allow_sep => {
                return Err("名称不能包含路径分隔符".to_string());
            }
            _ => {}
        }
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("名称不能以点或空格结尾".to_string());
    }
    Ok(())
}

/// 校验并返回 Mods 下的直接子目录（拒绝路径穿越）
fn safe_folder_in(root: &Path, folder: &str) -> Result<PathBuf, String> {
    let folder = folder.trim();
    validate_name(folder, false)?;
    let path = root.join(folder);
    if path.parent() != Some(root) {
        return Err("目录名无效".to_string());
    }
    Ok(path)
}

/// 目录名的前置分类（角色_ / 场景_ / 武器_ / 特效_），无前置返回 None
fn folder_prefix(folder: &str) -> Option<&'static str> {
    FOLDER_PREFIXES
        .into_iter()
        .find(|prefix| folder.starts_with(&format!("{}_", prefix)))
}

/// 新建目录名：角色直接使用名字，场景 / 武器 / 特效保留分类前缀
fn normalize_folder_name(name: &str, category: &str) -> String {
    let name = name.trim();
    // 旧习惯粘贴进来的「角色_」前缀自动去掉
    let name = name.strip_prefix("角色_").unwrap_or(name);
    let category = category.trim();
    if category == "场景" || category == "武器" || category == "特效" {
        if folder_prefix(name).is_some() {
            return name.to_string();
        }
        return format!("{}_{}", category, name);
    }
    name.to_string()
}

/// 解析 `角色目录/Mod 文件夹` 为绝对路径，拒绝绝对路径、`..` 与非常规层级
fn mod_path_in(root: &Path, name: &str) -> Result<PathBuf, String> {
    let rel = name.replace('\\', "/");
    let rel_path = Path::new(&rel);
    if rel_path.is_absolute() {
        return Err("路径无效".to_string());
    }

    let mut parts: Vec<String> = Vec::new();
    for component in rel_path.components() {
        match component {
            Component::Normal(part) => {
                let part = part.to_string_lossy().to_string();
                validate_name(&part, false)?;
                parts.push(part);
            }
            _ => return Err("路径无效".to_string()),
        }
    }
    if parts.len() != 2 {
        return Err("Mod 路径无效（应为 角色目录/Mod 文件夹）".to_string());
    }

    Ok(root.join(&parts[0]).join(&parts[1]))
}

/// 新建角色 / 场景等目录，返回最新目录表
pub fn create_folder(
    game_root: &Path,
    name: &str,
    category: &str,
) -> Result<Vec<String>, String> {
    let folder = normalize_folder_name(name, category);
    let dir = safe_folder_in(&mods_root(game_root), &folder)?;
    if dir.exists() {
        return Err(format!("目录已存在: {}", folder));
    }
    fs::create_dir_all(&dir).map_err(|e| format!("创建目录 {} 失败: {}", folder, e))?;
    Ok(list_folders(game_root))
}

/// 重命名目录（保留原前缀，目标重名时报错），返回最新目录表
pub fn rename_folder(game_root: &Path, from: &str, to: &str) -> Result<Vec<String>, String> {
    let root = mods_root(game_root);
    let from_dir = safe_folder_in(&root, from)?;
    if !from_dir.is_dir() {
        return Err(format!("目录不存在: {}", from));
    }

    let to = to.trim();
    // 角色不再加前缀；用户粘贴旧前缀时自动去掉
    let to = to.strip_prefix("角色_").unwrap_or(to);
    validate_name(to, false)?;
    let target_name = match folder_prefix(to) {
        Some(_) => to.to_string(),
        None => match folder_prefix(from.trim()) {
            Some(prefix) if prefix != "角色" => format!("{}_{}", prefix, to),
            _ => to.to_string(),
        },
    };
    let target = safe_folder_in(&root, &target_name)?;

    if target_name == from.trim() {
        return Ok(list_folders(game_root));
    }
    if target.exists() {
        return Err(format!("目录已存在: {}", target_name));
    }

    fs::rename(&from_dir, &target)
        .map_err(|e| format!("重命名 {} 失败: {}", from, e))?;
    Ok(list_folders(game_root))
}

/// 删除目录（非空也删除，二次确认由前端负责），返回最新目录表
pub fn delete_folder(game_root: &Path, folder: &str) -> Result<Vec<String>, String> {
    let dir = safe_folder_in(&mods_root(game_root), folder)?;
    if !dir.is_dir() {
        return Err(format!("目录不存在: {}", folder));
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("删除目录 {} 失败: {}", folder, e))?;
    Ok(list_folders(game_root))
}

/// 在资源管理器中打开的目录路径：空目录名 = Mods 根
pub fn folder_path(game_root: &Path, folder: &str) -> Result<PathBuf, String> {
    folder_path_in(&mods_root(game_root), folder)
}

/// 单个 Mod 的目录（`角色/Mod` 相对路径），用于只读扫描 ini 等
pub fn mod_dir(game_root: &Path, name: &str) -> Result<PathBuf, String> {
    mod_path_in(&mods_root(game_root), name)
}

fn folder_path_in(root: &Path, folder: &str) -> Result<PathBuf, String> {
    if folder.trim().is_empty() {
        return Ok(root.to_path_buf());
    }
    safe_folder_in(root, folder)
}

/// 重命名 Mod 文件夹（保留启用状态 / DISABLED 前缀），返回最新列表
pub fn rename_mod(
    game_root: &Path,
    name: &str,
    new_name: &str,
) -> Result<Vec<ModInfo>, String> {
    rename_mod_in(&mods_root(game_root), name, new_name)
}

fn rename_mod_in(root: &Path, name: &str, new_name: &str) -> Result<Vec<ModInfo>, String> {
    let target = mod_path_in(root, name)?;
    if !target.is_dir() {
        return Err(format!("未找到 Mod 文件夹: {}", name));
    }

    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| "名称无效".to_string())?;
    let enabled = !has_disabled_prefix(&file_name);

    // 用户可能把 DISABLED 前缀一起粘进来：统一剥掉，按当前启用状态重建
    let base = strip_disabled_prefix(new_name.trim()).trim();
    validate_name(base, false)?;
    let next_name = if enabled {
        base.to_string()
    } else {
        format!("{}{}", DISABLED_PREFIX, base)
    };

    let parent = target
        .parent()
        .ok_or_else(|| "路径无效".to_string())?
        .to_path_buf();
    let next_path = parent.join(&next_name);
    if next_path == target {
        return list_mods_in(root);
    }
    if next_path.exists() {
        return Err(format!("目标文件夹已存在: {}", next_name));
    }

    fs::rename(&target, &next_path)
        .map_err(|e| format!("重命名 {} 失败: {}", file_name, e))?;
    list_mods_in(root)
}

/// 删除整个 Mod 文件夹（移入系统回收站，可在回收站还原），返回最新列表
pub fn delete_mod(game_root: &Path, name: &str) -> Result<Vec<ModInfo>, String> {
    delete_mod_in(&mods_root(game_root), name)
}

fn delete_mod_in(root: &Path, name: &str) -> Result<Vec<ModInfo>, String> {
    let target = mod_path_in(root, name)?;
    if !target.is_dir() {
        return Err(format!("未找到 Mod 文件夹: {}", name));
    }
    move_to_trash(&target).map_err(|e| format!("删除 {} 失败: {}", name, e))?;
    list_mods_in(root)
}

/// 移入系统回收站（Windows 走 SHFileOperationW + FOF_ALLOWUNDO）。
/// 测试环境直接删，避免把临时目录丢进真实的回收站。
#[cfg(test)]
fn move_to_trash(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(all(windows, not(test)))]
fn move_to_trash(path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, SHFILEOPSTRUCTW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FO_DELETE,
    };

    // SHFileOperationW 只认不带 \\?\ 前缀的普通绝对路径
    let mut text = path.to_string_lossy().to_string();
    if let Some(stripped) = text.strip_prefix("\\\\?\\") {
        text = stripped.to_string();
    }

    // 路径列表以双 \0 结尾
    let mut from: Vec<u16> = std::ffi::OsStr::new(&text).encode_wide().collect();
    from.extend([0, 0]);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };

    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        return Err(std::io::Error::other(format!("移入回收站失败（代码 {code}）")));
    }
    if op.fAnyOperationsAborted != 0 {
        return Err(std::io::Error::other("移入回收站的操作被取消"));
    }
    Ok(())
}

#[cfg(all(not(windows), not(test)))]
fn move_to_trash(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// 整组启用 / 停用：只改该角色目录下各 Mod 文件夹的名字，返回最新列表
pub fn set_folder_enabled(
    game_root: &Path,
    folder: &str,
    enabled: bool,
) -> Result<Vec<ModInfo>, String> {
    set_folder_enabled_in(&mods_root(game_root), folder, enabled)
}

fn set_folder_enabled_in(root: &Path, folder: &str, enabled: bool) -> Result<Vec<ModInfo>, String> {
    let folder = folder.trim();
    if folder.is_empty() {
        return Err("请先选择角色目录".to_string());
    }

    let original_dir = safe_folder_in(root, folder)?;
    if !original_dir.is_dir() {
        return Err(format!("目录不存在: {}", folder));
    }

    let mut dir = original_dir.clone();
    let mut group_renamed = false;

    if has_disabled_prefix(folder) {
        if !enabled {
            // 整个角色目录已停用，内部状态原样保留
            return list_mods_in(root);
        }
        let restored = strip_disabled_prefix(folder);
        if restored.is_empty() {
            return Err("目录名无效".to_string());
        }
        let target = safe_folder_in(root, restored)?;
        if target.exists() {
            return Err(format!("目标目录已存在: {}", restored));
        }
        fs::rename(&dir, &target)
            .map_err(|e| format!("恢复目录 {} 失败: {}", folder, e))?;
        dir = target;
        group_renamed = true;
    }

    let outcome = (|| -> Result<(), String> {
        let items: Vec<(PathBuf, bool)> = child_dirs(&dir)?
            .into_iter()
            .map(|path| (path, enabled))
            .collect();
        apply_renames(plan_states(&items)?)
    })();

    if let Err(error) = outcome {
        // 子项校验/改名失败时把角色目录名也还原，避免只改了一半
        if group_renamed {
            if let Err(rollback) = fs::rename(&dir, &original_dir) {
                return Err(format!("{}；恢复目录名失败: {}", error, rollback));
            }
        }
        return Err(error);
    }

    list_mods_in(root)
}

/// 单选模式：启用目标 Mod，并停用同一角色目录下的其它 Mod
pub fn toggle_single(game_root: &Path, name: &str) -> Result<Vec<ModInfo>, String> {
    toggle_single_in(&mods_root(game_root), name)
}

fn toggle_single_in(root: &Path, name: &str) -> Result<Vec<ModInfo>, String> {
    let target = mod_path_in(root, name)?;
    if !target.is_dir() {
        return Err(format!("未找到 Mod 文件夹: {}", name));
    }
    if let Some(ancestor) = disabled_ancestor(root, &target) {
        return Err(format!("上级目录已停用: {}，请先恢复目录名", ancestor));
    }

    let parent = target
        .parent()
        .ok_or_else(|| "路径无效".to_string())?
        .to_path_buf();
    let items: Vec<(PathBuf, bool)> = child_dirs(&parent)?
        .into_iter()
        .map(|path| {
            let wanted = path == target;
            (path, wanted)
        })
        .collect();
    apply_renames(plan_states(&items)?)?;
    list_mods_in(root)
}

/// 目标名已存在时追加 ` (2)`、` (3)`… 区分文件与目录
fn unique_path(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = if is_dir {
        (name.to_string(), String::new())
    } else {
        let path = Path::new(name);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| name.to_string());
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        (stem, ext)
    };
    for index in 2..1000 {
        let next = dir.join(format!("{} ({}){}", stem, index, ext));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{}-{}", stem, timestamp_suffix()))
}

fn timestamp_suffix() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn copy_dir(src: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("创建目录 {} 失败: {}", dest.display(), e))?;
    let entries =
        fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {}", src.display(), e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let next = dest.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &next)?;
        } else if path.is_file() {
            fs::copy(&path, &next)
                .map_err(|e| format!("复制 {} 失败: {}", path.display(), e))?;
        }
    }
    Ok(())
}

fn extract_zip(src: &Path, dest: &Path) -> Result<(), String> {
    let file =
        fs::File::open(src).map_err(|e| format!("打开压缩包失败 {}: {}", src.display(), e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("解析压缩包失败 {}: {}", src.display(), e))?;
    fs::create_dir_all(dest).map_err(|e| format!("创建目录 {} 失败: {}", dest.display(), e))?;

    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("读取压缩包条目失败: {}", e))?;
        let rel = match entry.enclosed_name() {
            Some(path) => path.to_path_buf(),
            // 带 .. 或绝对路径的条目直接跳过（防 zip-slip）
            None => continue,
        };
        if rel
            .components()
            .next()
            .and_then(|c| match c {
                Component::Normal(part) => Some(part.to_string_lossy().to_string()),
                _ => None,
            })
            .as_deref()
            == Some("__MACOSX")
        {
            continue;
        }

        let out_path = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("创建目录 {} 失败: {}", out_path.display(), e))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录 {} 失败: {}", parent.display(), e))?;
        }
        let mut out_file = fs::File::create(&out_path)
            .map_err(|e| format!("写入 {} 失败: {}", out_path.display(), e))?;
        std::io::copy(&mut entry, &mut out_file)
            .map_err(|e| format!("解压 {} 失败: {}", out_path.display(), e))?;
    }
    Ok(())
}

/// 压缩包条目名是否可疑：绝对路径、穿越上级目录或 macOS 垃圾目录，导入时直接跳过
fn is_unsafe_entry_name(name: &str) -> bool {
    let path = Path::new(name);
    if path.is_absolute() {
        return true;
    }
    let mut components = path.components();
    if let Some(first) = components.next() {
        match first {
            Component::Prefix(_) | Component::RootDir => return true,
            Component::Normal(part) => {
                if part.to_string_lossy().eq_ignore_ascii_case("__MACOSX") {
                    return true;
                }
            }
            _ => {}
        }
    }
    components.any(|component| component == Component::ParentDir)
}

/// 把压缩包条目写到磁盘：目录建目录，文件写内容
fn write_archive_entry(is_dir: bool, path: &Path, reader: &mut dyn std::io::Read) -> std::io::Result<()> {
    if is_dir {
        fs::create_dir_all(path)?;
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::File::create(path)?;
    std::io::copy(reader, &mut file)?;
    Ok(())
}

/// 解压 7z 到目标目录（跳过可疑条目；加密压缩包走 sevenz-rust 的报错）
fn extract_7z(src: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("创建目录 {} 失败: {}", dest.display(), e))?;
    sevenz_rust::decompress_file_with_extract_fn(src, dest, |entry, reader, path| {
        if is_unsafe_entry_name(entry.name()) {
            return Ok(true);
        }
        write_archive_entry(entry.is_directory(), path, reader).map_err(sevenz_rust::Error::io)?;
        Ok(true)
    })
    .map_err(|e| format!("解压 7z 失败 {}: {}（加密压缩包请先解密后再导入）", src.display(), e))?;
    Ok(())
}

/// 解压 rar 到目标目录（多卷包自动定位第一个分卷；加密压缩包不支持）
fn extract_rar(src: &Path, dest: &Path) -> Result<(), String> {
    // 先打开归档再建目录：坏包失败时不残留空 Mod 文件夹
    let mut archive = unrar::Archive::new(src)
        .as_first_part()
        .open_for_processing()
        .map_err(|e| format!("解析 rar 失败 {}: {}（加密压缩包请先解密后再导入）", src.display(), e))?;
    fs::create_dir_all(dest).map_err(|e| format!("创建目录 {} 失败: {}", dest.display(), e))?;
    loop {
        let header = match archive.read_header() {
            Ok(Some(header)) => header,
            Ok(None) => break,
            Err(e) => return Err(format!("解压 rar 失败 {}: {}", src.display(), e)),
        };
        let name = header.entry().filename.to_string_lossy().to_string();
        archive = if !header.entry().is_file() || is_unsafe_entry_name(&name) {
            header
                .skip()
                .map_err(|e| format!("解压 rar 失败 {}: {}", src.display(), e))?
        } else {
            header
                .extract_with_base(dest)
                .map_err(|e| format!("解压 rar 失败 {}: {}", src.display(), e))?
        };
    }
    Ok(())
}

/// 导入 mod：文件夹递归复制、zip / 7z / rar 解压到 `<压缩包名>\`、单个 ini 包进同名文件夹
pub fn import_mods(
    game_root: &Path,
    folder: &str,
    sources: &[String],
) -> Result<Vec<ModInfo>, String> {
    import_mods_in(&mods_root(game_root), folder, sources)
}

fn import_mods_in(root: &Path, folder: &str, sources: &[String]) -> Result<Vec<ModInfo>, String> {
    if folder.trim().is_empty() {
        return Err("请先选择角色目录".to_string());
    }
    let dir = folder_path_in(root, folder)?;
    if !dir.is_dir() {
        return Err(format!("目录不存在: {}", folder));
    }
    if sources.is_empty() {
        return Err("没有选择要导入的文件".to_string());
    }

    for source in sources {
        let src = Path::new(source);
        if src.is_dir() {
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .ok_or_else(|| format!("路径无效: {}", source))?;
            let dest = unique_path(&dir, &name, true);
            copy_dir(src, &dest)?;
            continue;
        }
        if !src.is_file() {
            return Err(format!("文件不存在: {}", source));
        }

        let file_name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or_else(|| format!("路径无效: {}", source))?;
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_lowercase();

        if ext == "zip" {
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "导入的Mod".to_string());
            let dest = unique_path(&dir, &stem, true);
            extract_zip(src, &dest)?;
        } else if ext == "7z" {
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "导入的Mod".to_string());
            let dest = unique_path(&dir, &stem, true);
            extract_7z(src, &dest)?;
        } else if ext == "rar" {
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "导入的Mod".to_string());
            let dest = unique_path(&dir, &stem, true);
            extract_rar(src, &dest)?;
        } else if ext == "ini" {
            // 一个文件夹 = 一个 Mod：单文件也先建同名文件夹
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "导入的Mod".to_string());
            let dest = unique_path(&dir, &stem, true);
            fs::create_dir_all(&dest).map_err(|e| format!("创建目录 {} 失败: {}", dest.display(), e))?;
            fs::copy(src, dest.join(&file_name))
                .map_err(|e| format!("复制 {} 失败: {}", source, e))?;
        } else {
            return Err(format!(
                "不支持的格式: {}（请选择 .ini / .zip / .7z / .rar / 文件夹）",
                file_name
            ));
        }
    }

    list_mods_in(root)
}

/// 打开系统文件管理器（Windows 使用 explorer，其他平台交给 opener 插件）
pub fn mods_dir(game_root: &Path) -> PathBuf {
    work_dir(game_root).join("Mods")
}

pub fn shaderfixes_dir(game_root: &Path) -> PathBuf {
    work_dir(game_root).join("ShaderFixes")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_mods(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "apmanager-mods-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("Mods");
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(path: &Path, data: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, data).unwrap();
    }

    fn names(mods: &[ModInfo]) -> Vec<String> {
        mods.iter().map(|mod_| mod_.name.clone()).collect()
    }

    #[test]
    fn lists_only_direct_mod_directories() {
        let root = temp_mods("list");
        write(&root.join("寒悠悠/泳装A/mod.ini"), b"a");
        write(&root.join("寒悠悠/泳装A/DISABLED_variant.ini"), b"bb");
        write(&root.join("寒悠悠/泳装A/preview.png"), b"ccc");
        write(&root.join("寒悠悠/泳装A/贴图/tex.dds"), b"dddd");
        write(&root.join("寒悠悠/散装.ini"), b"e");
        write(&root.join("寒悠悠/desktop.ini"), b"f");
        write(&root.join("寒悠悠/泳装B/mod.ini"), b"g");

        let mods = list_mods_in(&root).unwrap();
        assert_eq!(
            names(&mods),
            vec!["寒悠悠/泳装A", "寒悠悠/泳装B"]
        );
        assert_eq!(mods[0].ini_count, 2);
        assert_eq!(mods[0].size, 10);
        assert!(mods.iter().all(|mod_| mod_.enabled));
    }

    #[test]
    fn detects_disabled_prefix_variants() {
        let root = temp_mods("prefix");
        write(&root.join("X/DISABLED_甲/mod.ini"), b"");
        write(&root.join("X/DISABLED-乙/mod.ini"), b"");
        write(&root.join("X/disabled 丙/mod.ini"), b"");

        let mods = list_mods_in(&root).unwrap();
        assert_eq!(mods.len(), 3);
        assert!(mods.iter().all(|mod_| !mod_.enabled));

        toggle_mod_in(&root, "X/DISABLED_甲").unwrap();
        toggle_mod_in(&root, "X/DISABLED-乙").unwrap();
        toggle_mod_in(&root, "X/disabled 丙").unwrap();
        assert!(root.join("X/甲").is_dir());
        assert!(root.join("X/乙").is_dir());
        assert!(root.join("X/丙").is_dir());
    }

    #[test]
    fn toggling_renames_folder_and_keeps_inner_files() {
        let root = temp_mods("toggle");
        write(&root.join("X/泳装A/mod.ini"), b"a");
        write(&root.join("X/泳装A/fragment.ini"), b"b");
        write(&root.join("X/泳装A/贴图/tex.dds"), b"c");

        let off = toggle_mod_in(&root, "X/泳装A").unwrap();
        assert!(!off.enabled);
        assert!(root.join("X/DISABLED_泳装A/mod.ini").is_file());
        assert!(root.join("X/DISABLED_泳装A/fragment.ini").is_file());
        assert!(root.join("X/DISABLED_泳装A/贴图/tex.dds").is_file());

        let on = toggle_mod_in(&root, "X/DISABLED_泳装A").unwrap();
        assert!(on.enabled);
        assert!(root.join("X/泳装A/mod.ini").is_file());
    }

    #[test]
    fn disabled_character_folder_marks_mods_off() {
        let root = temp_mods("ancestor");
        write(&root.join("DISABLED_X/泳装A/mod.ini"), b"a");
        write(&root.join("DISABLED_X/DISABLED_泳装B/mod.ini"), b"b");

        let mods = list_mods_in(&root).unwrap();
        assert!(mods.iter().all(|mod_| !mod_.enabled));

        let err = toggle_mod_in(&root, "DISABLED_X/泳装A").unwrap_err();
        assert!(err.contains("上级目录已停用"), "{}", err);

        let mods = set_folder_enabled_in(&root, "DISABLED_X", true).unwrap();
        assert!(mods.iter().all(|mod_| mod_.enabled));
        assert!(root.join("X/泳装A/mod.ini").is_file());
        assert!(root.join("X/泳装B/mod.ini").is_file());
    }

    #[test]
    fn batch_aborts_on_conflict_without_changes() {
        let root = temp_mods("conflict");
        write(&root.join("X/泳装A/mod.ini"), b"a");
        write(&root.join("X/DISABLED_泳装A/mod.ini"), b"b");

        let err = set_folder_enabled_in(&root, "X", false).unwrap_err();
        assert!(err.contains("冲突"), "{}", err);
        assert!(root.join("X/泳装A").is_dir());
        assert!(root.join("X/DISABLED_泳装A").is_dir());
    }

    #[test]
    fn group_enable_rolls_back_when_child_conflicts() {
        let root = temp_mods("group-atomic");
        write(&root.join("DISABLED_X/泳装A/mod.ini"), b"a");
        write(&root.join("DISABLED_X/DISABLED_泳装A/mod.ini"), b"b");

        let err = set_folder_enabled_in(&root, "DISABLED_X", true).unwrap_err();
        assert!(err.contains("冲突"), "{}", err);
        assert!(root.join("DISABLED_X/泳装A").is_dir());
        assert!(root.join("DISABLED_X/DISABLED_泳装A").is_dir());
        assert!(!root.join("X").exists());
    }

    #[test]
    fn single_mode_only_keeps_one_mod_per_character() {
        let root = temp_mods("single");
        write(&root.join("X/A/mod.ini"), b"a");
        write(&root.join("X/B/mod.ini"), b"b");
        write(&root.join("Y/C/mod.ini"), b"c");

        toggle_single_in(&root, "X/B").unwrap();
        let mods = list_mods_in(&root).unwrap();
        let state = |suffix: &str| {
            mods.iter()
                .find(|mod_| mod_.name.ends_with(suffix))
                .unwrap()
                .enabled
        };
        assert!(!state("A"));
        assert!(state("B"));
        assert!(state("C"));
    }

    #[test]
    fn rename_keeps_state_and_delete_removes_tree() {
        let root = temp_mods("rename");
        write(&root.join("X/泳装A/mod.ini"), b"a");

        toggle_mod_in(&root, "X/泳装A").unwrap();
        rename_mod_in(&root, "X/DISABLED_泳装A", "泳装C").unwrap();
        assert!(root.join("X/DISABLED_泳装C/mod.ini").is_file());

        delete_mod_in(&root, "X/DISABLED_泳装C").unwrap();
        assert!(!root.join("X/DISABLED_泳装C").exists());
    }

    #[test]
    fn mod_preview_only_looks_at_first_level() {
        let root = temp_mods("modpreview");
        write(&root.join("X/有图/tex.png"), b"a");
        write(&root.join("X/有图/说明.txt"), b"b");
        write(&root.join("X/深层/贴图/deep.webp"), b"c");
        write(&root.join("X/优先/a.png"), b"d");
        write(&root.join("X/优先/preview.webp"), b"e");

        let list = list_mods_in(&root).unwrap();
        let preview = |name: &str| {
            list.iter()
                .find(|mod_| mod_.name == name)
                .unwrap()
                .preview
                .clone()
        };

        assert!(preview("X/有图").unwrap().ends_with("tex.png"));
        // 一级目录没有图片就不给预览，即使子目录里有
        assert_eq!(preview("X/深层"), None);
        assert!(preview("X/优先").unwrap().ends_with("preview.webp"));
    }

    #[test]
    fn rejects_root_folder_operations() {
        let root = temp_mods("root");
        assert!(set_folder_enabled_in(&root, "", false).is_err());

        let source = root.join("dummy.ini");
        write(&source, b"a");
        let sources = vec![source.to_string_lossy().to_string()];
        assert!(import_mods_in(&root, "", &sources).is_err());
    }

    #[test]
    fn import_single_ini_wraps_in_folder() {
        let root = temp_mods("import");
        fs::create_dir_all(root.join("X")).unwrap();
        let source = root.join("外部/单文件.ini");
        write(&source, b"a");

        let mods =
            import_mods_in(&root, "X", &[source.to_string_lossy().to_string()]).unwrap();
        assert_eq!(names(&mods), vec!["X/单文件"]);
        assert!(root.join("X/单文件/单文件.ini").is_file());
    }

    #[test]
    fn new_folder_names_use_plain_character_name() {
        assert_eq!(normalize_folder_name(" 寒悠悠 ", "角色"), "寒悠悠");
        assert_eq!(normalize_folder_name("角色_寒悠悠", "角色"), "寒悠悠");
        assert_eq!(normalize_folder_name("大厅", "场景"), "场景_大厅");
        assert_eq!(normalize_folder_name("场景_大厅", "场景"), "场景_大厅");
        assert_eq!(normalize_folder_name("角色_大厅", "场景"), "场景_大厅");
    }

    #[test]
    fn migrate_strips_legacy_character_prefix() {
        let root = temp_mods("migrate");
        write(&root.join("角色_寒悠悠/泳装A/mod.ini"), b"a");
        write(&root.join("角色_露米/泳装B/mod.ini"), b"b");
        write(&root.join("DISABLED_角色_佩佩/泳装C/mod.ini"), b"c");
        write(&root.join("场景_大厅/夜景/mod.ini"), b"d");

        assert_eq!(migrate_character_dirs(&root), 3);
        assert!(root.join("寒悠悠/泳装A/mod.ini").is_file());
        assert!(root.join("露米/泳装B/mod.ini").is_file());
        assert!(!root.join("角色_寒悠悠").exists());
        assert!(!root.join("角色_露米").exists());
        assert!(root.join("DISABLED_佩佩/泳装C/mod.ini").is_file());
        assert!(!root.join("DISABLED_角色_佩佩").exists());
        assert!(root.join("场景_大厅/夜景/mod.ini").is_file());
    }

    #[test]
    fn migrate_merges_into_existing_plain_folder() {
        let root = temp_mods("migrate-merge");
        write(&root.join("寒悠悠/泳装A/mod.ini"), b"a");
        write(&root.join("角色_寒悠悠/泳装B/mod.ini"), b"b");
        write(&root.join("角色_寒悠悠/泳装A/mod.ini"), b"dup");

        assert_eq!(migrate_character_dirs(&root), 1);
        assert_eq!(fs::read(root.join("寒悠悠/泳装A/mod.ini")).unwrap(), b"a");
        assert!(root.join("寒悠悠/泳装B/mod.ini").is_file());
        assert_eq!(
            fs::read(root.join("寒悠悠/泳装A (2)/mod.ini")).unwrap(),
            b"dup"
        );
        assert!(!root.join("角色_寒悠悠").exists());
    }

    #[test]
    fn imports_7z_archive() {
        let root = temp_mods("sevenzip");
        let base = root.parent().unwrap();
        fs::create_dir_all(root.join("X")).unwrap();
        let src = base.join("泳装A");
        write(&src.join("mod.ini"), b"a");
        write(&src.join("贴图/tex.dds"), b"bb");
        let archive = base.join("泳装A.7z");
        sevenz_rust::compress_to_path(&src, &archive).expect("生成测试 7z");

        let mods =
            import_mods_in(&root, "X", &[archive.to_string_lossy().to_string()]).unwrap();
        assert_eq!(names(&mods), vec!["X/泳装A"]);
        assert!(root.join("X/泳装A/mod.ini").is_file());
        assert!(root.join("X/泳装A/贴图/tex.dds").is_file());
    }

    #[test]
    fn rejects_unsupported_extension() {
        let root = temp_mods("reject");
        let base = root.parent().unwrap();
        fs::create_dir_all(root.join("X")).unwrap();
        write(&base.join("x.exe"), b"nope");

        let err = import_mods_in(&root, "X", &[base.join("x.exe").to_string_lossy().to_string()])
            .unwrap_err();
        assert!(err.contains("不支持的格式"), "{}", err);
        assert!(err.contains(".7z"), "{}", err);
    }

    #[test]
    fn rejects_broken_rar_with_readable_error() {
        let root = temp_mods("rar");
        let base = root.parent().unwrap();
        fs::create_dir_all(root.join("X")).unwrap();
        let fake = base.join("坏包.rar");
        fs::write(&fake, b"not a rar").unwrap();

        let err =
            import_mods_in(&root, "X", &[fake.to_string_lossy().to_string()]).unwrap_err();
        assert!(err.contains("rar"), "{}", err);
        assert!(!root.join("X").join("坏包").exists());
    }
}
