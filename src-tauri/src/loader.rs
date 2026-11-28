//! APMI 运行时的版本检测与在线更新
//!
//! 运行时不再随安装包分发：清单 `apmi.json` 与压缩包 `APMI-<版本>.zip`
//! 发布在 GitHub Release，由 [`crate::apmi`] 负责下载、校验与安装。
//! 本模块只保留命令层需要的「检查更新 / 更新」外壳。

use serde::Serialize;
use tauri::AppHandle;

use crate::apmi;
use crate::config;
use crate::paths;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub has_update: bool,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub checking: bool,
}

/// 当前生效的 APMI 运行时版本（未安装时为空字符串）
pub fn installed_version(app: &AppHandle) -> String {
    apmi::read_record(&paths::config_dir(app))
        .map(|record| record.version)
        .filter(|version| !version.is_empty())
        // 兼容从随包版本升级上来的旧安装：记录文件可能还没写入
        .or_else(|| config::load(app).loader_version.filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

/// 检查 APMI 运行时更新（联网拉取 Release 清单）
pub fn check(app: &AppHandle) -> Result<UpdateInfo, String> {
    let current = installed_version(app);
    let manifest = apmi::fetch_manifest()?;
    // 未安装时也算「有更新」，前端据此引导下载
    let has_update = current.is_empty() || apmi::version_lt(&current, &manifest.version);
    Ok(UpdateInfo {
        current,
        latest: Some(manifest.version),
        has_update,
        asset_name: None,
        asset_url: Some(manifest.url),
        checking: false,
    })
}

/// 下载并安装最新 APMI 运行时
pub fn update(app: &AppHandle) -> Result<Vec<String>, String> {
    apmi::install(app)
}
