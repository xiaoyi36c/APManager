import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Dropdown, Segmented } from "antd";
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

import logoAzur from "../assets/logo-azur-promilia.svg";
import { CHANNEL_LABELS } from "../constants";

import type {
  ApmiProgress,
  ApmiStatus,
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
  /** 当前生效渠道的展示名（官方 / TapTap / 国际服） */
  channelLabel: string;
  /** 已检测到的游戏安装（多安装时用滑块切换） */
  installs: { path: string; channel: string }[];
  /** 当前启用的游戏目录 */
  gamePath: string;
  onSelectInstall: (install: { path: string; channel: string }) => void;
  busy: BusyAction;
  version: string | null;
  loaderUpdate: LoaderUpdateInfo | null;
  /** APMI 运行时状态（安装包不再随附，需在软件内下载） */
  apmi: ApmiStatus | null;
  apmiProgress: ApmiProgress | null;
  /** 下载并安装 APMI 运行时 */
  onInstallApmi: () => Promise<void>;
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

/** 路径归一化，用于比较「当前目录」与检测到的安装 */
function normPath(p: string): string {
  return p.replace(/\//g, "\\").toLowerCase();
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

/** APMI 下载阶段 → 界面文案 */
function apmiStageText(progress: ApmiProgress | null): string {
  switch (progress?.stage) {
    case "manifest":
      return "获取 APMI 清单…";
    case "verify":
      return "校验安装包…";
    case "extract":
      return "解压安装…";
    case "done":
      return "安装完成";
    default:
      return "下载 APMI 运行时";
  }
}

/**
 * 主页：与其它页面共用同一框架（侧栏 + 内容区），
 * 内容区直接透出壁纸，文字在左上、按钮在右下。
 */
export function HomeView({
  onDark,
  badge,
  status,
  channelLabel,
  installs,
  gamePath,
  onSelectInstall,
  busy,
  version,
  loaderUpdate,
  apmi,
  apmiProgress,
  onInstallApmi,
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
  // 运行时（APMI）未就绪：先引导下载，其余操作等它装好
  const apmiMissing = apmi !== null && !apmi.installed;
  // 已安装且无加载器更新时隐藏；有更新时显示「更新」
  const showInstall =
    !apmiMissing && (!status.installed || loaderUpdate?.hasUpdate === true);
  const installLabel = status.installed ? "更新运行环境" : "准备运行环境";

  // 游戏本体下载状态机（官方启动器协议；TapTap 等渠道由对应客户端更新，不在此列）
  const downloading = patcherRun !== "idle";
  const patcherSupported = patcherCheck?.state !== "unsupported";
  const gameMissing = patcherSupported && patcherCheck?.state === "not_installed";
  const gameOutdated = patcherSupported && patcherCheck?.state === "outdated";
  const patcherLocked = downloading || locked;

  // 运行状态（常驻显示）
  const runtime = apmiMissing
    ? { text: "尚未下载 APMI 运行时", color: "warning" }
    : !status.installed
      ? { text: "尚未准备运行环境", color: "warning" }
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
      flash(
        `发现 APMI 运行时新版本 ${loaderUpdate.latest}，可在设置中更新`,
        "warning",
        6000,
      );
    } else {
      flash(`APMI 运行时已是最新版本 ${loaderUpdate.current}`);
    }
  }, [loaderUpdate, flash]);

  // 就绪态不显示副标题，保持画面干净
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
  // 磁盘空间只在真正要下载时报：新装按包体预估；更新由下载引擎按清单差额判断
  const diskShort =
    gameMissing &&
    patcherCheck?.freeSpace != null &&
    patcherCheck.needSpace > 0 &&
    patcherCheck.freeSpace < patcherCheck.needSpace;

  const currentStatus = hint ?? runtime;

  // 滑块选中项按「当前启用的游戏目录」匹配
  const activeInstallPath = installs.find(
    (item) => normPath(item.path) === normPath(gamePath),
  )?.path;

  // 无自定义壁纸时由 App 在窗口底层铺官方视频（全界面），这里只按深色画面处理文字配色
  const videoOn = badge === "plain";
  const onDarkTone = videoOn || onDark;

  // 副信息行：渠道 + 游戏版本（状态未知时只显示渠道）
  const localGameVersion = patcherCheck?.localVersion ?? null;
  const subParts = [`渠道 ${channelLabel}`];
  if (localGameVersion) {
    subParts.push(
      gameOutdated && patcherCheck?.releaseVersionCode
        ? `游戏 ${localGameVersion} → ${patcherCheck.releaseVersionCode}`
        : `游戏 ${localGameVersion}`,
    );
  } else if (gameMissing) {
    subParts.push(`游戏未安装 · 包体约 ${fmtSize(patcherCheck?.packageSize ?? 0)}`);
  }
  if (status.gameRunning) {
    subParts.push("游戏运行中");
  }
  if (diskShort) {
    subParts.push("磁盘空间不足");
  }
  const subText = subParts.join(" · ");

  return (
    <div className={`home-page${onDarkTone ? " on-dark" : ""}${videoOn ? " home-video-on" : ""}`}>
      <header className="home-intro" aria-labelledby="home-title">
        <img
          className="home-logo"
          src={logoAzur}
          alt="蓝色星原：旅谣"
          draggable={false}
        />
        <h1 id="home-title">MOD Manager</h1>
      </header>

      <div className="home-status-stack">
        {installs.length > 1 && (
          <Segmented
            className="home-channel-switch"
            size="small"
            aria-label="切换已安装的游戏渠道"
            value={activeInstallPath}
            onChange={(value) => {
              const match = installs.find((item) => item.path === String(value));
              if (match) {
                onSelectInstall(match);
              }
            }}
            options={installs.map((item) => ({
              value: item.path,
              label: CHANNEL_LABELS[item.channel] ?? item.channel,
              title: item.path,
            }))}
          />
        )}
        <div className="home-status" aria-live="polite" aria-atomic="true">
          <span className="home-runtime-dot" data-tone={currentStatus.color} aria-hidden="true" />
          <div className="home-status-text">
            <strong>{currentStatus.text}</strong>
            <span className="home-status-sub">{subText}</span>
          </div>
        </div>
      </div>

      <section className="home-actions" aria-label="游戏启动操作">
        <div className="home-action-row">
          {busy === "apmi" ? (
            <div className="home-dl">
              <div className="home-dl-head">
                <strong>{apmiStageText(apmiProgress)}</strong>
                <span className="home-dl-meta">{Math.round(apmiProgress?.percent ?? 0)}%</span>
              </div>
              <div
                className="home-dl-bar"
                role="progressbar"
                aria-valuenow={Math.round(apmiProgress?.percent ?? 0)}
                aria-valuemin={0}
                aria-valuemax={100}
              >
                <span style={{ width: `${Math.round(apmiProgress?.percent ?? 0)}%` }} />
              </div>
            </div>
          ) : downloading && progress ? (
            <div className="home-dl">
              <div className="home-dl-head">
                <strong>
                  {progress.phase === "verify"
                    ? "校验中…"
                    : gameOutdated
                      ? "更新中"
                      : "下载中"}
                </strong>
                <span className="home-dl-meta">
                  {dlPercent}% · {fmtSpeed(progress.speed)} · 剩余{" "}
                  {fmtEta(progress.total - progress.downloaded, progress.speed)}
                </span>
              </div>
              <div className="home-dl-bar" role="progressbar" aria-valuenow={dlPercent} aria-valuemin={0} aria-valuemax={100}>
                <span style={{ width: `${dlPercent}%` }} />
              </div>
              <div className="home-dl-controls">
                {patcherRun === "paused" ? (
                  <Button size="large" type="primary" icon={<PlayCircleOutlined />} onClick={onResumeDownload}>
                    继续
                  </Button>
                ) : (
                  <Button size="large" icon={<PauseCircleOutlined />} onClick={onPauseDownload}>
                    暂停
                  </Button>
                )}
                <Button size="large" ghost onClick={onCancelDownload}>
                  取消
                </Button>
              </div>
            </div>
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
                >
                  {gameMissing ? "获取游戏" : "更新游戏"}
                </Button>
              )}
              {apmiMissing && !gameMissing && (
                <Button
                  type="primary"
                  size="large"
                  className="home-launch"
                  icon={<CloudDownloadOutlined aria-hidden="true" />}
                  onClick={() => void onInstallApmi()}
                  disabled={locked}
                >
                  下载 APMI 运行时
                </Button>
              )}
              {showInstall && !gameMissing && (
                <Button
                  size="large"
                  ghost
                  onClick={onInstall}
                  loading={busy === "install"}
                  disabled={patcherLocked && busy !== "install"}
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
                  disabled={patcherLocked || apmiMissing}
                  title={apmiMissing ? "请先下载 APMI 运行时" : undefined}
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
              ghost
              className="home-more"
              icon={<MoreOutlined aria-hidden="true" />}
              aria-label="更多操作"
              title="更多操作"
            />
          </Dropdown>
        </div>
      </section>

      <div className="home-version">
        <span>APManager {version ?? "—"}</span>
        <span className="sep" aria-hidden="true" />
        <span>APMI {apmi?.version || status.loaderVersion || (apmiMissing ? "未安装" : "—")}</span>
      </div>
    </div>
  );
}
