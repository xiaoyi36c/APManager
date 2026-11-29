use std::fs;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub game_path: Option<String>,
    /// 游戏下载安装目录（官方启动器协议下载用）
    pub install_path: Option<String>,
    /// 自定义背景图的本地绝对路径
    pub wallpaper_path: Option<String>,
    /// 界面主题：light | dark | custom（自定义壁纸）
    pub theme: Option<String>,
    /// 界面基准字号（12–18）
    pub font_size: Option<u8>,
    /// 自动更新 3DMigoto 加载器
    pub auto_update: Option<bool>,
    /// 开发者模式：启用后侧栏显示「资源抓取」「调试模式」
    pub developer_mode: Option<bool>,
    /// 启动方式：direct（跳过官方启动器）| deeplink（渠道客户端 deep link 拉起，TapTap 唯一可用）
    /// | launcher（经官方启动器自动拉起）| shell | manual
    pub launch_mode: Option<String>,
    /// 分发渠道：taptap | official（见 game::CHANNELS）
    pub channel: Option<String>,
    /// 启动后等待游戏进程出现的超时（秒）
    pub launch_timeout: Option<u64>,
    /// 注入方式：direct（远程线程）| hook（全局窗口钩子）
    pub inject_mode: Option<String>,
    /// 在线更新后的 3DMigoto 版本
    pub loader_version: Option<String>,
    /// APMI 运行时目录（自定义安装位置，如 `E:\MOD\APMI`；空 = 默认 `<数据根>\APMI`）
    #[serde(default)]
    pub apmi_dir: Option<String>,
    pub version: String,
    pub updated: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            game_path: None,
            install_path: None,
            wallpaper_path: None,
            theme: None,
            font_size: None,
            auto_update: None,
            developer_mode: None,
            launch_mode: None,
            channel: None,
            launch_timeout: None,
            inject_mode: None,
            loader_version: None,
            apmi_dir: None,
            version: env!("CARGO_PKG_VERSION").to_string(),
            updated: 0,
        }
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn load(app: &AppHandle) -> AppConfig {
    let file = paths::config_file(app);
    match fs::read_to_string(&file) {
        Ok(raw) => serde_json::from_str::<AppConfig>(&raw).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

pub fn store(app: &AppHandle, cfg: &AppConfig) -> Result<(), String> {
    let dir = paths::config_dir(app);
    fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {}", e))?;

    let raw = serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {}", e))?;
    fs::write(paths::config_file(app), raw).map_err(|e| format!("写入配置失败: {}", e))?;
    Ok(())
}

pub fn save_game_path(app: &AppHandle, game_path: &str) -> Result<(), String> {
    let mut cfg = load(app);
    cfg.game_path = Some(game_path.to_string());
    cfg.version = env!("CARGO_PKG_VERSION").to_string();
    cfg.updated = now_secs();
    store(app, &cfg)
}

/// 保存游戏下载安装目录
pub fn save_install_path(app: &AppHandle, install_path: &str) -> Result<(), String> {
    let mut cfg = load(app);
    cfg.install_path = Some(install_path.to_string());
    cfg.updated = now_secs();
    store(app, &cfg)
}

pub fn set_wallpaper(app: &AppHandle, wallpaper_path: Option<String>) -> Result<(), String> {
    let mut cfg = load(app);
    cfg.wallpaper_path = wallpaper_path;
    cfg.updated = now_secs();
    store(app, &cfg)
}

/// 保存界面设置（主题 + 字号 + 自动更新 + 开发者模式），非法主题回退 light
pub fn set_ui_settings(
    app: &AppHandle,
    theme: &str,
    font_size: u8,
    auto_update: bool,
    developer: bool,
) -> Result<(), String> {
    let theme = match theme {
        "dark" | "custom" => theme,
        _ => "light",
    };
    let font_size = font_size.clamp(12, 18);

    let mut cfg = load(app);
    cfg.theme = Some(theme.to_string());
    cfg.font_size = Some(font_size);
    cfg.auto_update = Some(auto_update);
    cfg.developer_mode = Some(developer);
    cfg.updated = now_secs();
    store(app, &cfg)
}

/// 规范化写入的启动方式：未知值按 direct 处理（与前端可选项一致）
fn canonical_launch_mode(mode: &str) -> &'static str {
    match mode {
        "deeplink" => "deeplink",
        "launcher" => "launcher",
        "shell" => "shell",
        "manual" => "manual",
        _ => "direct",
    }
}

/// 读取启动方式并做渠道纠正
///
/// 缺省 manual（SDK 校验启动来源，直启会被拦）；带 deep link 的渠道（TapTap）
/// 若存成 direct，按 deeplink 处理——直启必被 SDK 拦下，再转 deep link 的表现
/// 就是「先直启一次、再拉 TapTap」，游戏窗口会白闪一下。
fn normalized_launch_mode(stored: Option<&str>, has_deep_link: bool) -> &'static str {
    let mode = match stored {
        Some("deeplink") => "deeplink",
        Some("launcher") => "launcher",
        Some("shell") => "shell",
        Some("direct") => "direct",
        _ => "manual",
    };
    if has_deep_link && mode == "direct" {
        "deeplink"
    } else {
        mode
    }
}

