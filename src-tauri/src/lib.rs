mod apmi;
mod apmi_custom;
mod commands;
mod config;
mod debug;
mod game;
mod hotkeys;
mod inject;
mod injector;
mod install;
mod keys;
mod loader;
mod modmeta;
mod mods;
mod net;
mod overlay;
mod patcher;
mod paths;
mod previews;
mod shortcut;
mod spawn;
mod window;

/// 悬浮窗全局快捷键的处理：转发到后台线程切换悬浮窗
fn overlay_shortcut_handler(
    app: &tauri::AppHandle,
    _shortcut: &tauri_plugin_global_shortcut::Shortcut,
    event: tauri_plugin_global_shortcut::ShortcutEvent,
) {
    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
        // handler 在主线程（事件循环）里执行，不能同步建窗，
        // 否则与 toggle_overlay 一样会死锁；转发到后台线程。
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = overlay::toggle(&app) {
                eprintln!("切换悬浮窗失败: {}", e);
            }
        });
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 全局快捷键注册失败不能让整个应用起不来：
    // 典型场景是已经有一个 APManager 在运行（热键被它占着），此时再启动会报
    // 「HotKey already registered」。降级为无快捷键启动，悬浮窗仍可从界面打开。
    let shortcut_plugin = match tauri_plugin_global_shortcut::Builder::new()
        .with_shortcuts(["ctrl+shift+h"])
    {
        Ok(builder) => builder.with_handler(overlay_shortcut_handler),
        Err(e) => {
            eprintln!(
                "[apmanager] 全局快捷键 Ctrl+Shift+H 注册失败（可能已有另一个 APManager 在运行，或快捷键被其他程序占用）：{}。悬浮窗快捷键本次不可用，其余功能不受影响。",
                e
            );
            tauri_plugin_global_shortcut::Builder::new().with_handler(|_app, _shortcut, _event| {})
        }
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(shortcut_plugin.build())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_status,
            commands::detect_games,
            commands::pick_game_folder,
            commands::validate_game_root,
            commands::save_game_path,
            commands::get_wallpaper,
            commands::set_wallpaper,
            commands::pick_wallpaper,
            commands::wallpaper_titlebar_light,
            commands::get_ui_settings,
            commands::set_ui_settings,
            commands::get_debug_state,
            commands::set_debug_option,
            commands::send_game_key,
            commands::check_loader_update,
            commands::update_loader,
            commands::apmi_status,
            commands::apmi_install,
            commands::apmi_inspect,
            commands::apmi_read_options,
            commands::apmi_write_options,
            commands::apmi_adopt,
            commands::pick_apmi_dir,
            commands::set_apmi_dir,
            commands::toggle_overlay,
            commands::read_loader_log,
            commands::list_dumps,
            commands::save_model_note,
            commands::install,
            commands::uninstall,
            commands::launch_game,
            commands::restore_loader,
            commands::get_launch_settings,
            commands::set_launch_settings,
            commands::get_channel,
            commands::list_channels,
            commands::set_channel,
            commands::get_inject_mode,
            commands::set_inject_mode,
            commands::get_injector_info,
            commands::open_folder,
            commands::open_mods_dir,
            commands::open_shaderfixes_dir,
            commands::list_mods,
            commands::list_mod_folders,
            commands::list_character_previews,
            commands::toggle_mod,
            commands::create_mod_folder,
            commands::rename_mod_folder,
            commands::delete_mod_folder,
            commands::open_mod_folder,
            commands::rename_mod,
            commands::delete_mod,
            commands::get_mod_meta,
            commands::set_mod_note,
            commands::set_mod_pinned,
            commands::create_mod_section,
            commands::delete_mod_section,
            commands::set_mod_section,
            commands::set_mod_order,
            commands::list_mod_hotkeys,
            commands::set_folder_enabled,
            commands::toggle_mod_single,
            commands::pick_mod_sources,
            commands::import_mods,
            commands::create_desktop_shortcut,
            commands::patcher_check,
            commands::patcher_start,
            commands::patcher_state,
            commands::patcher_pause,
            commands::patcher_resume,
            commands::patcher_cancel,
            commands::save_install_path
        ])
        .manage(patcher::PatcherState::default())
        .setup(|app| {
            // 初始化 APMI 目录（默认 <安装目录>\data\APMI，可在设置里改到任意位置）：
            // 必须在任何命令使用 paths::apmi_dir() 之前完成，否则会退化成相对路径
            let apmi_dir = paths::init_apmi_dir(app.handle());
            eprintln!("[apmanager] APMI 目录: {}", apmi_dir.display());
            // 迁移旧版随包资源留在工作目录里的遗留文件
            for line in paths::cleanup_legacy_loader(&apmi_dir) {
                eprintln!("[apmanager] {}", line);
            }

            // 补齐 Mods\<角色名>\ 等目录：侧栏列出的角色必须真实存在于磁盘
            for line in apmi::ensure_workspace() {
                eprintln!("[apmanager] {}", line);
            }

            // 残留自愈：旧版把加载器拷进游戏目录，升级后启动时顺手清掉
            let cfg = config::load(app.handle());
            if let Some(root) = cfg.game_path.filter(|p| !p.is_empty()) {
                for line in inject::cleanup_legacy(std::path::Path::new(&root)) {
                    eprintln!("[apmanager] {}", line);
                }
            }

            // 桌面快捷方式带 `--launch` 打开：等前端挂载并订阅事件后，
            // 通知它自动执行「启动游戏」（前端走同一套注入流程与日志）
            if std::env::args().any(|arg| arg == shortcut::LAUNCH_ARG) {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    use tauri::Emitter;
                    if let Err(e) = handle.emit("auto-launch", ()) {
                        eprintln!("[apmanager] 发送 auto-launch 事件失败: {}", e);
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("启动 APManager 失败")
        .run(|_app, event| {
            // 退出前卸载注入钩子：否则 3dmloader 的互斥体会残留，
            // 下次启动游戏会报「注入器被占用」
            if let tauri::RunEvent::Exit = event {
                let _ = inject::stop();
            }
        });
}
