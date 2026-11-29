//! 从 Mod 的 ini 里读快捷键：3DMigoto 用 `[Key<名字>]` 段声明，
//! 段内 `key = no_modifiers VK_OEM_MINUS` 是绑定、`type = cycle` 是行为。
//!
//! 只读不写，扫到就返回；文件数 / 字节数都有上限，避免异常目录拖死界面。

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// 最多读多少个 ini 文件
const MAX_FILES: usize = 32;
/// 最多读多少字节（所有 ini 累计）
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// 最多返回多少条快捷键
const MAX_HOTKEYS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hotkey {
    /// 段名去掉 `Key` 前缀后的名字，如 `上衣`
    pub name: String,
    /// 键位标签，如 `-`、`Ctrl+H`、`鼠标左键`
    pub key: String,
    /// 行为：cycle / toggle / hold / 空
    pub kind: String,
}

/// 收集 Mod 目录下的 ini（最多两层，跳过隐藏目录）
fn collect_ini(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_FILES || depth > 2 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for path in children {
        if out.len() >= MAX_FILES {
            return;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if name.starts_with('.') {
                continue;
            }
            collect_ini(&path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("ini"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

/// VK 码 → 人话
fn vk_label(code: &str) -> String {
    let upper = code.to_ascii_uppercase();
    let fixed = match upper.as_str() {
        "VK_OEM_MINUS" => Some("-"),
        "VK_OEM_PLUS" => Some("+"),
        "VK_OEM_5" => Some("\\"),
        "VK_OEM_4" => Some("["),
        "VK_OEM_6" => Some("]"),
        "VK_OEM_7" => Some("'"),
        "VK_OEM_1" => Some(";"),
        "VK_OEM_2" => Some("/"),
        "VK_OEM_3" => Some("`"),
        "VK_OEM_COMMA" => Some(","),
        "VK_OEM_PERIOD" => Some("."),
        "VK_OEM_102" => Some("\\"),
        "VK_LBUTTON" => Some("鼠标左键"),
        "VK_RBUTTON" => Some("鼠标右键"),
        "VK_MBUTTON" => Some("鼠标中键"),
        "VK_XBUTTON1" => Some("鼠标侧键1"),
        "VK_XBUTTON2" => Some("鼠标侧键2"),
        "VK_SPACE" => Some("空格"),
        "VK_TAB" => Some("Tab"),
        "VK_RETURN" => Some("Enter"),
        "VK_ESCAPE" => Some("Esc"),
        "VK_BACK" => Some("Backspace"),
        "VK_DELETE" => Some("Delete"),
        "VK_INSERT" => Some("Insert"),
        "VK_HOME" => Some("Home"),
        "VK_END" => Some("End"),
        "VK_PRIOR" => Some("PgUp"),
        "VK_NEXT" => Some("PgDn"),
        "VK_LEFT" => Some("←"),
        "VK_RIGHT" => Some("→"),
        "VK_UP" => Some("↑"),
        "VK_DOWN" => Some("↓"),
        _ => None,
    };
    if let Some(label) = fixed {
        return label.to_string();
    }

    let Some(rest) = upper.strip_prefix("VK_") else {
        return code.to_string();
    };
    if let Some(num) = rest.strip_prefix("NUMPAD") {
        return format!("小键盘{num}");
    }
    if rest.len() == 1 {
        return rest.to_string();
    }
    rest.to_string()
}

/// `no_modifiers VK_OEM_MINUS` / `ctrl alt H` → `-` / `Ctrl+Alt+H`
fn key_label(raw: &str) -> String {
    let mut mods: Vec<&str> = Vec::new();
    let mut key = String::new();
    for token in raw.split_whitespace() {
        match token.to_ascii_lowercase().as_str() {
            "no_modifiers" | "nomodifiers" => {}
            "ctrl" | "control" => mods.push("Ctrl"),
            "alt" => mods.push("Alt"),
            "shift" => mods.push("Shift"),
            _ => key = vk_label(token),
        }
    }
    if key.is_empty() {
        return String::new();
    }
    if mods.is_empty() {
        key
    } else {
        format!("{}+{}", mods.join("+"), key)
    }
}

/// 段名：`Key上衣` → `上衣`，`Key_foo` → `foo`
fn hotkey_name(section: &str) -> String {
    let lower = section.to_ascii_lowercase();
    if !lower.starts_with("key") {
        return String::new();
    }
    let rest = &section[3..];
    let trimmed = rest.trim_start_matches(['_', ' ', '-']);
    if trimmed.is_empty() {
        "快捷键".to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_ini(text: &str, out: &mut Vec<Hotkey>) {
    let mut current: Option<Hotkey> = None;

    let push = |current: &mut Option<Hotkey>, out: &mut Vec<Hotkey>| {
        if let Some(item) = current.take() {
            if !item.key.is_empty() && out.len() < MAX_HOTKEYS {
                out.push(item);
            }
        }
    };

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            push(&mut current, out);
            let section = line[1..line.len() - 1].trim();
            let name = hotkey_name(section);
            current = if name.is_empty() {
                None
            } else {
                Some(Hotkey {
                    name,
                    key: String::new(),
                    kind: String::new(),
                })
            };
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let Some(item) = current.as_mut() else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let value = raw_value.trim();
        if key == "key" && item.key.is_empty() {
            item.key = key_label(value);
        } else if key == "type" {
            item.kind = value.to_ascii_lowercase();
        }
    }
    push(&mut current, out);
}

/// 读一个 Mod 目录里的全部快捷键（去重、按出现顺序）
pub fn for_mod(dir: &Path) -> Vec<Hotkey> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut files = Vec::new();
    collect_ini(dir, 0, &mut files);

    let mut out: Vec<Hotkey> = Vec::new();
    let mut budget = MAX_BYTES;
    for file in files {
        if budget == 0 || out.len() >= MAX_HOTKEYS {
            break;
        }
        let Ok(meta) = fs::metadata(&file) else {
            continue;
        };
        if meta.len() as usize > budget {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        budget = budget.saturating_sub(text.len());
        parse_ini(&text, &mut out);
    }

    out.dedup_by(|a, b| a.name == b.name && a.key == b.key);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys_and_modifiers() {
        let mut out = Vec::new();
        parse_ini(
            "[Key上衣]\nkey = no_modifiers VK_OEM_MINUS\ntype = cycle\n\n[KeyHelp]\nkey = ctrl H\n",
            &mut out,
        );
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "上衣");
        assert_eq!(out[0].key, "-");
        assert_eq!(out[0].kind, "cycle");
        assert_eq!(out[1].name, "Help");
        assert_eq!(out[1].key, "Ctrl+H");
    }

    #[test]
    fn maps_mouse_and_letters() {
        assert_eq!(key_label("VK_LBUTTON"), "鼠标左键");
        assert_eq!(key_label("no_modifiers vk_0"), "0");
        assert_eq!(key_label("shift VK_F5"), "Shift+F5");
        assert_eq!(key_label("VK_NUMPAD1"), "小键盘1");
    }

    #[test]
    fn skips_sections_without_key() {
        let mut out = Vec::new();
        parse_ini("[Key空]\ntype = toggle\n\n[Texture]\nkey = X\n", &mut out);
        assert!(out.is_empty());
    }
}
