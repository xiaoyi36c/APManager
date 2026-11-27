import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Dropdown } from "antd";
import {
  CloudDownloadOutlined,
  DatabaseOutlined,
  DesktopOutlined,
  FileImageOutlined,
  FolderOpenOutlined,
  MoreOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  RedoOutlined,
} from "@ant-design/icons";

import type {
  BusyAction,
  LoaderUpdateInfo,
  PatchProgress,
  PatcherCheck,
  PatcherRun,
  Status,
} from "../types";

interface HomeViewProps {
  /** 深色背景（自定义壁纸或深色主题），文字用浅色 */
  onDark: boolean;
  /** 版本徽章用哪套玻璃：壁纸深→白字，壁纸浅→深字，无壁纸→主题默认 */
  badge: "glass-dark" | "glass-light" | "plain";
  status: Status;
  busy: BusyAction;
  version: string | null;
  loaderUpdate: LoaderUpdateInfo | null;
  /** 官方启动器协议的版本 / 下载状态 */
  patcherCheck: PatcherCheck | null;
  patcherRun: PatcherRun;
  patcherProgress: PatchProgress | null;
  onLaunch: () => void;
  onInstall: () => void;
  /** 获取游戏 / 更新游戏（官方启动器协议下载） */
  onDownload: () => Promise<void>;
  onPauseDownload: () => void;
  onResumeDownload: () => void;
  onCancelDownload: () => void;
  /** 「⋮」菜单：检查更新 */
  onCheckUpdate: () => Promise<void>;
  /** 「⋮」菜单：重新准备加载器（取消注入并清理旧版残留） */
  onRestore: () => Promise<void>;
  /** 「⋮」菜单：在桌面创建快速启动快捷方式 */
  onAddShortcut: () => Promise<void>;
  onOpenMod: () => Promise<void>;
  onOpenShaderFixes: () => Promise<void>;
  onOpenGameDir: () => Promise<void>;
}

/** 字节 → 可读大小（GB 保留 1 位，不足 1GB 用 MB） */
function fmtSize(bytes: number): string {
  if (bytes >= 1024 ** 3) {
    return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  }
  return `${Math.max(1, Math.round(bytes / 1024 ** 2))} MB`;
}

/** 字节/秒 → 可读速率 */
function fmtSpeed(bps: number): string {
  if (bps >= 1024 ** 2) {
    return `${(bps / 1024 ** 2).toFixed(1)} MB/s`;
  }
  if (bps > 0) {
    return `${Math.max(1, Math.round(bps / 1024))} KB/s`;
  }
  return "—";
}

/** 剩余字节与速率 → 剩余时间 */
function fmtEta(remaining: number, speed: number): string {
  if (speed <= 0 || remaining <= 0) {
    return "—";
  }
  const secs = Math.round(remaining / speed);
  if (secs >= 3600) {
    const h = Math.floor(secs / 3600);
    const m = Math.round((secs % 3600) / 60);
    return `${h} 小时 ${m} 分`;
  }
  if (secs >= 60) {
    return `${Math.floor(secs / 60)} 分 ${secs % 60} 秒`;
  }
  return `${secs} 秒`;
}

/**
 * 主页：与其它页面共用同一框架（侧栏 + 内容区），
 * 内容区直接透出壁纸，文字在左上、按钮在右下。
 */
