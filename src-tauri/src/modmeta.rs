//! 每个 Mod 的本地元数据：备注、置顶、外观分区。
//!
//! 这些是使用者自己填的东西，不存在 Mod 文件夹里，统一放在
//! `<数据根>/mod_meta.json`，按 Mod 的相对路径（`角色/Mod`）索引。
//! 文件不存在时按空数据返回，不会阻断界面。
//!
//! 外观分区沿用参考项目的模型：分区只是「哪个 Mod 归到哪个分区」的标签，
//! 切换分区只筛选列表，不移动文件、不改变启用状态。

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::paths;

/// 备注长度上限（与界面上的 0/500 计数一致）
pub const NOTE_LIMIT: usize = 500;
/// 分区名长度上限
pub const SECTION_NAME_LIMIT: usize = 60;
/// 内置分区「原角色」的 id（未归档的 Mod 都属于它）
pub const BASE_SECTION_ID: &str = "base";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSection {
    /// `custom:<毫秒时间戳>`，全局唯一
    pub id: String,
    pub name: String,
    /// 副标题 / 英文名，可空
    #[serde(default)]
    pub subtitle: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModMeta {
    /// Mod 相对路径 → 备注文本
    #[serde(default)]
    pub notes: BTreeMap<String, String>,
    /// 置顶的 Mod 相对路径（顺序不重要，界面只判断是否包含）
    #[serde(default)]
    pub pinned: Vec<String>,
    /// 角色目录 → 自定义分区（不含内置的「原角色」）
    #[serde(default)]
    pub sections: BTreeMap<String, Vec<ModSection>>,
    /// Mod 相对路径 → 分区 id；没有记录视为「原角色」
    #[serde(default)]
    pub section_of: BTreeMap<String, String>,
    /// 角色目录 → 自定义排序的 Mod 相对路径列表（「自定义」排序用）
    #[serde(default)]
    pub order: BTreeMap<String, Vec<String>>,
}

fn meta_file(app: &AppHandle) -> PathBuf {
    paths::config_dir(app).join("mod_meta.json")
}

pub fn load(app: &AppHandle) -> ModMeta {
    fs::read_to_string(meta_file(app))
        .ok()
        .and_then(|raw| serde_json::from_str::<ModMeta>(&raw).ok())
        .unwrap_or_default()
}

fn store(app: &AppHandle, meta: &ModMeta) -> Result<(), String> {
    let file = meta_file(app);
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("创建配置目录失败: {}", e))?;
    }
    let raw = serde_json::to_string_pretty(meta).map_err(|e| format!("序列化失败: {}", e))?;
    fs::write(&file, raw).map_err(|e| format!("写入 {} 失败: {}", file.display(), e))
}

/// 保存备注：空白备注视为删除；超长按字符截断到 500
pub fn set_note(app: &AppHandle, name: &str, note: &str) -> Result<ModMeta, String> {
    let mut meta = load(app);
    let text: String = note.trim().chars().take(NOTE_LIMIT).collect();
    if text.is_empty() {
        meta.notes.remove(name);
    } else {
        meta.notes.insert(name.to_string(), text);
    }
    store(app, &meta)?;
    Ok(meta)
}

pub fn set_pinned(app: &AppHandle, name: &str, pinned: bool) -> Result<ModMeta, String> {
    let mut meta = load(app);
    meta.pinned.retain(|item| item != name);
    if pinned {
        meta.pinned.push(name.to_string());
    }
    store(app, &meta)?;
    Ok(meta)
}

/// 新建自定义分区；同名分区在同一个角色下视为重复
fn add_section_in(
    meta: &mut ModMeta,
    character: &str,
    id: &str,
    name: &str,
    subtitle: &str,
) -> Result<(), String> {
    let character = character.trim();
    if character.is_empty() {
        return Err("角色目录不能为空".to_string());
    }
    let name: String = name.trim().chars().take(SECTION_NAME_LIMIT).collect();
    if name.is_empty() {
        return Err("分区名称不能为空".to_string());
    }
    let list = meta.sections.entry(character.to_string()).or_default();
    if list.iter().any(|section| section.name == name) {
        return Err(format!("「{}」分区已存在", name));
    }
    list.push(ModSection {
        id: id.to_string(),
        name,
        subtitle: subtitle.trim().chars().take(SECTION_NAME_LIMIT).collect(),
    });
    Ok(())
}

/// 删除分区：分区里的 Mod 不会被删除，只是归回「原角色」
fn delete_section_in(meta: &mut ModMeta, id: &str) {
    for list in meta.sections.values_mut() {
        list.retain(|section| section.id != id);
    }
    meta.sections.retain(|_, list| !list.is_empty());
    meta.section_of.retain(|_, section| section != id);
}

/// 归档：`base` / 空串表示归回「原角色」
fn assign_section_in(meta: &mut ModMeta, name: &str, section: &str) {
    let section = section.trim();
    if section.is_empty() || section == BASE_SECTION_ID {
        meta.section_of.remove(name);
    } else {
        meta.section_of.insert(name.to_string(), section.to_string());
    }
}

