import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";

import { OVERLAY_VISIBILITY_EVENT } from "../constants";
import { api } from "../lib/api";
import { toErrorMessage } from "../lib/format";
import { appendLogLines, clearLogStore } from "../lib/logStore";
import { isTauri, PREVIEW_NOTICE } from "../lib/tauri-env";
import type {
  ApmiProgress,
  ApmiStatus,
  AppInfo,
  BusyAction,
  DebugOption,
  DebugState,
  DumpFile,
  InjectMode,
  LaunchMode,
  LaunchSettings,
  LoaderUpdateInfo,
  LogLevel,
  ModItem,
  PatchProgress,
  PatcherCheck,
  PatcherRun,
  Status,
  UiSettings,
  UiTheme,
} from "../types";

const EMPTY_STATUS: Status = {
  gamePath: null,
  installed: false,
  injected: false,
  modLoaded: false,
  legacyResident: false,
  gameRunning: false,
  installedAt: null,
  apmanagerVersion: null,
  loaderVersion: "",
};

const STATUS_INTERVAL = 3000;
const VALIDATE_DEBOUNCE = 350;

/** 渠道 id → 展示名（与后端 CHANNELS 对应，日志里标注安装归属） */
const CHANNEL_NAMES: Record<string, string> = {
  taptap: "TapTap",
  official: "官方",
  global: "国际服",
};

/** 一个已识别的游戏安装（detect_games 返回项） */
export interface GameInstallOption {
  path: string;
  channel: string;
}

/** 轮询结果未变化时复用旧对象，避免整棵树无谓重渲染 */
function sameStatus(a: Status, b: Status): boolean {
  return (
    a.gamePath === b.gamePath &&
    a.installed === b.installed &&
    a.injected === b.injected &&
    a.modLoaded === b.modLoaded &&
    a.legacyResident === b.legacyResident &&
    a.gameRunning === b.gameRunning &&
    a.installedAt === b.installedAt &&
    a.apmanagerVersion === b.apmanagerVersion &&
    a.loaderVersion === b.loaderVersion
  );
}