/// 启动方式与超时（direct | deeplink | launcher | shell | manual）
///
/// 默认 manual：游戏的蛮啾 SDK 会校验启动来源，直启被拦截（弹
/// 「请使用启动器启动游戏」），由用户从官方渠道启动、APManager 只注入最稳。
/// 若后续抓到官方渠道的启动参数，可在设置里切回 direct。
pub fn launch_settings(app: &AppHandle) -> (String, u64) {
    let cfg = load(app);
    let channel = crate::game::channel_by_id(cfg.channel.as_deref().unwrap_or("taptap"));
    let mode = normalized_launch_mode(cfg.launch_mode.as_deref(), channel.deep_link.is_some());
    (mode.to_string(), cfg.launch_timeout.unwrap_or(60).clamp(10, 300))
}

pub fn set_launch_settings(app: &AppHandle, mode: &str, timeout: u64) -> Result<(), String> {
    let mode = canonical_launch_mode(mode);
    let mut cfg = load(app);
    cfg.launch_mode = Some(mode.to_string());
    cfg.launch_timeout = Some(timeout.clamp(10, 300));
    cfg.updated = now_secs();
    store(app, &cfg)
}

/// 当前分发渠道（未知 / 未设置回退 TapTap）
pub fn channel(app: &AppHandle) -> &'static crate::game::Channel {
    let cfg = load(app);
    crate::game::channel_by_id(cfg.channel.as_deref().unwrap_or("taptap"))
}

pub fn set_channel(app: &AppHandle, id: &str) -> Result<(), String> {
    let mut cfg = load(app);
    cfg.channel = Some(crate::game::channel_by_id(id).id.to_string());
    cfg.updated = now_secs();
    store(app, &cfg)
}

/// 注入方式（direct | hook）
pub fn inject_mode(app: &AppHandle) -> String {
    let cfg = load(app);
    match cfg.inject_mode.as_deref() {
        Some("hook") => "hook".to_string(),
        _ => "direct".to_string(),
    }
}

pub fn set_inject_mode(app: &AppHandle, mode: &str) -> Result<(), String> {
    let mode = match mode {
        "hook" => "hook",
        _ => "direct",
    };
    let mut cfg = load(app);
    cfg.inject_mode = Some(mode.to_string());
    cfg.updated = now_secs();
    store(app, &cfg)
}

/// 记录在线更新后的 APMI 运行时版本
pub fn set_loader_version(app: &AppHandle, version: &str) -> Result<(), String> {
    let mut cfg = load(app);
    cfg.loader_version = Some(version.to_string());
    cfg.updated = now_secs();
    store(app, &cfg)
}

/// 保存 APMI 运行时目录（None / 空串 = 恢复默认目录）
pub fn set_apmi_dir(app: &AppHandle, dir: Option<&str>) -> Result<(), String> {
    let mut cfg = load(app);
    cfg.apmi_dir = dir
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty());
    cfg.updated = now_secs();
    store(app, &cfg)
}

#[cfg(test)]
mod tests {
    use super::{canonical_launch_mode, normalized_launch_mode};

    #[test]
    fn deeplink_survives_round_trip() {
        // 设置里选「TapTap」存 deeplink，读回也必须是 deeplink（旧版会存成 direct）
        assert_eq!(canonical_launch_mode("deeplink"), "deeplink");
        assert_eq!(normalized_launch_mode(Some("deeplink"), true), "deeplink");
    }

    #[test]
    fn deep_link_channel_never_starts_directly() {
        // TapTap 渠道：直启必被 SDK 拦下，读配置时直接纠正为 deep link
        assert_eq!(normalized_launch_mode(Some("direct"), true), "deeplink");
        // 官网渠道没有 deep link，direct 保持原样
        assert_eq!(normalized_launch_mode(Some("direct"), false), "direct");
        // 缺省仍是 manual（只注入，由用户自己启动）
        assert_eq!(normalized_launch_mode(None, true), "manual");
        // 其它方式不受渠道纠正影响
        assert_eq!(normalized_launch_mode(Some("launcher"), true), "launcher");
        assert_eq!(normalized_launch_mode(Some("manual"), true), "manual");
    }
}
