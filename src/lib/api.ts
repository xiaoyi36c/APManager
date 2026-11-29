import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

import type {
  ApmiAdoptResult,
  ApmiApplyResult,
  ApmiInstance,
  ApmiOptions,
  ApmiStatus,
  AppInfo,
  CharacterPreview,
  DebugOption,
  DebugState,
  DumpFile,
  LaunchOutcome,
  LaunchSettings,
  LoaderUpdateInfo,
  ModHotkey,
  ModItem,
  ModMeta,
  ModToggle,
  PatcherCheck,
  Status,
  UiSettings,
} from "../types";
import { isTauri, PREVIEW_NOTICE } from "./tauri-env";

/** 浏览器预览下直接给出可读提示，而不是裸的 invoke 报错 */
function guard<T>(task: () => Promise<T>): Promise<T> {
  if (!isTauri) {
    return Promise.reject(new Error(PREVIEW_NOTICE));
  }
  return task();
}

/**
 * Tauri v2 会自动把 Rust 侧的 snake_case 参数转成 camelCase，
 * 因此这里统一使用 camelCase 传参。
 */
export const api = {
  appInfo: () => guard(() => invoke<AppInfo>("app_info")),
  status: () => guard(() => invoke<Status>("get_status")),
  /** 自动检测全部游戏安装（多平台：TapTap 渠道版 / 官网直装版，含归属渠道） */
  detectGames: () =>
    guard(() => invoke<{ path: string; channel: string }[]>("detect_games")),
  pickGameFolder: (start: string) =>
    guard(() => invoke<string | null>("pick_game_folder", { start })),
  validateGameRoot: (gameRoot: string) =>
    guard(() => invoke<boolean>("validate_game_root", { gameRoot })),
  saveGamePath: (path: string) => guard(() => invoke<void>("save_game_path", { path })),
  install: (gameRoot: string) => guard(() => invoke<string[]>("install", { gameRoot })),
  uninstall: (gameRoot: string) => guard(() => invoke<string[]>("uninstall", { gameRoot })),
  /** 启动游戏（注入 3DMigoto，游戏退出后自动还原） */
  launchGame: (gameRoot: string) =>
    guard(() => invoke<LaunchOutcome>("launch_game", { gameRoot })),
  /** 官方启动器协议：版本 / 下载状态检查 */
  patcherCheck: () => guard(() => invoke<PatcherCheck>("patcher_check")),
  /** 开始下载 / 更新游戏（path = 安装根目录），返回目标版本号 */
  patcherStart: (path: string) =>
    guard(() => invoke<string>("patcher_start", { path })),
  patcherState: () =>
    guard(() => invoke<{ state: "idle" | "running" | "paused" }>("patcher_state")),
  patcherPause: () => guard(() => invoke<void>("patcher_pause")),
  patcherResume: () => guard(() => invoke<void>("patcher_resume")),
  patcherCancel: () => guard(() => invoke<void>("patcher_cancel")),
  saveInstallPath: (path: string) =>
    guard(() => invoke<void>("save_install_path", { path })),
  /** 取消注入，把游戏目录还原为原版 */
  restoreLoader: (gameRoot: string) =>
    guard(() => invoke<string[]>("restore_loader", { gameRoot })),
  getLaunchSettings: () =>
    guard(async () => {
      const [mode, timeout] = await invoke<[string, number]>("get_launch_settings");
      return normalizeLaunchSettings(mode, timeout);
    }),
  setLaunchSettings: (mode: string, timeout: number) =>
    guard(() => invoke<void>("set_launch_settings", { mode, timeout })),
  /** 分发渠道：taptap | official */
  getChannel: () => guard(() => invoke<string>("get_channel")),
  listChannels: () => guard(() => invoke<[string, string][]>("list_channels")),
  setChannel: (id: string) => guard(() => invoke<void>("set_channel", { id })),
  /** 注入方式：direct（远程线程）；hook 为旧配置兼容值，行为等同 direct */
  getInjectMode: () => guard(() => invoke<string>("get_inject_mode")),
  setInjectMode: (mode: string) => guard(() => invoke<void>("set_inject_mode", { mode })),
  /** 注入器信息（注入器已内置原生实现，无外部 dll） */
  getInjectorInfo: () =>
    guard(() =>
      invoke<{
        name: string;
        supportsDirect: boolean;
        supportsHook: boolean;
        diagnostics: null;
      }>("get_injector_info"),
    ),
  openFolder: (path: string) => guard(() => invoke<void>("open_folder", { path })),
  openModsDir: (gameRoot: string) => guard(() => invoke<void>("open_mods_dir", { gameRoot })),
  openShaderFixesDir: (gameRoot: string) =>
    guard(() => invoke<void>("open_shaderfixes_dir", { gameRoot })),
  listMods: (gameRoot: string) => guard(() => invoke<ModItem[]>("list_mods", { gameRoot })),
  /** Mods 下的一级目录（含空目录），侧栏显示用户新建的目录 */
  listModFolders: (gameRoot: string) =>
    guard(() => invoke<string[]>("list_mod_folders", { gameRoot })),
  /** 各角色已保存的预览图（folder → 本地绝对路径） */
  listCharacterPreviews: (gameRoot: string) =>
    guard(() => invoke<CharacterPreview[]>("list_character_previews", { gameRoot })),
  /** 在桌面创建「APManager 快速启动」快捷方式（双击即自动启动注入） */
  createDesktopShortcut: () => guard(() => invoke<string>("create_desktop_shortcut")),
  toggleMod: (gameRoot: string, name: string) =>
    guard(() => invoke<ModToggle>("toggle_mod", { gameRoot, name })),
  /** 新建角色 / 场景目录（角色用原名，场景等补分类前缀） */
  createModFolder: (gameRoot: string, name: string, category: string) =>
    guard(() => invoke<string[]>("create_mod_folder", { gameRoot, name, category })),
  renameModFolder: (gameRoot: string, from: string, to: string) =>
    guard(() => invoke<string[]>("rename_mod_folder", { gameRoot, from, to })),
  deleteModFolder: (gameRoot: string, name: string) =>
    guard(() => invoke<string[]>("delete_mod_folder", { gameRoot, name })),
  /** 在资源管理器打开角色目录（空串 = Mods 根） */
  openModFolder: (gameRoot: string, folder: string) =>
    guard(() => invoke<void>("open_mod_folder", { gameRoot, folder })),
  renameMod: (gameRoot: string, name: string, newName: string) =>
    guard(() => invoke<ModItem[]>("rename_mod", { gameRoot, name, newName })),
  deleteMod: (gameRoot: string, name: string) =>
    guard(() => invoke<ModItem[]>("delete_mod", { gameRoot, name })),

  /** 备注 / 置顶：写配置目录的 mod_meta.json，不改动 Mod 文件夹 */
  getModMeta: () => guard(() => invoke<ModMeta>("get_mod_meta")),
  setModNote: (name: string, note: string) =>
    guard(() => invoke<ModMeta>("set_mod_note", { name, note })),
  setModPinned: (name: string, pinned: boolean) =>
    guard(() => invoke<ModMeta>("set_mod_pinned", { name, pinned })),

  /** 外观分区：新建 / 删除自定义分区，以及把某个 Mod 归档到分区 */
  createModSection: (character: string, name: string, subtitle: string) =>
    guard(() => invoke<ModMeta>("create_mod_section", { character, name, subtitle })),
  deleteModSection: (id: string) => guard(() => invoke<ModMeta>("delete_mod_section", { id })),
  setModSection: (name: string, section: string) =>
    guard(() => invoke<ModMeta>("set_mod_section", { name, section })),
  /** 保存某个角色目录的自定义 Mod 顺序（「自定义」排序） */
  setModOrder: (folder: string, order: string[]) =>
    guard(() => invoke<ModMeta>("set_mod_order", { folder, order })),

  /** 只读解析 Mod 的 ini，拿到声明的快捷键 */
  listModHotkeys: (name: string) => guard(() => invoke<ModHotkey[]>("list_mod_hotkeys", { name })),
  /** 整组启用 / 停用 */
  setFolderEnabled: (gameRoot: string, folder: string, enabled: boolean) =>
    guard(() => invoke<ModItem[]>("set_folder_enabled", { gameRoot, folder, enabled })),
  /** 单选模式：启用目标并停用同目录其它 mod */
  toggleModSingle: (gameRoot: string, name: string) =>
    guard(() => invoke<ModItem[]>("toggle_mod_single", { gameRoot, name })),
  /** 选择要导入的 mod 文件（多选 ini/zip）或文件夹 */
  pickModSources: (mode: "files" | "folder") =>
    guard(() => invoke<string[]>("pick_mod_sources", { mode })),
  importMods: (gameRoot: string, folder: string, sources: string[]) =>
    guard(() => invoke<ModItem[]>("import_mods", { gameRoot, folder, sources })),
  openExternal: (url: string) =>
    isTauri ? openUrl(url) : Promise.reject(new Error(PREVIEW_NOTICE)),
  getWallpaper: () => guard(() => invoke<string | null>("get_wallpaper")),
  setWallpaper: (path: string | null) =>
    guard(() => invoke<void>("set_wallpaper", { path })),
  pickWallpaper: () => guard(() => invoke<string | null>("pick_wallpaper")),
  getUiSettings: () =>
    guard(async () => {
      const raw = await invoke<{
        theme: string;
        font_size: number;
        auto_update: boolean;
        developer: boolean;
      }>("get_ui_settings");
      return normalizeUiSettings(raw.theme, raw.font_size, raw.auto_update, raw.developer);
    }),
  setUiSettings: (theme: string, fontSize: number, autoUpdate: boolean, developer: boolean) =>
    guard(() => invoke<void>("set_ui_settings", { theme, fontSize, autoUpdate, developer })),
  getDebugState: (gameRoot: string) =>
    guard(() => invoke<DebugState>("get_debug_state", { gameRoot })),
  setDebugOption: (gameRoot: string, option: DebugOption, enabled: boolean) =>
    guard(() => invoke<DebugState>("set_debug_option", { gameRoot, option, enabled })),
  /** 向游戏发送一次按键（没有小键盘时的替代方案） */
  sendGameKey: (key: string) => guard(() => invoke<string>("send_game_key", { key })),
  checkLoaderUpdate: () =>
    guard(() => invoke<LoaderUpdateInfo>("check_loader_update")),
  updateLoader: () => guard(() => invoke<string[]>("update_loader")),
  /** APMI 运行时安装状态 */
  apmiStatus: () => guard(() => invoke<ApmiStatus>("apmi_status")),
  /** 下载并安装最新 APMI 运行时（进度走 apmi-progress 事件） */
  apmiInstall: () => guard(() => invoke<string[]>("apmi_install")),
  /** 检测 APMI 目录里已有的 APMI 实例（版本 / 文件 / 用户数据） */
  apmiInspect: () => guard(() => invoke<ApmiInstance>("apmi_inspect")),
  /** 读取 d3dx.ini 的可自定义开关 */
  apmiReadOptions: () => guard(() => invoke<ApmiOptions>("apmi_read_options")),
  /** 写入自定义开关（写前自动备份 d3dx.ini） */
  apmiWriteOptions: (options: ApmiOptions) =>
    guard(() => invoke<ApmiApplyResult>("apmi_write_options", { options })),
  /** 接管已有 APMI：source 为空时接管 APMI 目录现有文件 */
  apmiAdopt: (source: string | null) =>
    guard(() => invoke<ApmiAdoptResult>("apmi_adopt", { source })),
  /** 选择已有 APMI 目录 */
  pickApmiDir: (start: string) =>
    guard(() => invoke<string | null>("pick_apmi_dir", { start })),
  /** 切换 APMI 运行时目录（空串 = 恢复默认 `<数据根>\APMI`） */
  setApmiDir: (path: string) =>
    guard(() => invoke<string[]>("set_apmi_dir", { path })),
  /** 壁纸标题栏区域是否为浅色（浅色 → 深色图标） */
  wallpaperTitlebarLight: () =>
    guard(() => invoke<boolean>("wallpaper_titlebar_light")),
  /** 显隐调试悬浮窗 */
  toggleOverlay: () => guard(() => invoke<boolean>("toggle_overlay")),
  /** 3DMigoto 日志尾部 */
  readLoaderLog: (gameRoot: string, lines?: number) =>
    guard(() =>
      invoke<string[]>("read_loader_log", { gameRoot, lines: lines ?? 40 }),
    ),
  /** ShaderFixes dump 列表（含备注） */
  listDumps: (gameRoot: string) =>
    guard(() => invoke<DumpFile[]>("list_dumps", { gameRoot })),
  /** 为 dump 添加备注并创建归档文件夹 */
  saveModelNote: (gameRoot: string, file: string, note: string) =>
    guard(() => invoke<DumpFile[]>("save_model_note", { gameRoot, file, note })),
};

function normalizeUiSettings(
  theme: string,
  fontSize: number,
  autoUpdate: boolean,
  developer: boolean,
): UiSettings {
  return {
    theme: theme === "dark" || theme === "custom" ? theme : "light",
    fontSize: Math.min(18, Math.max(12, Math.round(fontSize) || 14)),
    autoUpdate: Boolean(autoUpdate),
    developer: Boolean(developer),
  };
}

/** 启动方式与超时（非法值回退到默认） */
function normalizeLaunchSettings(mode: string, timeout: number): LaunchSettings {
  return {
    mode:
      mode === "launcher" || mode === "shell" || mode === "manual" ? mode : "direct",
    timeout: Math.min(300, Math.max(10, Math.round(timeout) || 30)),
  };
}

/** 把本地文件路径转成可在 WebView 中显示的 asset:// 地址 */
export function assetSrc(path: string | null): string | null {
  if (!path || !isTauri) {
    return null;
  }
  return convertFileSrc(path);
}

/** 壁纸专用的 asset:// 地址（与 assetSrc 相同，保留语义化名字） */
export function wallpaperSrc(path: string | null): string | null {
  return assetSrc(path);
}
