import { memo, useMemo, useState } from "react";
import { Input } from "antd";
import {
  AppstoreOutlined,
  InboxOutlined,
  RightOutlined,
  SearchOutlined,
} from "@ant-design/icons";

import { displayModName, groupMods } from "../lib/modGroup";
import type { ModGroup } from "../lib/modGroup";
import {
  defaultCharacterFolders,
  findCharacter,
  folderLabel,
  parseFolder,
} from "../lib/characters";
import type { DumpFile, DumpFilter, LogFilter, ModItem, View } from "../types";
import { DumpsPanel } from "./panels/DumpsPanel";
import { LogsPanel } from "./panels/LogsPanel";
import { SectionPanel } from "./panels/SectionPanel";
import type { PanelSection } from "./panels/SectionPanel";
import { NAV_GROUPS } from "./Nav";
import type { NavEntry } from "./Nav";

/** 调试模式页的分区（对应 DebugView 里的卡片） */
const DEBUG_SECTIONS: PanelSection[] = [
  { id: "debug-core", label: "3DMigoto 调试" },
  { id: "debug-overlay", label: "调试悬浮窗" },
  { id: "debug-keys", label: "游戏内按键" },
];

/** 设置页的分区（对应 SettingsView 里的卡片） */
const SETTINGS_SECTIONS: PanelSection[] = [
  { id: "settings-game", label: "游戏目录" },
  { id: "settings-launch", label: "启动" },
  { id: "settings-update", label: "APMI 运行时" },
  { id: "settings-theme", label: "主题" },
  { id: "settings-display", label: "显示" },
  { id: "settings-about", label: "关于" },
];

interface SidePanelProps {
  view: View;
  query: string;
  /** 角色页侧栏选中的目录（点二级条目选中，不走搜索框） */
  selectedFolder: string | null;
  mods: ModItem[];
  /** Mods 下的一级目录（含空目录），用户新建的目录也要显示 */
  folders: string[];
  dumps: DumpFile[];
  dumpFilter: DumpFilter;
  logFilter: LogFilter;
  /** 分区导航（调试 / 设置）当前定位到的分区 */
  sectionId: string | null;
  /** 可见导航项（开发者模式关闭时过滤掉抓取 / 调试） */
  navEntries: NavEntry[];
  onQueryChange: (query: string) => void;
  onSelectFolder: (folder: string | null) => void;
  onDumpFilterChange: (filter: DumpFilter) => void;
  onLogFilterChange: (level: LogFilter) => void;
  onJumpSection: (id: string) => void;
  onSelect: (view: View) => void;
}

/** 各页面的搜索框提示文案 */
const SEARCH_PLACEHOLDER: Partial<Record<View, string>> = {
  characters: "搜索模型 / 场景",
  dumps: "搜索文件 / 备注",
  logs: "搜索日志",
  debug: "搜索分区",
  settings: "搜索分区",
};