export function useLauncher() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [status, setStatus] = useState<Status>(EMPTY_STATUS);
  const [mods, setMods] = useState<ModItem[]>([]);
  // Mods 下的一级目录（含空目录）：用户新建的目录也要在侧栏出现
  const [modFolders, setModFolders] = useState<string[]>([]);
  const [path, setPath] = useState("");
  const [pathValid, setPathValid] = useState<boolean | null>(null);
  const [wallpaper, setWallpaper] = useState<string | null>(null);
  const [uiTheme, setUiThemeState] = useState<UiTheme>("dark");
  const [fontSize, setFontSizeState] = useState(14);
  const [autoUpdate, setAutoUpdateState] = useState(false);
  const [developer, setDeveloperState] = useState(false);
  const [loaderUpdate, setLoaderUpdate] = useState<LoaderUpdateInfo | null>(null);
  // APMI 运行时（安装包不再随附，需在软件内下载）
  const [apmi, setApmi] = useState<ApmiStatus | null>(null);
  const [apmiProgress, setApmiProgress] = useState<ApmiProgress | null>(null);
  const [launchMode, setLaunchModeState] = useState<LaunchMode>("direct");
  const [launchTimeout, setLaunchTimeoutState] = useState(30);
  const [channel, setChannelState] = useState("taptap");
  const channelRef = useRef("taptap");
  const [installs, setInstalls] = useState<GameInstallOption[]>([]);
  const [channels, setChannelsList] = useState<{ id: string; name: string }[]>([]);
  // 游戏下载安装（官方启动器协议）
  const [patcherCheck, setPatcherCheck] = useState<PatcherCheck | null>(null);
  const [patcherRun, setPatcherRun] = useState<PatcherRun>("idle");
  const [patcherProgress, setPatcherProgress] = useState<PatchProgress | null>(null);
  const [injectMode, setInjectModeState] = useState<InjectMode>("direct");
  const [titlebarLight, setTitlebarLight] = useState(false);
  const [debug, setDebug] = useState<DebugState | null>(null);
  const [dumps, setDumps] = useState<DumpFile[]>([]);
  const [overlayVisible, setOverlayVisible] = useState(false);
  const [busy, setBusy] = useState<BusyAction>(null);

  // 事件回调里读取最新设置值
  const uiThemeRef = useRef<UiTheme>("dark");
  const fontSizeRef = useRef(14);
  const autoUpdateRef = useRef(false);
  const developerRef = useRef(false);
  const debugRef = useRef<DebugState | null>(null);
  const wallpaperRef = useRef<string | null>(null);

  const loadUiSettings = useCallback((next: UiSettings) => {
    uiThemeRef.current = next.theme;
    fontSizeRef.current = next.fontSize;
    autoUpdateRef.current = next.autoUpdate;
    developerRef.current = next.developer;
    setUiThemeState(next.theme);
    setFontSizeState(next.fontSize);
    setAutoUpdateState(next.autoUpdate);
    setDeveloperState(next.developer);
  }, []);

  /** 采样壁纸标题栏区域亮度，决定标题栏用深色还是浅色图标 */
  const refreshTitlebarTone = useCallback(() => {
    if (!wallpaperRef.current) {
      setTitlebarLight(false);
      return;
    }
    api
      .wallpaperTitlebarLight()
      .then(setTitlebarLight)
      .catch(() => setTitlebarLight(false));
  }, []);

  /** 拉取官方启动器协议的版本 / 下载状态（失败静默，界面按 null 处理） */
  const refreshPatcherCheck = useCallback(() => {
    api
      .patcherCheck()
      .then((check) => {
        setPatcherCheck(check);
        setPatcherRun(check.state === "busy" ? (check.paused ? "paused" : "running") : "idle");
      })
      .catch(() => undefined);
  }, []);

  // 事件回调里读取最新路径；用 effect 同步而非渲染期写 ref（并发渲染安全）
  const pathRef = useRef(path);
  useEffect(() => {
    pathRef.current = path;
  }, [path]);

  const push = useCallback((text: string, level: LogLevel = "info") => {
    appendLogLines([text], level);
  }, []);

  const pushMany = useCallback((lines: string[], level: LogLevel = "info") => {
    appendLogLines(lines, level);
  }, []);

  const clearLogs = useCallback(() => {
    clearLogStore();
  }, []);

  const refreshStatus = useCallback(async () => {
    try {
      const next = await api.status();
      setStatus((prev) => (sameStatus(prev, next) ? prev : next));
    } catch (error) {
      push(toErrorMessage(error), "error");
    }
  }, [push]);

  const loadMods = useCallback(async (gameRoot: string) => {
    if (!gameRoot) {
      setMods([]);
      setModFolders([]);
      return;
    }
    try {
      const [list, folders] = await Promise.all([
        api.listMods(gameRoot),
        api.listModFolders(gameRoot).catch(() => [] as string[]),
      ]);
      setMods(list);
      setModFolders(folders);
    } catch {
      setMods([]);
      setModFolders([]);
    }
  }, []);

  const refreshMods = useCallback(() => loadMods(pathRef.current), [loadMods]);

  const run = useCallback(async (label: BusyAction, task: () => Promise<void>) => {
    setBusy(label);
    try {
      await task();
    } finally {
      setBusy(null);
    }
  }, []);

  /** 读取 d3dx.ini 调试开关状态（未安装/未选目录时为 null） */
  const refreshDebug = useCallback(async () => {
    const gameRoot = pathRef.current.trim();
    if (!gameRoot) {
      debugRef.current = null;
      setDebug(null);
      return;
    }
    try {
      const next = await api.getDebugState(gameRoot);
      debugRef.current = next;
      setDebug(next);
    } catch {
      debugRef.current = null;
      setDebug(null);
    }
  }, []);

  // 目录校验通过即刷新调试状态（覆盖启动/检测/浏览所有来源）
  useEffect(() => {
    if (pathValid === true) {
      void refreshDebug();
    } else {
      debugRef.current = null;
      setDebug(null);
    }
  }, [path, pathValid, refreshDebug]);

  const toggleDebug = useCallback(
    (option: DebugOption) => {
      return run("debug", async () => {
        const gameRoot = pathRef.current.trim();
        if (!gameRoot) {
          return;
        }
        const current = debugRef.current;
        const next = !(option === "hunting" ? current?.hunting : current?.logging);
        try {
          const state = await api.setDebugOption(gameRoot, option, next);
          debugRef.current = state;
          setDebug(state);
          push(
            option === "hunting"
              ? `狩猎模式已${next ? "开启" : "关闭"}（重启游戏后生效）`
              : `详细日志已${next ? "开启" : "关闭"}（重启游戏后生效）`,
            "ok",
          );
        } catch (error) {
          push(toErrorMessage(error), "error");
        }
      });
    },
    [run, push],
  );

  /** ShaderFixes dump 列表（随目录校验刷新） */
  const refreshDumps = useCallback(async () => {
    const gameRoot = pathRef.current.trim();
    if (!gameRoot) {
      setDumps([]);
      return;
    }
    try {
      setDumps(await api.listDumps(gameRoot));
    } catch {
      setDumps([]);
    }
  }, []);

  useEffect(() => {
    if (pathValid === true) {
      void refreshDumps();
    } else {
      setDumps([]);
    }
  }, [path, pathValid, refreshDumps]);

  const saveModelNote = useCallback(
    (file: string, note: string) => {
      return run("note", async () => {
        const gameRoot = pathRef.current.trim();
        if (!gameRoot) {
          return;
        }
        try {
          setDumps(await api.saveModelNote(gameRoot, file, note));
          push(`已为 ${file} 备注为「${note}」并创建归档文件夹`, "ok");
        } catch (error) {
          push(`保存备注失败: ${toErrorMessage(error)}`, "error");
        }
      });
    },
    [run, push],
  );

  /** 显隐调试悬浮窗 */
  const toggleOverlay = useCallback(() => {
    return api
      .toggleOverlay()
      .then(setOverlayVisible)
      .catch((error: unknown) => {
        push(`悬浮窗操作失败: ${toErrorMessage(error)}`, "warn");
      });
  }, [push]);

  // 悬浮窗自身隐藏时同步主窗口开关状态（Rust 侧广播显隐事件）
  useEffect(() => {
    if (!isTauri) {
      return;
    }
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen<boolean>(OVERLAY_VISIBILITY_EVENT, (event) => {
      setOverlayVisible(event.payload);
    })
      .then((fn) => {
        if (disposed) {
          fn();
          return;
        }
        unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // 输入停止后校验目录
  useEffect(() => {
    const value = path.trim();
    if (!value) {
      setPathValid(null);
      return;
    }
    const timer = window.setTimeout(() => {
      api
        .validateGameRoot(value)
        .then(setPathValid)
        .catch(() => setPathValid(null));
    }, VALIDATE_DEBOUNCE);
    return () => window.clearTimeout(timer);
  }, [path]);

  // 启动初始化：StrictMode 下只跑一次，appInfo 与 status 并行拉取
  const bootstrapped = useRef(false);
  useEffect(() => {
    if (bootstrapped.current) {
      return;
    }
    bootstrapped.current = true;

    void (async () => {
      // 浏览器预览（无 Tauri 运行时）只提示一次，不发起 IPC 调用
      if (!isTauri) {
        push(PREVIEW_NOTICE, "warn");
        return;
      }

      const [
        appInfo,
        current,
        wallpaperPath,
        ui,
        launch,
        inject,
        channel,
        channels,
        apmiState,
      ] = await Promise.all([
        api.appInfo().catch((error: unknown) => {
          push(toErrorMessage(error), "error");
          return null;
        }),
        api.status().catch((error: unknown) => {
          push(toErrorMessage(error), "error");
          return null;
        }),
        api.getWallpaper().catch(() => null),
        api.getUiSettings().catch(() => null),
        api.getLaunchSettings().catch(() => null),
        api.getInjectMode().catch(() => null),
        api.getChannel().catch(() => "taptap"),
        api.listChannels().catch(() => []),
        api.apmiStatus().catch(() => null),
      ]);

      if (launch) {
        setLaunchModeState(launch.mode);
        setLaunchTimeoutState(launch.timeout);
      }
      setChannelState(channel);
      channelRef.current = channel;
      setChannelsList(channels.map(([id, name]) => ({ id, name })));
      if (inject === "hook" || inject === "direct") {
        setInjectModeState(inject);
      }

      wallpaperRef.current = wallpaperPath;
      setWallpaper(wallpaperPath);
      refreshTitlebarTone();
      if (ui) {
        loadUiSettings(ui);
        // 自动更新开启时后台检查并静默更新 APMI 运行时
        if (ui.autoUpdate) {
          autoUpdateFlow();
        }
      }

      if (appInfo) {
        setInfo(appInfo);
        push(`APManager v${appInfo.version} 已启动`, "ok");
      }

      if (apmiState) {
        setApmi(apmiState);
        if (!apmiState.installed) {
          push("APMI 运行时尚未安装，点击首页「下载 APMI 运行时」即可", "warn");
        }
      }

      // 游戏版本 / 下载状态（官方启动器协议；无网络时静默）
      refreshPatcherCheck();

      // 静默预载多平台安装列表（供「游戏目录」卡片选择）；无历史路径时顺便自动选用
      let found: GameInstallOption[] = [];
      try {
        found = await api.detectGames();
        setInstalls(found);
      } catch (error) {
        push(toErrorMessage(error), "error");
      }

      if (current) {
        setStatus(current);
        if (current.gamePath) {
          setPath(current.gamePath);
          push(`已载入上次路径: ${current.gamePath}`);
          await loadMods(current.gamePath);
          return;
        }
      }

      // 无历史路径时自动选用（优先当前渠道的安装）
      const preferred = found.find((item) => item.channel === channelRef.current) ?? found[0];
      if (preferred) {
        setPath(preferred.path);
        push(`自动检测到游戏目录: ${preferred.path}`, "ok");
        await loadMods(preferred.path);
      } else {
        push("未自动检测到游戏，请点击 [自动检测] 或 [浏览…] 手动定位", "warn");
      }
    })();
  }, [push, loadMods]);

  // 状态轮询：页面不可见时跳过，重新可见时立即补一次
  useEffect(() => {
    const timer = window.setInterval(() => {
      if (!document.hidden && isTauri) {
        void refreshStatus();
      }
    }, STATUS_INTERVAL);

    const onVisibilityChange = () => {
      if (!document.hidden && isTauri) {
        void refreshStatus();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);

    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [refreshStatus]);

  /** 启用某个已识别的安装：切换游戏目录并同步渠道 */
  const applyInstall = useCallback(
    (install: GameInstallOption) => {
      setPath(install.path);
      channelRef.current = install.channel;
      setChannelState(install.channel);
      api.saveGamePath(install.path).catch(() => undefined);
      api.setChannel(install.channel).catch((error: unknown) => {
        push(`保存渠道失败: ${toErrorMessage(error)}`, "warn");
      });
      push(
        `已启用 ${CHANNEL_NAMES[install.channel] ?? install.channel} 安装: ${install.path}`,
        "ok",
      );
      void refreshStatus();
      void loadMods(install.path);
      // 换安装 = 换渠道，版本判定也要跟着重算（TapTap 与官方走不同更新来源）
      refreshPatcherCheck();
    },
    [push, refreshStatus, loadMods, refreshPatcherCheck],
  );

  const detect = useCallback(() => {
    return run("detect", async () => {
      try {
        const found = await api.detectGames();
        setInstalls(found);
        if (found.length === 0) {
          push("未检测到游戏，请手动选择 AzurPromilia.exe 所在目录", "warn");
          return;
        }
        for (const item of found) {
          push(`检测到 ${CHANNEL_NAMES[item.channel] ?? item.channel} 安装: ${item.path}`);
        }
        const preferred =
          found.find((item) => item.channel === channelRef.current) ?? found[0];
        await applyInstall(preferred);
      } catch (error) {
        push(toErrorMessage(error), "error");
      }
    });
  }, [run, push, applyInstall]);

  const browse = useCallback(() => {
    return run("browse", async () => {
      try {
        const picked = await api.pickGameFolder(pathRef.current);
        if (!picked) {
          return;
        }
        setPath(picked);
        await api.saveGamePath(picked).catch(() => undefined);
        push(`已选择目录: ${picked}`);
        await refreshStatus();
        await loadMods(picked);
      } catch (error) {
        push(toErrorMessage(error), "error");
      }
    });
  }, [run, push, refreshStatus, loadMods]);

  const install = useCallback(() => {
    return run("install", async () => {
      const gameRoot = pathRef.current.trim();
      if (!gameRoot) {
        push("请先选择游戏目录", "warn");
        return;
      }
      if (apmi && !apmi.installed) {
        push("请先在首页点击「下载 APMI 运行时」", "warn");
        return;
      }
      try {
        const lines = await api.install(gameRoot);
        pushMany(lines, "ok");
        await refreshStatus();
        await loadMods(gameRoot);
        void refreshDebug();
      } catch (error) {
        push(`安装失败: ${toErrorMessage(error)}`, "error");
      }
    });
  }, [run, push, pushMany, refreshStatus, loadMods, refreshDebug, apmi]);

  const uninstall = useCallback(() => {
    return run("uninstall", async () => {
      const gameRoot = pathRef.current.trim();
      if (!gameRoot) {
        push("请先选择游戏目录", "warn");
        return;
      }
      try {
        const lines = await api.uninstall(gameRoot);
        pushMany(lines, "ok");
        await refreshStatus();
        await loadMods(gameRoot);
        void refreshDebug();
      } catch (error) {
        push(`卸载失败: ${toErrorMessage(error)}`, "error");
      }
    });
  }, [run, push, pushMany, refreshStatus, loadMods, refreshDebug]);

  /**
   * 启动游戏
   *
   * 注入 3DMigoto 后启动，游戏退出后自动还原本版。
   */
  const launchGame = useCallback(
    () => {
      return run("launch", async () => {
        const gameRoot = pathRef.current.trim();
        if (!gameRoot) {
          push("请先选择游戏目录", "warn");
          return;
        }
        push("正在启动游戏（注入 3DMigoto）", "info");
        try {
          const outcome = await api.launchGame(gameRoot);
          pushMany(outcome.lines, "ok");
          if (outcome.hint) {
            push(outcome.hint, "warn");
          }
          await refreshStatus();
        } catch (error) {
          push(`启动失败: ${toErrorMessage(error)}`, "error");
        }
      });
    },
    [run, push, pushMany, refreshStatus],
  );

  /** 取消注入：清掉注入状态并清理旧版残留 */
  const restoreLoader = useCallback(() => {
    return run("restore", async () => {
      const gameRoot = pathRef.current.trim();
      if (!gameRoot) {
        push("请先选择游戏目录", "warn");
        return;
      }
      try {
        pushMany(await api.restoreLoader(gameRoot), "ok");
        await refreshStatus();
      } catch (error) {
        push(`取消注入失败: ${toErrorMessage(error)}`, "error");
      }
    });
  }, [run, push, pushMany, refreshStatus]);

  /** 在桌面创建「快速启动」快捷方式（双击即自动执行启动注入） */
  const createDesktopShortcut = useCallback(() => {
    return run("shortcut", async () => {
      try {
        const target = await api.createDesktopShortcut();
        push(`已在桌面创建快捷方式：${target}`, "ok");
        push("双击快捷方式会打开 APManager 并自动执行「启动游戏」", "info");
      } catch (error) {
        push(`创建快捷方式失败: ${toErrorMessage(error)}`, "error");
      }
    });
  }, [run, push]);

  // 桌面快捷方式带 --launch 启动：Rust 侧发事件，这里自动执行「启动游戏」
  useEffect(() => {
    if (!isTauri) {
      return;
    }
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen("auto-launch", () => {
      void launchGame();
    })
      .then((fn) => {
        if (disposed) {
          fn();
          return;
        }
        unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [launchGame]);

  // APMI 运行时下载进度（后端流式上报，安装完成前一直有效）
  useEffect(() => {
    if (!isTauri) {
      return;
    }
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen<ApmiProgress>("apmi-progress", (event) => {
      setApmiProgress(event.payload);
    })
      .then((fn) => {
        if (disposed) {
          fn();
          return;
        }
        unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // 游戏下载引擎事件：进度、完成、出错
  useEffect(() => {
    if (!isTauri) {
      return;
    }
    let disposed = false;
    const unlistens: (() => void)[] = [];
    const subs = [
      listen<PatchProgress>("patcher-progress", (event) => {
        setPatcherProgress(event.payload);
        if (event.payload.phase !== "done") {
          setPatcherRun("running");
        }
      }),
      listen<string>("patcher-done", () => {
        setPatcherRun("idle");
        setPatcherProgress(null);
        push("游戏下载 / 更新完成", "ok");
        refreshPatcherCheck();
        void refreshStatus();
      }),
      listen<string>("patcher-error", (event) => {
        setPatcherRun("idle");
        push(`下载出错: ${event.payload}`, "error");
        refreshPatcherCheck();
      }),
    ];
    for (const sub of subs) {
      void sub
        .then((fn) => {
          if (disposed) {
            fn();
            return;
          }
          unlistens.push(fn);
        })
        .catch(() => undefined);
    }
    return () => {
      disposed = true;
      unlistens.forEach((fn) => fn());
    };
  }, [push, refreshPatcherCheck, refreshStatus]);

  /** 获取游戏 / 更新游戏：必要时先选目录，再启动下载引擎 */
  const startGameDownload = useCallback(() => {
    return run("download", async () => {
      try {
        let target = patcherCheck?.installPath ?? null;
        if (!target) {
          const picked = await api.pickGameFolder("D:\\");
          if (!picked) {
            push("已取消：未选择安装目录", "warn");
            return;
          }
          target = picked;
        }
        await api.patcherStart(target);
        setPatcherRun("running");
        setPatcherProgress(null);
        push("开始下载游戏…", "ok");
      } catch (error) {
        push(`开始下载失败: ${toErrorMessage(error)}`, "error");
      }
    });
  }, [run, push, patcherCheck]);

  const pauseGameDownload = useCallback(() => {
    api.patcherPause().then(() => setPatcherRun("paused")).catch(() => undefined);
  }, []);

  const resumeGameDownload = useCallback(() => {
    api
      .patcherResume()
      .then(() => setPatcherRun("running"))
      .catch((error: unknown) => push(`恢复下载失败: ${toErrorMessage(error)}`, "error"));
  }, [push]);

  const cancelGameDownload = useCallback(() => {
    api
      .patcherCancel()
      .then(() => {
        setPatcherRun("idle");
        setPatcherProgress(null);
        push("已取消下载任务");
        refreshPatcherCheck();
      })
      .catch((error: unknown) => push(`取消失败: ${toErrorMessage(error)}`, "error"));
  }, [push, refreshPatcherCheck]);

  /** 保存启动方式 / 超时（本地立即生效 + 异步持久化） */
  const updateLaunchSettings = useCallback(
    (next: LaunchSettings) => {
      setLaunchModeState(next.mode);
      setLaunchTimeoutState(next.timeout);
      api.setLaunchSettings(next.mode, next.timeout).catch((error: unknown) => {
        push(`保存启动设置失败: ${toErrorMessage(error)}`, "warn");
      });
    },
    [push],
  );

  /** 切换分发渠道（TapTap / 官方启动器）：影响启动参数与平台进程；
   *  已检测到对应渠道的安装时自动启用该安装（多平台识别） */
  const updateChannel = useCallback(
    (id: string) => {
      setChannelState(id);
      channelRef.current = id;
      api
        .setChannel(id)
        // 换渠道后版本来源变化（TapTap 不走本启动器更新），重新判定一次
        .then(() => refreshPatcherCheck())
        .catch((error: unknown) => {
          push(`保存渠道失败: ${toErrorMessage(error)}`, "warn");
        });
      void (async () => {
        try {
          const found = await api.detectGames();
          setInstalls(found);
          const match = found.find((item) => item.channel === id);
          if (!match) {
            push(`${CHANNEL_NAMES[id] ?? id}：未检测到已安装的游戏，保留当前目录`, "warn");
            return;
          }
          const current = pathRef.current.trim().replace(/\//g, "\\").toLowerCase();
          if (current && current === match.path.replace(/\//g, "\\").toLowerCase()) {
            return;
          }
          applyInstall(match);
        } catch (error) {
          push(`切换渠道安装失败: ${toErrorMessage(error)}`, "warn");
        }
      })();

      // 纠正与新渠道不兼容的启动方式（TapTap 只支持 TapTap / 手动）
      const allowed: LaunchMode[] =
        id === "taptap"
          ? ["deeplink", "manual"]
          : ["direct", "launcher", "shell", "manual"];
      if (!allowed.includes(launchMode)) {
        const next: LaunchMode = id === "taptap" ? "deeplink" : "direct";
        setLaunchModeState(next);
        api.setLaunchSettings(next, launchTimeout).catch(() => undefined);
        push(
          `已将启动方式调整为「${next === "deeplink" ? "TapTap" : "直接启动"}」（新渠道不支持原方式）`,
        );
      }
    },
    [push, applyInstall, launchMode, launchTimeout, refreshPatcherCheck],
  );

  /** 保存注入方式（Direct / Hook），下次启动生效 */
  const updateInjectMode = useCallback(
    (mode: InjectMode) => {
      setInjectModeState(mode);
      api.setInjectMode(mode).catch((error: unknown) => {
        push(`保存注入方式失败: ${toErrorMessage(error)}`, "warn");
      });
    },
    [push],
  );

  const toggleMod = useCallback(
    (name: string) => {
      return run("toggle", async () => {
        const gameRoot = pathRef.current.trim();
        if (!gameRoot) {
          return;
        }
        try {
          setMods(await api.toggleMod(gameRoot, name));
          push(`已切换: ${name}`, "ok");
        } catch (error) {
          push(`切换失败: ${toErrorMessage(error)}`, "error");
        }
      });
    },
    [run, push],
  );

  const openModsDir = useCallback(() => {
    const gameRoot = pathRef.current.trim();
    if (!gameRoot) {
      push("请先选择游戏目录", "warn");
      return Promise.resolve();
    }
    return api.openModsDir(gameRoot).catch((error) => {
      push(toErrorMessage(error), "warn");
    });
  }, [push]);

  const openShaderFixesDir = useCallback(() => {
    const gameRoot = pathRef.current.trim();
    if (!gameRoot) {
      push("请先选择游戏目录", "warn");
      return Promise.resolve();
    }
    return api.openShaderFixesDir(gameRoot).catch((error) => {
      push(toErrorMessage(error), "warn");
    });
  }, [push]);

  const openGameDir = useCallback(() => {
    const gameRoot = pathRef.current.trim();
    if (!gameRoot) {
      push("请先选择游戏目录", "warn");
      return Promise.resolve();
    }
    return api.openFolder(gameRoot).catch((error) => {
      push(toErrorMessage(error), "warn");
    });
  }, [push]);

  const openExternal = useCallback((url: string) => {
    return api.openExternal(url).catch(() => undefined);
  }, []);

  const chooseWallpaper = useCallback(() => {
    return run("wallpaper", async () => {
      try {
        const picked = await api.pickWallpaper();
        if (!picked) {
          return;
        }
        await api.setWallpaper(picked);
        wallpaperRef.current = picked;
        setWallpaper(picked);
        refreshTitlebarTone();
        push("已更新背景图", "ok");
      } catch (error) {
        push(toErrorMessage(error), "warn");
      }
    });
  }, [run, push]);

  const clearWallpaper = useCallback(() => {
    return run("wallpaper", async () => {
      try {
        await api.setWallpaper(null);
        wallpaperRef.current = null;
        setWallpaper(null);
        setTitlebarLight(false);
        push("已恢复默认背景");
      } catch (error) {
        push(toErrorMessage(error), "warn");
      }
    });
  }, [run, push]);

  /** 本地立即生效 + 异步持久化 */
  const applyUiSettings = useCallback(
    (next: UiSettings) => {
      loadUiSettings(next);
      api
        .setUiSettings(next.theme, next.fontSize, next.autoUpdate, next.developer)
        .catch((error: unknown) => {
          push(`保存界面设置失败: ${toErrorMessage(error)}`, "warn");
        });
    },
    [loadUiSettings, push],
  );

  const setUiTheme = useCallback(
    (theme: UiTheme) => {
      applyUiSettings({
        theme,
        fontSize: fontSizeRef.current,
        autoUpdate: autoUpdateRef.current,
        developer: developerRef.current,
      });
    },
    [applyUiSettings],
  );

  const setFontSize = useCallback(
    (size: number) => {
      applyUiSettings({
        theme: uiThemeRef.current,
        fontSize: size,
        autoUpdate: autoUpdateRef.current,
        developer: developerRef.current,
      });
    },
    [applyUiSettings],
  );

  const setAutoUpdate = useCallback(
    (enabled: boolean) => {
      applyUiSettings({
        theme: uiThemeRef.current,
        fontSize: fontSizeRef.current,
        autoUpdate: enabled,
        developer: developerRef.current,
      });
      push(enabled ? "已开启 APMI 运行时自动更新" : "已关闭 APMI 运行时自动更新");
    },
    [applyUiSettings, push],
  );

  const setDeveloper = useCallback(
    (enabled: boolean) => {
      applyUiSettings({
        theme: uiThemeRef.current,
        fontSize: fontSizeRef.current,
        autoUpdate: autoUpdateRef.current,
        developer: enabled,
      });
      push(enabled ? "已开启开发者模式：侧栏显示抓取 / 调试 / 日志入口" : "已关闭开发者模式");
    },
    [applyUiSettings, push],
  );

  /** 下载并安装 APMI 运行时（安装包不再随附，首次使用必须先下载） */
  const installApmi = useCallback(() => {
    return run("apmi", async () => {
      setApmiProgress({ stage: "manifest", downloaded: 0, total: 0, percent: 0 });
      try {
        const lines = await api.apmiInstall();
        pushMany(lines, "ok");
        const next = await api.apmiStatus().catch(() => null);
        if (next) {
          setApmi(next);
        }
        await refreshStatus();
      } catch (error) {
        push(`下载 APMI 运行时失败: ${toErrorMessage(error)}`, "error");
      } finally {
        setApmiProgress(null);
      }
    });
  }, [run, push, pushMany, refreshStatus]);

  /** 检查 APMI 运行时更新（手动） */
  const checkLoaderUpdate = useCallback(() => {
    return run("update", async () => {
      try {
        const info = await api.checkLoaderUpdate();
        setLoaderUpdate(info);
        if (info.hasUpdate) {
          push(
            `发现 APMI 运行时新版本: ${info.latest}（当前 ${info.current || "未安装"}），可在设置中更新`,
            "warn",
          );
        } else {
          push(`APMI 运行时已是最新版本 ${info.current}`, "ok");
        }
      } catch (error) {
        push(`检查更新失败: ${toErrorMessage(error)}`, "error");
      }
    });
  }, [run, push]);

  /** 执行 APMI 运行时在线更新 */
  const performLoaderUpdate = useCallback(() => {
    return run("update", async () => {
      try {
        const lines = await api.updateLoader();
        pushMany(lines, "ok");
        const info = await api.checkLoaderUpdate().catch(() => null);
        if (info) {
          setLoaderUpdate(info);
        }
      } catch (error) {
        push(`更新 APMI 运行时失败: ${toErrorMessage(error)}`, "error");
      }
    });
  }, [run, push, pushMany]);

  /** 自动更新流程：启动时后台检查并静默更新 */
  const autoUpdateFlow = useCallback(() => {
    void (async () => {
      try {
        const info = await api.checkLoaderUpdate();
        setLoaderUpdate(info);
        if (!info.hasUpdate) {
          return;
        }
        push(`发现 APMI 运行时新版本 ${info.latest}，正在自动更新…`, "warn");
        const lines = await api.updateLoader();
        pushMany(lines, "ok");
        const refreshed = await api.checkLoaderUpdate().catch(() => null);
        if (refreshed) {
          setLoaderUpdate(refreshed);
        }
      } catch (error) {
        push(`自动检查更新失败: ${toErrorMessage(error)}`, "warn");
      }
    })();
  }, [push, pushMany]);

  return {
    info,
    status,
    mods,
    folders: modFolders,
    path,
    pathValid,
    busy,
    setPath,
    clearLogs,
    refreshMods,
    detect,
    installs,
    applyInstall,
    patcherCheck,
    patcherRun,
    patcherProgress,
    refreshPatcherCheck,
    startGameDownload,
    pauseGameDownload,
    resumeGameDownload,
    cancelGameDownload,
    browse,
    install,
    uninstall,
    launchGame,
    restoreLoader,
    createDesktopShortcut,
    launchMode,
    launchTimeout,
    channel,
    channels,
    injectMode,
    updateLaunchSettings,
    updateChannel,
    updateInjectMode,
    toggleMod,
    openModsDir,
    openShaderFixesDir,
    openGameDir,
    openExternal,
    wallpaper,
    titlebarLight,
    chooseWallpaper,
    clearWallpaper,
    uiTheme,
    fontSize,
    autoUpdate,
    developer,
    setUiTheme,
    setFontSize,
    setAutoUpdate,
    setDeveloper,
    loaderUpdate,
    apmi,
    apmiProgress,
    installApmi,
    checkLoaderUpdate,
    performLoaderUpdate,
    debug,
    toggleDebug,
    dumps,
    refreshDumps,
    saveModelNote,
    overlayVisible,
    toggleOverlay,
  };
}
