import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { App as AntdApp, ConfigProvider, Modal, theme } from "antd";
import zhCN from "antd/locale/zh_CN";
import { getCurrentWindow } from "@tauri-apps/api/window";

import { CharactersView } from "./components/CharactersView";
import { DebugView } from "./components/DebugView";
import { DumpsView } from "./components/DumpsView";
import { GameCard } from "./components/GameCard";
import { HomeView } from "./components/HomeView";
import { LogsView } from "./components/LogsView";
import { OverlayWindow } from "./components/OverlayWindow";
import { Rail } from "./components/Rail";
import { SettingsView } from "./components/SettingsView";
import { SidePanel } from "./components/SidePanel";
import { TitleBar } from "./components/TitleBar";
import { NAV_ENTRIES } from "./components/Nav";
import type { NavEntry } from "./components/Nav";
import { PanelResizer } from "./components/PanelResizer";
import { CHANNEL_LABELS, DEFAULT_GAME_EXE, REPO_URL } from "./constants";
import { useLauncher } from "./hooks/useLauncher";
import { wallpaperSrc } from "./lib/api";
import { wallpaperTint } from "./lib/wallpaperTint";
import homeVideo from "./assets/home-bg.mp4";
import { isTauri } from "./lib/tauri-env";
import type { DumpFilter, LogFilter, View } from "./types";

/** 浏览器预览时可用 ?view=characters/debug/settings 直达对应页面 */
function initialView(): View {
  const v = new URLSearchParams(window.location.search).get("view");
  return NAV_ENTRIES.some((item) => item.key === v) || v === "settings"
    ? (v as View)
    : "home";
}

export default function App() {
  // 浏览器预览：?view=overlay 直接渲染调试悬浮窗（无 Tauri 运行时，接口会提示不可用）
  if (!isTauri && new URLSearchParams(window.location.search).get("view") === "overlay") {
    return <OverlayWindow />;
  }

  // 悬浮窗窗口渲染精简调试界面（与主窗口共用前端，按 label 区分）
  if (isTauri && getCurrentWindow().label === "overlay") {
    return <OverlayWindow />;
  }

  return <MainWindow />;
}

