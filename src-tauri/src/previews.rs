//! 角色预览图：`Mods\<角色>\preview.webp` 这类放在角色目录根下的图片
//!
//! 预览图由使用者在角色目录里自行放置（webp / png / jpg / jpeg 任一种），
//! 后端只负责把已有的文件列给前端展示，不联网抓图。
//! 文件放在角色目录根下，不会被当成 Mod（Mod 单元是子目录）。

use std::path::{Path, PathBuf};

use serde::Serialize;

/// 已存在任意一种即认为该角色有预览图
const PREVIEW_CANDIDATES: [&str; 4] = ["preview.webp", "preview.png", "preview.jpg", "preview.jpeg"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub folder: String,
    pub path: String,
}

/// 角色目录里已有的预览图
pub fn preview_file(dir: &Path) -> Option<PathBuf> {
    PREVIEW_CANDIDATES
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
}

/// 已有的预览图列表（folder → 绝对路径）
pub fn list(mods_root: &Path, folders: &[String]) -> Vec<Preview> {
    folders
        .iter()
        .filter_map(|folder| {
            preview_file(&mods_root.join(folder)).map(|path| Preview {
                folder: folder.clone(),
                path: path.display().to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn preview_file_prefers_first_candidate() {
        let root = std::env::temp_dir().join(format!("apmanager-preview-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        assert!(preview_file(&root).is_none());
        fs::write(root.join("preview.png"), b"x").unwrap();
        assert_eq!(preview_file(&root).unwrap(), root.join("preview.png"));
        fs::write(root.join("preview.webp"), b"y").unwrap();
        assert_eq!(preview_file(&root).unwrap(), root.join("preview.webp"));
        let _ = fs::remove_dir_all(&root);
    }
}