export function HomeView({
  onDark,
  badge,
  status,
  busy,
  version,
  loaderUpdate,
  patcherCheck,
  patcherRun,
  patcherProgress,
  onLaunch,
  onInstall,
  onDownload,
  onPauseDownload,
  onResumeDownload,
  onCancelDownload,
  onCheckUpdate,
  onRestore,
  onAddShortcut,
  onOpenMod,
  onOpenShaderFixes,
  onOpenGameDir,
}: HomeViewProps) {
  const locked = busy !== null;
  // 已安装且无加载器更新时隐藏；有更新时显示「更新」
  const showInstall = !status.installed || loaderUpdate?.hasUpdate === true;
  const installLabel = status.installed ? "更新加载器" : "准备加载器";

  // 游戏本体下载状态机（官方启动器协议）
  const downloading = patcherRun !== "idle";
  const gameMissing = patcherCheck?.state === "not_installed";
  const gameOutdated = patcherCheck?.state === "outdated";
  const patcherLocked = downloading || locked;

  // 运行状态（常驻显示）
  const runtime = !status.installed
    ? { text: "尚未准备加载器", color: "warning" }
    : status.modLoaded
      ? { text: "Mods 已在游戏内生效", color: "success" }
      : status.injected
        ? { text: "加载器已注入，等待游戏加载", color: "processing" }
        : status.legacyResident
          ? { text: "检测到旧版常驻加载器", color: "warning" }
          : { text: "环境已就绪", color: "success" };

  // 操作提示：菜单动作的进行中 / 结果反馈，短暂显示后回到运行状态
  const [hint, setHint] = useState<{ text: string; color: string } | null>(null);
  const hintTimer = useRef(0);
  const flash = useCallback((text: string, color = "success", ms = 3500) => {
    window.clearTimeout(hintTimer.current);
    setHint({ text, color });
    hintTimer.current = window.setTimeout(() => setHint(null), ms);
  }, []);
  useEffect(() => () => window.clearTimeout(hintTimer.current), []);

  // 检查更新的结果经 loaderUpdate 回流，在这里变成提示
  useEffect(() => {
    if (!loaderUpdate) {
      return;
    }
    if (loaderUpdate.hasUpdate) {
      flash(`发现 3DMigoto 新版本 ${loaderUpdate.latest}，可点「更新加载器」升级`, "warning", 6000);
    } else {
      flash(`3DMigoto 已是最新版本 ${loaderUpdate.current}`);
    }
  }, [loaderUpdate, flash]);

  // 就绪态不显示副标题，保持画面干净；仅需要引导时给出说明
  const subtitle = !status.installed
    ? "点「启动游戏」会自动准备加载器并启动，也可以先点「准备加载器」。"
    : status.legacyResident
      ? "游戏目录里还留着旧版加载器（正常启动也会加载），到「设置」点「重新准备」即可撤出。"
      : null;

  const runMenu = (key: string) => {
    if (key === "update") {
      flash("正在检查更新…", "processing", 15000);
      void onCheckUpdate();
    } else if (key === "mods") {
      void onOpenMod().then(() => flash("已在文件管理器打开 Mods 目录"));
    } else if (key === "shaderfixes") {
      void onOpenShaderFixes().then(() => flash("已在文件管理器打开 ShaderFixes"));
    } else if (key === "game") {
      void onOpenGameDir().then(() => flash("已在文件管理器打开游戏目录"));
    } else if (key === "restore") {
      flash("正在重新准备加载器…", "processing", 30000);
      void onRestore().then(() => flash("重新准备完成，详见日志页"));
    } else if (key === "shortcut") {
      flash("正在创建桌面快捷方式…", "processing", 15000);
      void onAddShortcut().then(() => flash("桌面快捷方式已创建"));
    }
  };

  // 下载进度（下载中才显示）
  const progress = patcherProgress;
  const dlPercent =
    progress && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : 0;
  const diskShort =
    patcherCheck?.freeSpace != null &&
    patcherCheck.needSpace > 0 &&
    patcherCheck.freeSpace < patcherCheck.needSpace;

  const currentStatus = hint ?? runtime;

  return (
    <div className={`home-page${onDark ? " on-dark" : ""}`}>
      <div className="home-main">
        <section className="home-intro" aria-labelledby="home-title">
          <p className="home-kicker">
            <span className="home-kicker-mark" aria-hidden="true">AP</span>
            <span>Azur Promilia Model Importer</span>
          </p>
          <h1 id="home-title">
            蓝色星原：旅谣
            <span>模组工作台</span>
          </h1>
          <p className="home-lead">模型管理、资源抓取与运行调试，集中在一个轻量桌面工作台。</p>

          <div className="home-runtime" aria-live="polite" aria-atomic="true">
            <span className="home-runtime-dot" data-tone={currentStatus.color} aria-hidden="true" />
            <div>
              <span className="home-runtime-label">当前状态</span>
              <strong>{currentStatus.text}</strong>
            </div>
          </div>
          {subtitle && <p className="home-subtitle">{subtitle}</p>}
        </section>
      </div>

      <section className="home-dock" aria-label="游戏启动操作">
        {downloading && progress ? (
          <div className="home-dl">
            <div className="home-dl-head">
              <strong>
                {progress.phase === "verify"
                  ? "校验中…"
                  : gameOutdated
                    ? "更新中"
                    : "下载中"}
              </strong>
              <span className="home-dl-file">{progress.file || "准备中…"}</span>
              <span className="home-dl-meta">
                {dlPercent}% · {fmtSize(progress.downloaded)} / {fmtSize(progress.total)} ·{" "}
                {fmtSpeed(progress.speed)} · 剩余{" "}
                {fmtEta(progress.total - progress.downloaded, progress.speed)}
              </span>
            </div>
            <div className="home-dl-bar" role="progressbar" aria-valuenow={dlPercent} aria-valuemin={0} aria-valuemax={100}>
              <span style={{ width: `${dlPercent}%` }} />
            </div>
          </div>
        ) : (
          <div className="home-dock-copy">
            <strong>
              {status.gameRunning
                ? "游戏正在运行"
                : gameMissing
                  ? "还没有安装游戏本体"
                  : gameOutdated
                    ? `发现新版本 ${patcherCheck?.releaseVersionName ?? ""}`
                    : "准备好后就出发"}
            </strong>
            <span>
              {status.gameRunning
                ? "可在调试页使用游戏内按键与实时工具。"
                : gameMissing
                  ? diskShort
                    ? "目标磁盘空间不足，请更换安装目录。"
                    : `游戏包体约 ${fmtSize(patcherCheck?.packageSize ?? 0)}，点击「获取游戏」选择安装目录开始下载。`
                  : gameOutdated
                    ? diskShort
                      ? "目标磁盘空间不足，请先释放空间。"
                      : "点击「更新游戏」下载新版本，已下载的文件会自动跳过。"
                    : "首次启动会自动准备加载器，游戏目录始终保持原版。"}
            </span>
          </div>
        )}
        <div className="home-actions">
          {downloading ? (
            <>
              {patcherRun === "paused" ? (
                <Button
                  size="large"
                  type="primary"
                  icon={<PlayCircleOutlined aria-hidden="true" />}
                  onClick={onResumeDownload}
                >
                  继续
                </Button>
              ) : (
                <Button
                  size="large"
                  icon={<PauseCircleOutlined aria-hidden="true" />}
                  onClick={onPauseDownload}
                >
                  暂停
                </Button>
              )}
              <Button size="large" ghost={onDark} onClick={onCancelDownload}>
                取消
              </Button>
            </>
          ) : (
            <>
              {(gameMissing || gameOutdated) && (
                <Button
                  type="primary"
                  size="large"
                  className="home-launch"
                  icon={<CloudDownloadOutlined aria-hidden="true" />}
                  onClick={() => void onDownload()}
                  loading={busy === "download"}
                  disabled={locked && busy !== "download"}
                  title={
                    gameMissing
                      ? "选择安装目录并开始下载游戏本体"
                      : "下载新版本（已完成的文件自动跳过）"
                  }
                >
                  {gameMissing ? "获取游戏" : "更新游戏"}
                </Button>
              )}
              {showInstall && !gameMissing && (
                <Button
                  size="large"
                  ghost={onDark}
                  onClick={onInstall}
                  loading={busy === "install"}
                  disabled={patcherLocked && busy !== "install"}
                  title={
                    status.installed
                      ? "刷新加载器缓存并迁移 Mods / ShaderFixes"
                      : "准备工作目录（也可直接点「启动游戏」自动完成）"
                  }
                >
                  {installLabel}
                </Button>
              )}
              {!gameMissing && (
                <Button
                  type="primary"
                  size="large"
                  className="home-launch"
                  icon={<PlayCircleOutlined aria-hidden="true" />}
                  onClick={onLaunch}
                  loading={busy === "launch"}
                  disabled={patcherLocked}
                  title={
                    status.installed
                      ? "把 3DMigoto 注入游戏进程并启动，游戏目录不落文件"
                      : "首次启动会自动准备加载器，然后注入 3DMigoto"
                  }
                >
                  启动游戏
                </Button>
              )}
            </>
          )}
          <Dropdown
            trigger={["click"]}
            placement="topRight"
            menu={{
              items: [
                {
                  key: "update",
                  icon: <CloudDownloadOutlined aria-hidden="true" />,
                  label: "检查更新",
                  disabled: locked,
                },
                {
                  key: "mods",
                  icon: <FolderOpenOutlined aria-hidden="true" />,
                  label: "打开 Mods 目录",
                },
                {
                  key: "restore",
                  icon: <RedoOutlined aria-hidden="true" />,
                  label: "重新准备加载器",
                  disabled: locked,
                },
                {
                  key: "shortcut",
                  icon: <DesktopOutlined aria-hidden="true" />,
                  label: "添加桌面快捷方式",
                  disabled: locked,
                },
                { type: "divider" },
                {
                  key: "shaderfixes",
                  icon: <FileImageOutlined aria-hidden="true" />,
                  label: "打开 ShaderFixes",
                },
                { key: "game", icon: <DatabaseOutlined aria-hidden="true" />, label: "打开游戏目录" },
              ],
              onClick: ({ key }) => runMenu(key),
            }}
          >
            <Button
              size="large"
              shape="circle"
              ghost={onDark}
              icon={<MoreOutlined aria-hidden="true" />}
              aria-label="更多操作"
              title="更多操作"
            />
          </Dropdown>
        </div>
      </section>

      <footer className="home-foot">
        <div
          className={`home-version${
            badge === "glass-dark" ? " on-glass" : badge === "glass-light" ? " light-wall" : ""
          }`}
        >
          <span>APManager {version ?? "—"}</span>
          <span className="sep" aria-hidden="true" />
          <span>3DMigoto {status.loaderVersion || "—"}</span>
        </div>
        <span className="home-foot-note">进程注入 · 游戏目录保持原版</span>
      </footer>
    </div>
  );
}
