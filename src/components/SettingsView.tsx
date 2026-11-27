import type { ReactNode } from "react";
import {
  Alert,
  Button,
  Card,
  InputNumber,
  Segmented,
  Slider,
  Space,
  Switch,
  Typography,
} from "antd";
import { CloudDownloadOutlined, PictureOutlined } from "@ant-design/icons";

import type {
  BusyAction,
  InjectMode,
  LaunchMode,
  LaunchSettings,
  LoaderUpdateInfo,
  UiTheme,
} from "../types";

interface SettingsViewProps {
  theme: UiTheme;
  fontSize: number;
  autoUpdate: boolean;
  developer: boolean;
  launchMode: LaunchMode;
  launchTimeout: number;
  channel: string;
  channels: { id: string; name: string }[];
  injectMode: InjectMode;
  loaderUpdate: LoaderUpdateInfo | null;
  wallpaper: string | null;
  busy: BusyAction;
  version: string | null;
  onThemeChange: (theme: UiTheme) => void;
  onFontSizeChange: (size: number) => void;
  onAutoUpdateChange: (enabled: boolean) => void;
  onDeveloperChange: (enabled: boolean) => void;
  onLaunchSettingsChange: (next: LaunchSettings) => void;
  onChannelChange: (id: string) => void;
  onInjectModeChange: (mode: InjectMode) => void;
  onCheckUpdate: () => void;
  onUpdateLoader: () => void;
  onPickWallpaper: () => void;
  onClearWallpaper: () => void;
  children: ReactNode;
}

/** 各渠道可用的启动方式：TapTap 会话握手只认 deep link（TapTap）与手动 */
const LAUNCH_MODE_OPTIONS: Record<string, { label: string; value: LaunchMode }[]> = {
  taptap: [
    { label: "TapTap", value: "deeplink" },
    { label: "手动", value: "manual" },
  ],
  official: [
    { label: "直接启动", value: "direct" },
    { label: "启动器", value: "launcher" },
    { label: "Shell", value: "shell" },
    { label: "手动", value: "manual" },
  ],
  global: [
    { label: "直接启动", value: "direct" },
    { label: "启动器", value: "launcher" },
    { label: "Shell", value: "shell" },
    { label: "手动", value: "manual" },
  ],
};

const LAUNCH_MODE_HINTS: Record<LaunchMode, string> = {
  direct:
    "直接启动：APManager 带渠道启动参数（如 TapTap 的 -start=azurpromilia_launcher）拉起 AzurPromilia.exe，跳过平台客户端；没起来会自动回退到「启动器」。",
  deeplink:
    "TapTap：发送 taptap:// deep link，由 TapTap 客户端拉起游戏（会话握手唯一可行的启动路线；客户端拉起的游戏运行期注入会被 ACE 拦截）。",
  launcher:
    "启动器：APManager 拉起渠道平台客户端，由你启动游戏，进程出现后自动注入。",
  shell:
    "Shell：通过系统命令拉起启动器。若「启动器」方式被安全软件拦截或异常，可改用它。",
  manual:
    "手动：只注入加载器，游戏由你自己启动；APManager 只负责在超时内等待，并在游戏退出后自动还原。",
};

const INJECT_MODE_OPTIONS: { label: string; value: InjectMode }[] = [
  { label: "Direct", value: "direct" },
];

const INJECT_MODE_HINTS: Record<InjectMode, string> = {
  direct:
    "Direct：内置原生注入器用远程线程注入 d3d11.dll，等 UnityPlayer.dll 就绪后再注入。原 Hook 模式已并入 Direct（旧配置里的 hook 会按 Direct 执行）。",
  hook: "Hook 模式已并入 Direct：行为与 Direct 完全一致。",
};

const THEME_OPTIONS = [
  { label: "浅色", value: "light" },
  { label: "深色", value: "dark" },
  { label: "自定义", value: "custom" },
] as const;

