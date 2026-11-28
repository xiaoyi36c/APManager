import { memo } from "react";
import { GithubOutlined, SettingOutlined } from "@ant-design/icons";
import { Tooltip } from "./SafeTooltip";

import appIcon from "../../assets/icon-transparent.png";
import type { View } from "../types";
import type { NavEntry } from "./Nav";

interface RailProps {
  view: View;
  /** 游戏是否在运行（首页图标角标） */
  gameRunning: boolean;
  /** 可见导航项（开发者模式关闭时过滤掉抓取 / 调试 / 日志） */
  navEntries: NavEntry[];
  onSelect: (view: View) => void;
  onOpenRepo: () => void;
}

/** 最左侧图标栏：应用标识 + 主导航 + 底部仓库/设置 */
export const Rail = memo(function Rail({
  view,
  gameRunning,
  navEntries,
  onSelect,
  onOpenRepo,
}: RailProps) {
  return (
    <nav className="rail" aria-label="主导航">
      <button
        type="button"
        className="rail-logo"
        onClick={() => onSelect("home")}
        aria-label="APManager 首页"
        title="APManager"
      >
        <img src={appIcon} alt="" />
      </button>

      <div className="rail-nav">
        {navEntries.map((entry) => {
          const Icon = entry.icon;
          const active = view === entry.key;
          return (
            <Tooltip key={entry.key} title={entry.label} placement="right" mouseEnterDelay={0.2}>
              <button
                type="button"
                className={`rail-btn${active ? " active" : ""}`}
                onClick={() => onSelect(entry.key)}
                aria-label={entry.label}
                aria-current={active ? "page" : undefined}
              >
                <Icon aria-hidden="true" />
                <span className="rail-btn-label" aria-hidden="true">{entry.shortLabel}</span>
                {entry.key === "home" && gameRunning && (
                  <span className="rail-dot" aria-hidden="true" />
                )}
              </button>
            </Tooltip>
          );
        })}
      </div>

      <div className="rail-bottom">
        <Tooltip title="GitHub 仓库" placement="right" mouseEnterDelay={0.2}>
          <button
            type="button"
            className="rail-btn"
            onClick={onOpenRepo}
            aria-label="打开 GitHub 仓库"
          >
            <GithubOutlined aria-hidden="true" />
            <span className="rail-btn-label" aria-hidden="true">仓库</span>
          </button>
        </Tooltip>
        <Tooltip title="设置" placement="right" mouseEnterDelay={0.2}>
          <button
            type="button"
            className={`rail-btn${view === "settings" ? " active" : ""}`}
            onClick={() => onSelect("settings")}
            aria-label="设置"
            aria-current={view === "settings" ? "page" : undefined}
          >
            <SettingOutlined aria-hidden="true" />
            <span className="rail-btn-label" aria-hidden="true">设置</span>
          </button>
        </Tooltip>
      </div>
    </nav>
  );
});
