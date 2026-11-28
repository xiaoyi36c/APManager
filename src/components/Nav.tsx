import {
  BugOutlined,
  CameraOutlined,
  FileTextOutlined,
  HomeOutlined,
  TeamOutlined,
} from "@ant-design/icons";

import type { View } from "../types";

export interface NavEntry {
  key: View;
  label: string;
  shortLabel: string;
  icon: typeof HomeOutlined;
  /** 侧栏分组 */
  group: "game" | "tool";
  /** 仅开发者模式可见 */
  devOnly?: boolean;
}

/** 主导航（左侧图标栏与中间面板共用同一份定义） */
export const NAV_ENTRIES: NavEntry[] = [
  { key: "home", label: "首页", shortLabel: "首页", icon: HomeOutlined, group: "game" },
  { key: "characters", label: "角色管理", shortLabel: "模型", icon: TeamOutlined, group: "game" },
  {
    key: "dumps",
    label: "资源抓取",
    shortLabel: "抓取",
    icon: CameraOutlined,
    group: "game",
    devOnly: true,
  },
  {
    key: "debug",
    label: "调试模式",
    shortLabel: "调试",
    icon: BugOutlined,
    group: "tool",
    devOnly: true,
  },
  {
    key: "logs",
    label: "日志",
    shortLabel: "日志",
    icon: FileTextOutlined,
    group: "tool",
    devOnly: true,
  },
];

export const NAV_GROUPS: { id: NavEntry["group"]; label: string }[] = [
  { id: "game", label: "游戏" },
  { id: "tool", label: "工具箱" },
];