const THEME_HINTS: Record<UiTheme, string> = {
  light: "标准浅色界面。",
  dark: "深色界面，夜间更护眼。",
  custom: "使用自定义背景图铺满整个窗口。",
};

const FONT_MARKS = { 12: "12", 14: "14", 16: "16", 18: "18" };

/** 设置：游戏目录 + 加载器更新 + 主题 + 显示 + 关于 */
export function SettingsView({
  theme,
  fontSize,
  autoUpdate,
  developer,
  launchMode,
  launchTimeout,
  channel,
  channels,
  injectMode,
  loaderUpdate,
  wallpaper,
  busy,
  version,
  onThemeChange,
  onFontSizeChange,
  onAutoUpdateChange,
  onDeveloperChange,
  onLaunchSettingsChange,
  onChannelChange,
  onInjectModeChange,
  onCheckUpdate,
  onUpdateLoader,
  onPickWallpaper,
  onClearWallpaper,
  children,
}: SettingsViewProps) {
  return (
    <div className="page-wrap page-scroll page-with-heading page-narrow page-settings">
      <header className="page-heading">
        <div>
          <h1>设置</h1>
          <p>管理游戏路径、启动行为与界面偏好。</p>
        </div>
        <span className="page-heading-meta">APManager {version ?? "—"}</span>
      </header>
      <div id="settings-game">{children}</div>

      <Card id="settings-launch" title="启动">
        <Space direction="vertical" size={12} style={{ width: "100%" }}>
          <Space size={12} wrap>
            <Space size={8}>
              <Typography.Text strong style={{ fontSize: 13 }}>
                渠道
              </Typography.Text>
              <Segmented
                aria-label="游戏渠道"
                value={channel}
                options={channels.map((c) => ({ label: c.name, value: c.id }))}
                onChange={(value) => onChannelChange(value as string)}
              />
            </Space>
            <Space size={8}>
              <Typography.Text strong style={{ fontSize: 13 }}>
                启动方式
              </Typography.Text>
              <Segmented
                aria-label="启动方式"
                value={launchMode}
                options={LAUNCH_MODE_OPTIONS[channel] ?? LAUNCH_MODE_OPTIONS.official}
                onChange={(value) =>
                  onLaunchSettingsChange({
                    mode: value as LaunchMode,
                    timeout: launchTimeout,
                  })
                }
              />
            </Space>
            <Space size={8}>
              <Typography.Text strong style={{ fontSize: 13 }}>
                超时
              </Typography.Text>
              <InputNumber
                aria-label="启动超时时间"
                min={10}
                max={300}
                step={5}
                value={launchTimeout}
                addonAfter="秒"
                style={{ width: 130 }}
                onChange={(value) =>
                  onLaunchSettingsChange({
                    mode: launchMode,
                    timeout: Number(value) || 30,
                  })
                }
              />
            </Space>
          </Space>

          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            {LAUNCH_MODE_HINTS[launchMode]}
          </Typography.Text>

          <Space size={8}>
            <Typography.Text strong style={{ fontSize: 13 }}>
              注入方式
            </Typography.Text>
            <Segmented
              aria-label="注入方式"
              value={injectMode}
              options={INJECT_MODE_OPTIONS}
              onChange={(value) => onInjectModeChange(value as InjectMode)}
            />
          </Space>
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            {INJECT_MODE_HINTS[injectMode]}
          </Typography.Text>

          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            加载器「进程注入」：点「启动游戏」时由内置原生注入器把 3DMigoto 注入游戏进程，
            游戏目录始终保持原版；不通过 APManager 启动则不会加载。
          </Typography.Text>
        </Space>
      </Card>

      <Card id="settings-update" title="加载器更新">
        <Space direction="vertical" size={12} style={{ width: "100%" }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 16,
            }}
          >
            <div>
              <Typography.Text strong style={{ fontSize: 13 }}>
                3DMigoto 自动更新
              </Typography.Text>
              <br />
              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                启动时后台检查 bo3b/3Dmigoto 最新版本，发现新版自动下载
              </Typography.Text>
            </div>
            <Switch checked={autoUpdate} onChange={onAutoUpdateChange} aria-label="3DMigoto 自动更新" />
          </div>

          <Space size={8} wrap>
            <Button
              icon={<CloudDownloadOutlined aria-hidden="true" />}
              onClick={onCheckUpdate}
              loading={busy === "update"}
            >
              检查更新
            </Button>
            {loaderUpdate?.hasUpdate && (
              <Button
                type="primary"
                onClick={onUpdateLoader}
                loading={busy === "update"}
              >
                更新到 {loaderUpdate.latest}
              </Button>
            )}
          </Space>

          {loaderUpdate?.hasUpdate ? (
            <Alert
              type="warning"
              showIcon
              message={`发现新版本 ${loaderUpdate.latest}（当前 ${loaderUpdate.current}）`}
              description={
                loaderUpdate.assetName ??
                "更新后会替换本地加载器缓存，点一次「安装 / 更新」即可生效。"
              }
            />
          ) : (
            loaderUpdate && (
              <Alert
                type="success"
                showIcon
                message={`已是最新版本 ${loaderUpdate.current}`}
              />
            )
          )}
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            更新只替换本地加载器缓存；刷新到工作目录仍需执行「安装 / 更新」。
          </Typography.Text>
        </Space>
      </Card>

      <Card id="settings-theme" title="主题">
        <Space direction="vertical" size={12} style={{ width: "100%" }}>
          <Segmented
            aria-label="界面主题"
            options={THEME_OPTIONS.map((o) => ({ label: o.label, value: o.value }))}
            value={theme}
            onChange={(value) => onThemeChange(value as UiTheme)}
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            {THEME_HINTS[theme]}
          </Typography.Text>

          {theme === "custom" && (
            <Space size={8} wrap>
              <Button
                icon={<PictureOutlined aria-hidden="true" />}
                onClick={onPickWallpaper}
                disabled={busy !== null}
              >
                选择背景图
              </Button>
              {wallpaper !== null && (
                <Button onClick={onClearWallpaper} disabled={busy !== null}>
                  恢复默认
                </Button>
              )}
              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                支持 jpg / png / webp / bmp
              </Typography.Text>
            </Space>
          )}
        </Space>
      </Card>

      <Card id="settings-display" title="显示">
        <Space direction="vertical" size={4} style={{ width: "100%" }}>
          <Typography.Text>文字大小：{fontSize}</Typography.Text>
          <Slider
            aria-label="界面文字大小"
            min={12}
            max={18}
            step={1}
            marks={FONT_MARKS}
            value={fontSize}
            onChange={onFontSizeChange}
            style={{ maxWidth: 360 }}
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            调整界面基准字号，立即生效并自动保存。
          </Typography.Text>

          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 16,
              marginTop: 12,
            }}
          >
            <div>
              <Typography.Text strong style={{ fontSize: 13 }}>
                开发者模式
              </Typography.Text>
              <br />
              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                启用后侧栏显示「资源抓取」与「调试模式」
              </Typography.Text>
            </div>
            <Switch checked={developer} onChange={onDeveloperChange} aria-label="开发者模式" />
          </div>
        </Space>
      </Card>


      <Card id="settings-about" title="关于">
        <Space direction="vertical" size={4}>
          <Typography.Text>
            APManager {version ? `v${version}` : ""} · 3DMigoto（GPL）
          </Typography.Text>
          <Typography.Paragraph type="secondary" style={{ marginBottom: 0, fontSize: 12 }}>
            仅供本地学习研究。游戏含 ACE 反作弊，使用存在账号处罚风险，请自行评估。卸载时仅保留
            Mods\ 中的用户文件。
          </Typography.Paragraph>
        </Space>
      </Card>
    </div>
  );
}