/** 中间面板：搜索 + 当前页的目录 / 筛选器（每页内容不同） */
export const SidePanel = memo(function SidePanel({
  view,
  query,
  selectedFolder,
  mods,
  folders,
  dumps,
  dumpFilter,
  logFilter,
  sectionId,
  navEntries,
  onQueryChange,
  onSelectFolder,
  onDumpFilterChange,
  onLogFilterChange,
  onJumpSection,
  onSelect,
}: SidePanelProps) {
  const [closedGroups, setClosedGroups] = useState<Record<string, boolean>>({});

  const keyword = query.trim().toLowerCase();
  const isCharacters = view === "characters";

  const counts: Partial<Record<View, number>> = {
    characters: mods.length,
    dumps: dumps.length,
  };

  // 角色区二级菜单：一级 = 前置分类（角色 / 场景 / 武器 / 特效 / 其它，默认收起），
  // 二级 = 目录条目（只显示中文名）；默认角色目录即使为空也常驻显示
  const charGroups = useMemo(() => {
    const defaults = defaultCharacterFolders();
    const found = groupMods(mods);
    const byId = new Map(found.map((group) => [group.id, group]));
    const entryOf = (id: string): ModGroup => ({
      id,
      label: folderLabel(id),
      mods: byId.get(id)?.mods ?? [],
    });
    // 默认角色目录 + 磁盘上实际存在的目录（用户在 Mods 里新建的空目录也要出现）
    const listed = [...defaults, ...folders.filter((id) => !defaults.includes(id))];
    const entries: ModGroup[] = [
      ...listed.map(entryOf),
      ...found.filter((group) => !listed.includes(group.id)).map((group) => entryOf(group.id)),
    ];

    // 按前置分类归桶：无前缀但能识别为角色的旧目录归入「角色」，其余进「其它」
    const order = ["角色", "场景", "武器", "特效"];
    const buckets = new Map<string, ModGroup[]>();
    for (const entry of entries) {
      const { prefix } = parseFolder(entry.id);
      const key = prefix || (findCharacter(entry.id) ? "角色" : "其它");
      const list = buckets.get(key);
      if (list) {
        list.push(entry);
      } else {
        buckets.set(key, [entry]);
      }
    }
    const groups = order
      .filter((prefix) => buckets.has(prefix))
      .map((prefix) => ({ id: prefix, entries: buckets.get(prefix) ?? [] }));
    if (buckets.has("其它")) {
      groups.push({ id: "其它", entries: buckets.get("其它") ?? [] });
    }
    return groups;
  }, [mods, folders]);

  // 搜索时：目录名或目录内任一模型命中的条目才显示，分类自动展开
  const matchEntry = (entry: ModGroup): boolean =>
    entry.label.toLowerCase().includes(keyword) ||
    entry.id.toLowerCase().includes(keyword) ||
    entry.mods.some(
      (mod) =>
        displayModName(mod.name).toLowerCase().includes(keyword) ||
        mod.name.toLowerCase().includes(keyword),
    );

  const renderNavRow = (key: View) => {
    const entry = navEntries.find((item) => item.key === key);
    if (!entry) {
      return null;
    }
    const Icon = entry.icon;
    const active = view === entry.key;
    const count = counts[entry.key];
    return (
      <button
        key={entry.key}
        type="button"
        className={`panel-item${active ? " active" : ""}`}
        onClick={() => onSelect(entry.key)}
        aria-current={active ? "page" : undefined}
      >
        <Icon className="panel-item-icon" aria-hidden="true" />
        <span className="panel-item-label">{entry.label}</span>
        {count !== undefined && count > 0 && (
          <span className="panel-item-count">{count}</span>
        )}
      </button>
    );
  };

  const groupedHead = (
    id: string,
    label: string,
    count: number | null,
    indent: boolean,
  ) => {
    const open = closedGroups[id] !== true;
    return (
      <button
        type="button"
        className={`panel-group-head${indent ? " nested" : ""}`}
        onClick={() => setClosedGroups((prev) => ({ ...prev, [id]: open }))}
        aria-expanded={open}
      >
        <RightOutlined className={`panel-chevron${open ? " open" : ""}`} aria-hidden="true" />
        <span className="panel-group-label">{label}</span>
        {count !== null && <span className="panel-group-count">{count}</span>}
      </button>
    );
  };

  return (
    <aside className="panel" aria-label="侧栏">
      <Input
        className="panel-search"
        variant="borderless"
        allowClear
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        prefix={<SearchOutlined aria-hidden="true" />}
        placeholder={SEARCH_PLACEHOLDER[view] ?? "搜索"}
        aria-label="搜索"
      />

      <div className="panel-list">
        {isCharacters ? (
          (() => {
            // 搜索优先：只要搜索框有词就只显示命中的分组和条目（选中项若命中则高亮）；
            // 无搜索词时选中目录仍显示全部条目，只高亮选中项并展开其所在分组
            const selected = selectedFolder;
            const matched = keyword
              ? charGroups
                  .map((group) => ({
                    ...group,
                    entries: group.entries.filter(matchEntry),
                  }))
                  .filter((group) => group.entries.length > 0)
              : charGroups;
            const filtered = selected !== null;
            return (
              <>
                {/* 搜索时只显示命中的分组和条目，隐藏「全部模型」入口 */}
                {keyword === "" && (
                  <button
                    type="button"
                    className={`panel-item${filtered ? "" : " active"}`}
                    onClick={() => onSelectFolder(null)}
                    aria-current={filtered ? undefined : "page"}
                  >
                    <AppstoreOutlined className="panel-item-icon" aria-hidden="true" />
                    <span className="panel-item-label">全部模型</span>
                    {mods.length > 0 && (
                      <span className="panel-item-count">{mods.length}</span>
                    )}
                  </button>
                )}

                {matched.map((group) => {
                  const key = `chars#${group.id}`;
                  const containsSelected =
                    selected !== null && group.entries.some((entry) => entry.id === selected);
                  // 默认规则：搜索命中或含选中项时展开，平时收起；
                  // 手动点过分组头后以用户的选择为准（true=展开 / false=收起 / 未点=自动）
                  const manual = closedGroups[key];
                  const autoOpen = keyword !== "" || containsSelected;
                  const open = manual !== undefined ? manual : autoOpen;
                  const count = group.entries.reduce(
                    (sum, entry) => sum + entry.mods.length,
                    0,
                  );
                  return (
                    <div className="panel-group" key={key}>
                      <button
                        type="button"
                        className="panel-item panel-item-group"
                        onClick={() => {
                          // 收起分组时清掉该分组内的选中状态，避免过滤仍在生效却看不到选中项
                          if (open && containsSelected) {
                            onSelectFolder(null);
                          }
                          setClosedGroups((prev) => ({ ...prev, [key]: !open }));
                        }}
                        aria-expanded={open}
                      >
                        <RightOutlined
                          className={`panel-chevron${open ? " open" : ""}`}
                          aria-hidden="true"
                        />
                        <span className="panel-item-label">{group.id}</span>
                        {count > 0 && <span className="panel-item-count">{count}</span>}
                      </button>
                      {open &&
                        group.entries.map((entry) => {
                          const active = entry.id === selected;
                          return (
                            <button
                              key={entry.id}
                              type="button"
                              className={`panel-item${active ? " active" : ""}`}
                              onClick={() =>
                                onSelectFolder(entry.id === selected ? null : entry.id)
                              }
                              title={entry.label}
                              aria-current={active ? "page" : undefined}
                            >
                              <span className="panel-item-icon" aria-hidden="true" />
                              <span className="panel-item-label">{entry.label}</span>
                              {entry.mods.length > 0 && (
                                <span className="panel-item-count">
                                  {entry.mods.length}
                                </span>
                              )}
                            </button>
                          );
                        })}
                    </div>
                  );
                })}

                {keyword !== "" && matched.length === 0 && (
                  <div className="panel-empty">
                    <InboxOutlined className="panel-empty-icon" aria-hidden="true" />
                    <p className="panel-empty-title">没有匹配的模型 / 场景</p>
                    <p className="panel-empty-hint">换个关键词试试</p>
                  </div>
                )}
              </>
            );
          })()
        ) : view === "dumps" ? (
          <DumpsPanel
            dumps={dumps}
            query={query}
            filter={dumpFilter}
            onFilterChange={onDumpFilterChange}
          />
        ) : view === "logs" ? (
          <LogsPanel query={query} level={logFilter} onLevelChange={onLogFilterChange} />
        ) : view === "debug" || view === "settings" ? (
          <SectionPanel
            sections={view === "debug" ? DEBUG_SECTIONS : SETTINGS_SECTIONS}
            query={query}
            activeId={sectionId}
            onJump={onJumpSection}
          />
        ) : keyword ? (
          (() => {
            const matched = navEntries.filter((entry) =>
              entry.label.toLowerCase().includes(keyword),
            );
            return matched.length > 0 ? (
              matched.map((entry) => renderNavRow(entry.key))
            ) : (
              <div className="panel-empty">
                <InboxOutlined className="panel-empty-icon" aria-hidden="true" />
                <p className="panel-empty-title">没有匹配的项目</p>
                <p className="panel-empty-hint">换个关键词试试</p>
              </div>
            );
          })()
        ) : (
          // 开发者模式关闭时，某个分组可能一个条目都不剩，整组不再渲染
          NAV_GROUPS.filter((group) =>
            navEntries.some((entry) => entry.group === group.id),
          ).map((group) => {
            const entries = navEntries.filter((entry) => entry.group === group.id);
            const open = closedGroups[group.id] !== true;
            return (
              <div className="panel-group" key={group.id}>
                {groupedHead(group.id, group.label, null, false)}
                {open && entries.map((entry) => renderNavRow(entry.key))}
              </div>
            );
          })
        )}
      </div>
    </aside>
  );
});
