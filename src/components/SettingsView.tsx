import type { ReactNode } from "react";
import {
  Alert,
  Button,
  Card,
  InputNumber,
  Segmented,
  Slider,
  Switch,
  Typography,
} from "antd";
import { CloudDownloadOutlined, PictureOutlined } from "@ant-design/icons";

import type {
  ApmiStatus,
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
  apmi: ApmiStatus | null;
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
  onInstallApmi: () => void;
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
  direct: "带渠道参数直接拉起游戏，跳过平台客户端；失败自动回退到「启动器」。",
  deeplink: "通过 TapTap 客户端拉起游戏（客户端拉起的游戏运行期注入会被 ACE 拦截）。",
  launcher: "拉起渠道平台客户端，由你启动游戏，进程出现后自动注入。",
  shell: "通过系统命令拉起启动器；「启动器」方式被安全软件拦截时改用它。",
  manual: "只注入加载器，游戏由你自己启动，超时内等待，退出后自动还原。",
};

const INJECT_MODE_OPTIONS: { label: string; value: InjectMode }[] = [
  { label: "Direct", value: "direct" },
];

const INJECT_MODE_HINTS: Record<InjectMode, string> = {
  direct: "内置原生注入器，等 UnityPlayer.dll 就绪后注入；游戏目录保持原版。",
  hook: "已并入 Direct，行为一致。",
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

/** 设置行：左侧标签 + 右侧控件与说明 */
function SettingRow({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="set-row">
      <span className="set-label">{label}</span>
      <div className="set-control">
        {children}
        {hint && <p className="set-hint">{hint}</p>}
      </div>
    </div>
  );
}

/** 开关行：左侧标题与说明，右侧开关 */
function SettingToggle({
  title,
  desc,
  checked,
  onChange,
  label,
}: {
  title: string;
  desc: string;
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
}) {
  return (
    <div className="set-toggle">
      <div className="set-toggle-text">
        <span className="set-toggle-title">{title}</span>
        <p className="set-toggle-desc">{desc}</p>
      </div>
      <Switch checked={checked} onChange={onChange} aria-label={label} />
    </div>
  );
}

/** 设置：游戏目录 + 启动 + 加载器更新 + 主题 + 显示 + 关于 */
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
  apmi,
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
  onInstallApmi,
  onPickWallpaper,
  onClearWallpaper,
  children,
}: SettingsViewProps) {
  return (
    <div className="page-wrap page-scroll page-with-heading page-narrow page-settings">
      <header className="page-heading">
        <div>
          <h1>设置</h1>
        </div>
        <span className="page-heading-meta">APManager {version ?? "—"}</span>
      </header>
      <div id="settings-game">{children}</div>

      <Card id="settings-launch" title="启动" className="set-card">
        <div className="set-stack">
          {channels.length > 0 && (
            <SettingRow label="渠道">
              <Segmented
                aria-label="游戏渠道"
                value={channel}
                options={channels.map((c) => ({ label: c.name, value: c.id }))}
                onChange={(value) => onChannelChange(value as string)}
              />
            </SettingRow>
          )}
          <SettingRow label="启动方式" hint={LAUNCH_MODE_HINTS[launchMode]}>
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
          </SettingRow>
          <SettingRow label="超时">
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
          </SettingRow>
          <SettingRow label="注入方式" hint={INJECT_MODE_HINTS[injectMode]}>
            <Segmented
              aria-label="注入方式"
              value={injectMode}
              options={INJECT_MODE_OPTIONS}
              onChange={(value) => onInjectModeChange(value as InjectMode)}
            />
          </SettingRow>
        </div>
      </Card>

      <Card id="settings-update" title="APMI 运行时" className="set-card">
        <div className="set-stack">
          <SettingToggle
            title="运行时自动更新"
            desc="启动时后台检查最新版本，发现新版自动下载"
            checked={autoUpdate}
            onChange={onAutoUpdateChange}
            label="APMI 运行时自动更新"
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            {apmi
              ? apmi.installed
                ? `当前版本 ${apmi.version ?? "未知"} · ${apmi.dir}`
                : "尚未安装：安装包不再内置运行时，点「下载 APMI 运行时」获取"
              : "正在读取运行时状态…"}
          </Typography.Text>
          <div className="set-actions">
            {apmi && !apmi.installed && (
              <Button
                type="primary"
                icon={<CloudDownloadOutlined aria-hidden="true" />}
                onClick={onInstallApmi}
                loading={busy === "apmi"}
                disabled={busy !== null}
              >
                下载 APMI 运行时
              </Button>
            )}
            <Button
              icon={<CloudDownloadOutlined aria-hidden="true" />}
              onClick={onCheckUpdate}
              loading={busy === "update"}
              disabled={busy === "apmi"}
            >
              检查更新
            </Button>
            {loaderUpdate?.hasUpdate && apmi?.installed && (
              <Button
                type="primary"
                onClick={onUpdateLoader}
                loading={busy === "update"}
                disabled={busy === "apmi"}
              >
                更新到 {loaderUpdate.latest}
              </Button>
            )}
          </div>
          {apmi && !apmi.installed ? (
            <Alert
              type="info"
              showIcon
              message="需要下载 APMI 运行时"
              description="运行时约 8 MB，下载完成后才能准备运行环境或启动游戏。"
            />
          ) : loaderUpdate?.hasUpdate ? (
            <Alert
              type="warning"
              showIcon
              message={`发现新版本 ${loaderUpdate.latest}（当前 ${loaderUpdate.current || "未安装"}）`}
              description={
                loaderUpdate.assetName ??
                "更新后会替换本地运行时文件，点一次「准备运行环境」即可生效。"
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
        </div>
      </Card>

      <Card id="settings-theme" title="主题" className="set-card">
        <div className="set-stack">
          <SettingRow label="界面" hint={THEME_HINTS[theme]}>
            <Segmented
              aria-label="界面主题"
              options={THEME_OPTIONS.map((o) => ({ label: o.label, value: o.value }))}
              value={theme}
              onChange={(value) => onThemeChange(value as UiTheme)}
            />
          </SettingRow>
          {theme === "custom" && (
            <div className="set-actions">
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
              <span className="set-hint">支持 jpg / png / webp / bmp</span>
            </div>
          )}
        </div>
      </Card>

      <Card id="settings-display" title="显示" className="set-card">
        <div className="set-stack">
          <SettingRow label={`文字大小 ${fontSize}`}>
            <Slider
              aria-label="界面文字大小"
              min={12}
              max={18}
              step={1}
              marks={FONT_MARKS}
              value={fontSize}
              onChange={onFontSizeChange}
              style={{ maxWidth: 420 }}
            />
          </SettingRow>
          <SettingToggle
            title="开发者模式"
            desc="启用后侧栏显示「资源抓取」与「调试模式」"
            checked={developer}
            onChange={onDeveloperChange}
            label="开发者模式"
          />
        </div>
      </Card>

      <Card id="settings-about" title="关于" className="set-card">
        <div className="set-stack">
          <Typography.Text>
            APManager {version ? `v${version}` : ""} · 3DMigoto（GPL）
          </Typography.Text>
          <Typography.Paragraph type="secondary" style={{ marginBottom: 0, fontSize: 12 }}>
            仅供本地学习研究。游戏含 ACE 反作弊，使用存在账号处罚风险，请自行评估。卸载时仅保留
            Mods\ 中的用户文件。
          </Typography.Paragraph>
        </div>
      </Card>
    </div>
  );
}