fn new_section_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|span| span.as_millis())
        .unwrap_or(0);
    format!("custom:{}", millis)
}

pub fn create_section(
    app: &AppHandle,
    character: &str,
    name: &str,
    subtitle: &str,
) -> Result<ModMeta, String> {
    let mut meta = load(app);
    add_section_in(&mut meta, character, &new_section_id(), name, subtitle)?;
    store(app, &meta)?;
    Ok(meta)
}

pub fn delete_section(app: &AppHandle, id: &str) -> Result<ModMeta, String> {
    let mut meta = load(app);
    delete_section_in(&mut meta, id);
    store(app, &meta)?;
    Ok(meta)
}

/// 把 Mod 归到某个分区；`base` 表示归回原角色
pub fn assign_section(app: &AppHandle, name: &str, section: &str) -> Result<ModMeta, String> {
    let mut meta = load(app);
    assign_section_in(&mut meta, name, section);
    store(app, &meta)?;
    Ok(meta)
}

/// 保存某个角色目录的自定义 Mod 顺序；空列表 = 清除该目录的顺序
pub fn set_mod_order(
    app: &AppHandle,
    character: &str,
    order: &[String],
) -> Result<ModMeta, String> {
    let mut meta = load(app);
    set_mod_order_in(&mut meta, character, order)?;
    store(app, &meta)?;
    Ok(meta)
}

/// 去空、按首次出现去重；全空则清掉该目录的记录
fn set_mod_order_in(meta: &mut ModMeta, character: &str, order: &[String]) -> Result<(), String> {
    let character = character.trim();
    if character.is_empty() {
        return Err("角色目录不能为空".to_string());
    }
    let mut seen = std::collections::BTreeSet::new();
    let list: Vec<String> = order
        .iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty() && seen.insert(name.clone()))
        .collect();
    if list.is_empty() {
        meta.order.remove(character);
    } else {
        meta.order.insert(character.to_string(), list);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_with_section() -> ModMeta {
        let mut meta = ModMeta::default();
        add_section_in(&mut meta, "涂山小玉", "custom:1", "  婚纱  ", "Wedding")
            .expect("创建分区");
        meta
    }

    #[test]
    fn note_is_trimmed_and_limited() {
        let long = "字".repeat(600);
        let text: String = long.trim().chars().take(NOTE_LIMIT).collect();
        assert_eq!(text.chars().count(), NOTE_LIMIT);
        assert_eq!("  ".trim(), "");
    }

    #[test]
    fn section_name_is_trimmed_and_unique() {
        let meta = meta_with_section();
        let list = meta.sections.get("涂山小玉").expect("角色分区");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "婚纱");
        assert_eq!(list[0].subtitle, "Wedding");

        let mut again = meta.clone();
        let err = add_section_in(&mut again, "涂山小玉", "custom:2", "婚纱", "").unwrap_err();
        assert!(err.contains("已存在"));
    }

    #[test]
    fn rejects_empty_section_name() {
        let mut meta = ModMeta::default();
        assert!(add_section_in(&mut meta, "涂山小玉", "custom:3", "   ", "").is_err());
        assert!(add_section_in(&mut meta, "  ", "custom:4", "婚纱", "").is_err());
    }

    #[test]
    fn deleting_section_returns_mods_to_base() {
        let mut meta = meta_with_section();
        assign_section_in(&mut meta, "涂山小玉/婚纱A", "custom:1");
        assign_section_in(&mut meta, "涂山小玉/婚纱B", "custom:1");
        assert_eq!(meta.section_of.len(), 2);

        delete_section_in(&mut meta, "custom:1");
        assert!(meta.sections.is_empty());
        assert!(meta.section_of.is_empty());
    }

    #[test]
    fn assigning_base_clears_section() {
        let mut meta = ModMeta::default();
        assign_section_in(&mut meta, "涂山小玉/A", "custom:1");
        assert_eq!(
            meta.section_of.get("涂山小玉/A"),
            Some(&"custom:1".to_string())
        );

        assign_section_in(&mut meta, "涂山小玉/A", BASE_SECTION_ID);
        assert!(meta.section_of.is_empty());
        assign_section_in(&mut meta, "涂山小玉/A", "");
        assert!(meta.section_of.is_empty());
    }

    #[test]
    fn mod_order_is_trimmed_deduped_and_cleared() {
        let mut meta = ModMeta::default();
        set_mod_order_in(
            &mut meta,
            "涂山小玉",
            &[
                "涂山小玉/B".to_string(),
                " 涂山小玉/A ".to_string(),
                "涂山小玉/B".to_string(),
                String::new(),
            ],
        )
        .expect("保存顺序");
        assert_eq!(
            meta.order.get("涂山小玉"),
            Some(&vec![
                "涂山小玉/B".to_string(),
                "涂山小玉/A".to_string()
            ])
        );

        set_mod_order_in(&mut meta, "涂山小玉", &[]).expect("清空顺序");
        assert!(!meta.order.contains_key("涂山小玉"));

        assert!(set_mod_order_in(&mut meta, "  ", &["a".to_string()]).is_err());
    }
}