function MainWindow() {
  const launcher = useLauncher();
  const [view, setView] = useState<View>(initialView);
  const [query, setQuery] = useState("");
  // 角色页侧栏选中的目录（点二级条目选中，不走搜索框）
  const [selectedFolder, setSelectedFolder] = useState<string | null>(null);
  const [dumpFilter, setDumpFilter] = useState<DumpFilter>({ kind: "all", file: null });
  const [logFilter, setLogFilter] = useState<LogFilter>("all");
  const [sectionId, setSectionId] = useState<string | null>(null);
  // 中间栏宽度：拖拽分界线调整，本地记忆
  const [panelWidth, setPanelWidth] = useState(() => {
    const saved = Number(window.localStorage.getItem("apmanager.panelWidth"));
    return saved >= 200 && saved <= 400 ? saved : 246;
  });
  const changePanelWidth = useCallback((width: number) => {
    setPanelWidth(width);
    window.localStorage.setItem("apmanager.panelWidth", String(width));
  }, []);
  const [confirmUninstall, setConfirmUninstall] = useState(false);

  // 开发者模式关闭时隐藏抓取 / 调试 / 日志等 devOnly 导航
  const navEntries = useMemo<NavEntry[]>(
    () =>
      launcher.developer
        ? NAV_ENTRIES
        : NAV_ENTRIES.filter((entry) => !entry.devOnly),
    [launcher.developer],
  );

  // 当前页被隐藏（如刚关闭开发者模式）时回退首页
  useEffect(() => {
    if (view !== "settings" && !navEntries.some((entry) => entry.key === view)) {
      setView("home");
    }
  }, [navEntries, view]);

  // 稳定引用，配合子组件 memo 避免无谓重渲染
  const requestUninstall = useCallback(() => setConfirmUninstall(true), []);
  const cancelUninstall = useCallback(() => setConfirmUninstall(false), []);
  const confirmUninstallAction = useCallback(() => {
    setConfirmUninstall(false);
    void launcher.uninstall();
  }, [launcher.uninstall]);

  const selectView = useCallback((next: View) => {
    setView(next);
    // 切页回到干净状态：搜索清空，筛选复位，避免"进来就是筛过的"
    setQuery("");
    setSelectedFolder(null);
    setDumpFilter({ kind: "all", file: null });
    setLogFilter("all");
    setSectionId(null);
  }, []);

  // 预览模式支持 ?theme=dark / ?theme=light 快速检查两套主题（桌面端仍读设置）
  const previewTheme = !isTauri
    ? new URLSearchParams(window.location.search).get("theme")
    : null;
  const uiTheme =
    previewTheme === "dark" || previewTheme === "light" ? previewTheme : launcher.uiTheme;

  // 自定义主题且设置了壁纸时才铺背景；深色主题整体切深色算法
  const bg = wallpaperSrc(launcher.wallpaper);
  const custom = uiTheme === "custom";
  const dark = uiTheme === "dark";
  const wallpaperOn = custom && bg !== null;

  // 壁纸主色调：中间栏 / 内容区用它派生"模糊色系"底色
  const [wallTint, setWallTint] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    if (wallpaperOn && bg) {
      void wallpaperTint(bg).then((tint) => {
        if (!cancelled) {
          setWallTint(tint);
        }
      });
    } else {
      setWallTint(null);
    }
    return () => {
      cancelled = true;
    };
  }, [wallpaperOn, bg]);

  useEffect(() => {
    document.documentElement.style.colorScheme = dark ? "dark" : "light";
  }, [dark]);

  // 桌面端：标记根元素，供窗口相关的全局样式使用
  useEffect(() => {
    document.documentElement.classList.toggle("tauri-root", isTauri);
  }, []);

  // 首页且没有自定义壁纸时，官方视频铺满整个窗口（图标栏与侧栏透明浮在视频上）
  const videoOn = view === "home" && !wallpaperOn;

  // 角色页已把中间栏的检索 / 分类 / 筛选并入内容区：该页只保留图标栏 + 内容栏
  const showPanel = view !== "home" && view !== "characters";

  // 视频层始终挂载（离开首页时暂停播放），靠 opacity 与内容页交叉淡出：
  // 若在切页瞬间卸载，照片与深色 / 浅色内容页之间会硬切一下
  const videoRef = useRef<HTMLVideoElement | null>(null);
  useEffect(() => {
    const el = videoRef.current;
    if (!el) {
      return;
    }
    if (videoOn) {
      void el.play().catch(() => {});
    } else {
      el.pause();
    }
  }, [videoOn, wallpaperOn]);

  // 当前生效渠道：优先后端返回的展示名，浏览器预览等无后端时退回本地映射
  const channelLabel =
    launcher.channels.find((c) => c.id === launcher.channel)?.name ??
    CHANNEL_LABELS[launcher.channel] ??
    launcher.channel;

  return (
    <ConfigProvider
      locale={zhCN}
      // antd v6 弹层默认挂进 body 末尾一个 0 高占位 DIV，坐标计算会飞出屏幕外；
      // 显式指定挂到 body，保证 Tooltip / Dropdown 等定位正常
      getPopupContainer={() => document.body}
      theme={{
        algorithm: dark ? theme.darkAlgorithm : theme.defaultAlgorithm,
        token: {
          borderRadius: 10,
          colorPrimary: dark ? "#6cb0ff" : "#2f7bff",
          colorInfo: dark ? "#6cb0ff" : "#2f7bff",
          colorText: dark ? "#e8ecf4" : "#182033",
          colorBgBase: dark ? "#1c2433" : "#ffffff",
          controlHeight: 36,
          fontSize: launcher.fontSize,
          fontFamily: '"Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif',
        },
        // 弹窗挂在 body 下，用不到 .app-shell 里的深色变量；这里对齐页面卡的底色，
        // 避免深色主题下弹窗被 antd 算法派生成偏蓝的色块
        components: {
          Modal: {
            contentBg: dark ? "#232c3c" : "#ffffff",
            headerBg: dark ? "#232c3c" : "#ffffff",
          },
        },
      }}
    >
      <AntdApp>
        <div
          className={`app-shell${wallpaperOn ? " has-wallpaper" : ""}${
            dark ? " theme-dark" : ""
          }${videoOn ? " has-video" : ""}`}
          style={
            wallpaperOn
              ? ({
                  backgroundImage: `url(${bg})`,
                  backgroundSize: "cover",
                  backgroundPosition: "center",
                  "--wall-tint": wallTint ?? undefined,
                } as React.CSSProperties)
              : undefined
          }
        >
          {!wallpaperOn && (
            <div className={`shell-video${videoOn ? " is-on" : ""}`} aria-hidden="true">
              <video ref={videoRef} autoPlay muted loop playsInline>
                <source src={homeVideo} type="video/mp4" />
              </video>
            </div>
          )}
          <TitleBar
            overlay={wallpaperOn || videoOn}
            adaptiveDark={wallpaperOn && launcher.titlebarLight}
          />

          {!isTauri && (
            <p className="preview-banner" role="status">
              浏览器预览模式：未检测到 Tauri 运行时，安装、启动等桌面功能不可用。
            </p>
          )}

          <div className="shell-main">
            {/* 图标栏（固定宽）+ 中间栏（可拖宽），与内容栏连成一体 */}
            <div
              className="sidebar"
              style={{ "--panel-w": `${panelWidth}px` } as React.CSSProperties}
            >
              <Rail
                view={view}
                gameRunning={launcher.status.gameRunning}
                navEntries={navEntries}
                onSelect={selectView}
                onOpenRepo={() => launcher.openExternal(REPO_URL)}
              />

              {/* 首页不显示中间面板（侧栏收窄为图标栏，框架不变） */}
              {showPanel && (
                <SidePanel
                  view={view}
                  query={query}
                  dumps={launcher.dumps}
                  dumpFilter={dumpFilter}
                  logFilter={logFilter}
                  sectionId={sectionId}
                  navEntries={navEntries}
                  onQueryChange={setQuery}
                  onDumpFilterChange={setDumpFilter}
                  onLogFilterChange={setLogFilter}
                  onJumpSection={setSectionId}
                  onSelect={selectView}
                />
              )}

              {showPanel && (
                <PanelResizer width={panelWidth} onWidthChange={changePanelWidth} />
              )}
            </div>

            {/* .stage 本身常驻：切页时它的底色与视频做交叉淡出，不能随页面卸载；
                key=view 挂在内层，让内容卡每次切页都重播入场动画 */}
            <main className={`stage${view === "home" ? " stage-home" : ""}`}>
              <div key={view} className="stage-body">
                {view === "home" && (
                  <HomeView
                    onDark={wallpaperOn || dark}
                    badge={
                      wallpaperOn
                        ? launcher.titlebarLight
                          ? "glass-light"
                          : "glass-dark"
                        : "plain"
                    }
                    status={launcher.status}
                    channelLabel={channelLabel}
                    installs={launcher.installs}
                    gamePath={launcher.path}
                    onSelectInstall={launcher.applyInstall}
                    busy={launcher.busy}
                    version={launcher.info?.version ?? null}
                    loaderUpdate={launcher.loaderUpdate}
                    apmi={launcher.apmi}
                    apmiProgress={launcher.apmiProgress}
                    onInstallApmi={launcher.installApmi}
                    patcherCheck={launcher.patcherCheck}
                    patcherRun={launcher.patcherRun}
                    patcherProgress={launcher.patcherProgress}
                    onLaunch={launcher.launchGame}
                    onInstall={launcher.install}
                    onDownload={launcher.startGameDownload}
                    onPauseDownload={launcher.pauseGameDownload}
                    onResumeDownload={launcher.resumeGameDownload}
                    onCancelDownload={launcher.cancelGameDownload}
                    onCheckUpdate={launcher.checkLoaderUpdate}
                    onRestore={launcher.restoreLoader}
                    onAddShortcut={launcher.createDesktopShortcut}
                    onOpenMod={launcher.openModsDir}
                    onOpenShaderFixes={launcher.openShaderFixesDir}
                    onOpenGameDir={launcher.openGameDir}
                  />
                )}

                {view === "characters" && (
                  <CharactersView
                    mods={launcher.mods}
                    folders={launcher.folders}
                    previews={launcher.previews}
                    busy={launcher.busy}
                    query={query}
                    selectedFolder={selectedFolder}
                    onSelectFolder={setSelectedFolder}
                    onQueryChange={setQuery}
                    onClearQuery={() => setQuery("")}
                    actions={{
                      createFolder: launcher.createFolder,
                      renameFolder: launcher.renameFolder,
                      deleteFolder: launcher.deleteFolder,
                      openModFolder: launcher.openModFolder,
                      openFolderPath: launcher.openFolderPath,
                      toggleMod: launcher.toggleMod,
                      toggleModSingle: launcher.toggleModSingle,
                      renameMod: launcher.renameMod,
                      deleteMod: launcher.deleteMod,
                      setFolderEnabled: launcher.setFolderEnabled,
                      pickModSources: launcher.pickModSources,
                      importMods: launcher.importMods,
                      refresh: launcher.refreshMods,
                    }}
                  />
                )}

                {view === "debug" && (
                  <DebugView
                    debug={launcher.debug}
                    busy={launcher.busy !== null}
                    gameRunning={launcher.status.gameRunning}
                    overlayVisible={launcher.overlayVisible}
                    onToggleDebug={launcher.toggleDebug}
                    onToggleOverlay={launcher.toggleOverlay}
                    onOpenMod={launcher.openModsDir}
                    onOpenShaderFixes={launcher.openShaderFixesDir}
                    onOpenGameDir={launcher.openGameDir}
                  />
                )}

                {view === "dumps" && (
                  <DumpsView
                    dumps={launcher.dumps}
                    filter={dumpFilter}
                    query={query}
                    busy={launcher.busy === "note"}
                    onRefresh={launcher.refreshDumps}
                    onSaveNote={launcher.saveModelNote}
                    onOpenShaderFixes={launcher.openShaderFixesDir}
                  />
                )}

                {view === "logs" && (
                  <LogsView
                    level={logFilter}
                    query={query}
                    onClearLogs={launcher.clearLogs}
                    onOpenMod={launcher.openModsDir}
                    onOpenShaderFixes={launcher.openShaderFixesDir}
                    onOpenGameDir={launcher.openGameDir}
                  />
                )}

                {view === "settings" && (
                  <SettingsView
                    theme={launcher.uiTheme}
                    fontSize={launcher.fontSize}
                    autoUpdate={launcher.autoUpdate}
                    developer={launcher.developer}
                    launchMode={launcher.launchMode}
                    launchTimeout={launcher.launchTimeout}
                    channel={launcher.channel}
                    channels={launcher.channels}
                    injectMode={launcher.injectMode}
                    loaderUpdate={launcher.loaderUpdate}
                    apmi={launcher.apmi}
                    onInstallApmi={launcher.installApmi}
                    onRefreshApmi={() => {
                      void launcher.refreshApmi();
                    }}
                    onOpenPath={launcher.openFolderPath}
                    onOpenModsDir={launcher.openModsDir}
                    onChangeApmiDir={launcher.changeApmiDir}
                    onResetApmiDir={launcher.resetApmiDir}
                    wallpaper={launcher.wallpaper}
                    busy={launcher.busy}
                    version={launcher.info?.version ?? null}
                    onThemeChange={launcher.setUiTheme}
                    onFontSizeChange={launcher.setFontSize}
                    onAutoUpdateChange={launcher.setAutoUpdate}
                    onDeveloperChange={launcher.setDeveloper}
                    onLaunchSettingsChange={launcher.updateLaunchSettings}
                    onChannelChange={launcher.updateChannel}
                    onInjectModeChange={launcher.updateInjectMode}
                    onCheckUpdate={launcher.checkLoaderUpdate}
                    onUpdateLoader={launcher.performLoaderUpdate}
                    onPickWallpaper={launcher.chooseWallpaper}
                    onClearWallpaper={launcher.clearWallpaper}
                  >
                    <GameCard
                      path={launcher.path}
                      pathValid={launcher.pathValid}
                      onPathChange={launcher.setPath}
                      status={launcher.status}
                      gameExe={launcher.info?.gameExe ?? DEFAULT_GAME_EXE}
                      busy={launcher.busy}
                      loaderUpdate={launcher.loaderUpdate}
                      installs={launcher.installs}
                      onApplyInstall={launcher.applyInstall}
                      onDetect={launcher.detect}
                      onBrowse={launcher.browse}
                      onInstall={launcher.install}
                      onLaunch={launcher.launchGame}
                      onRestore={launcher.restoreLoader}
                      onUninstall={requestUninstall}
                      onOpenMod={launcher.openModsDir}
                      onOpenShaderFixes={launcher.openShaderFixesDir}
                      onOpenGameDir={launcher.openGameDir}
                    />
                  </SettingsView>
                )}
              </div>
            </main>
          </div>

          <Modal
            open={confirmUninstall}
            title="确认卸载 APManager"
            okText="确认卸载"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onOk={confirmUninstallAction}
            onCancel={cancelUninstall}
            cancelButtonProps={{ disabled: launcher.busy === "uninstall" }}
          >
            将移除准备记录与旧版残留在游戏目录里的加载器文件；APMI 目录里的 Mods\
            与 ShaderFixes\ 完整保留。
          </Modal>
        </div>
      </AntdApp>
    </ConfigProvider>
  );
}
