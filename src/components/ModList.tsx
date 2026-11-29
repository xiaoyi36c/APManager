import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { DragEvent, ReactNode } from "react";
import {
  Button,
  Empty,
  Modal,
  Select,
  Switch,
  Tooltip,
  Typography,
} from "antd";
import {
  AimOutlined,
  DeleteOutlined,
  EditOutlined,
  FolderOpenOutlined,
  PushpinFilled,
  PushpinOutlined,
  ReloadOutlined,
  SearchOutlined,
} from "@ant-design/icons";

import { assetSrc } from "../lib/api";
import { filterMods, sortMods } from "../lib/characterView";
import type { ModSort } from "../lib/characterView";
import { formatSize } from "../lib/format";
import { displayModName, modFolderName } from "../lib/modGroup";
import type { BusyAction, ModHotkey, ModItem } from "../types";

interface ModListProps {
  /** 当前角色的全部 Mod（未过滤） */
  mods: ModItem[];
  busy: BusyAction;
  /** 单选模式：启用一个自动停用同角色其它 Mod */
  singleMode: boolean;
  /** 角色目录本身带 DISABLED 前缀：单条开关不可用，只能整组启用 */
  folderDisabled: boolean;
  /** 列表 / 画廊视图（切换入口在页头，控件由 CharactersView 渲染） */
  view: ModViewMode;
  /** 卡片标题栏（返回 / 名称 / 徽标 / 操作），由角色页渲染，结构对齐参考项目 */
  titlebar?: ReactNode;
  /** 外观分区导航（由角色页渲染，放在标题栏与排序栏之间） */
  sectionsBar?: ReactNode;
  /**
   * 可归档的分区（原角色 + 官方装扮 + 自定义）。
   * 带上 modCount / enabledCount 时，归档下拉会显示「N 启用 / M Mod」
   */
  sections: {
    id: string;
    name: string;
    kind: "base" | "official" | "custom";
    modCount?: number;
    enabledCount?: number;
  }[];
  /** 当前所在分区 id */
  sectionId: string;
  /** 归档：把 Mod 移进指定分区（base = 归回原角色） */
  onArchive: (name: string, sectionId: string) => void;
  /** 「自定义」排序的当前顺序（mod_meta.json，缺省按名称） */
  order?: string[];
  /** 拖拽排序完成：保存完整顺序并切换到「自定义」排序 */
  onSaveOrder?: (order: string[]) => void;
  /** 空列表时的文案覆盖（分区里没有 Mod 时与整个目录为空区分开） */
  emptyTitle?: string;
  emptyHint?: string;
  /** 置顶的 Mod 相对路径（置顶项始终排在前面） */
  pinned: string[];
  /** Mod 相对路径 → 备注 */
  notes: Record<string, string>;
  /** 保存备注（空文本 = 清掉备注），返回是否成功 */
  onSaveNote: (name: string, note: string) => Promise<boolean>;
  onTogglePin: (name: string, pinned: boolean) => void;
  /** 读取该 Mod 的 ini 里声明的快捷键 */
  loadHotkeys: (name: string) => Promise<ModHotkey[]>;
  onToggle: (name: string) => void;
  onToggleSingle: (name: string) => void;
  onRefresh: () => void;
  onRevealMod: (mod: ModItem) => void;
  onRenameMod: (mod: ModItem) => void;
  onDeleteMod: (mod: ModItem) => void;
  onSetAllEnabled: (enabled: boolean) => void;
}

const SORT_OPTIONS: { label: string; value: ModSort; title?: string }[] = [
  { label: "名称", value: "name" },
  { label: "状态", value: "enabled" },
  { label: "大小", value: "size" },
  { label: "时间", value: "time", title: "按加入管理器的时间排序（新的在前）" },
  { label: "自定义", value: "custom", title: "拖拽行首手柄调整顺序，拖拽后自动切换" },
];

export type ModViewMode = "list" | "gallery";

/** 与参考项目一致：详情宽度记忆，320–900，默认 480 */
const WIDTH_KEY = "apmanager.modViewDetailWidth";
const DEFAULT_DETAIL_WIDTH = 480;
const MIN_DETAIL_WIDTH = 320;
const MAX_DETAIL_WIDTH = 900;

function readDetailWidth(): number {
  const raw = Number.parseInt(window.localStorage.getItem(WIDTH_KEY) ?? "", 10);
  if (!Number.isFinite(raw) || raw <= 0) {
    return DEFAULT_DETAIL_WIDTH;
  }
  return Math.min(MAX_DETAIL_WIDTH, Math.max(MIN_DETAIL_WIDTH, raw));
}

/** 角色详情里的模型列表：左侧列表 / 画廊，右侧可收起、可拖宽的详情面板 */
export const ModList = memo(function ModList({
  mods,
  busy,
  singleMode,
  folderDisabled,
  view,
  titlebar,
  sectionsBar,
  sections,
  sectionId,
  onArchive,
  order = [],
  onSaveOrder,
  emptyTitle,
  emptyHint,
  pinned,
  notes,
  onSaveNote,
  onTogglePin,
  loadHotkeys,
  onToggle,
  onToggleSingle,
  onRefresh,
  onRevealMod,
  onRenameMod,
  onDeleteMod,
  onSetAllEnabled,
}: ModListProps) {
  const [keyword, setKeyword] = useState("");
  const [sort, setSort] = useState<ModSort>("enabled");
  const [selected, setSelected] = useState<string | null>(null);
  const [detailCollapsed, setDetailCollapsed] = useState(false);
  /** 等待二次确认的删除目标（点行尾 ×、详情卡删除都走这里） */
  const [pendingDelete, setPendingDelete] = useState<ModItem | null>(null);
  const [detailWidth, setDetailWidth] = useState(readDetailWidth);
  const [resizing, setResizing] = useState(false);
  /** 详情预览按图片实际比例显示，而不是固定画框 */
  const [coverRatio, setCoverRatio] = useState(4 / 3);
  /** 备注草稿：只在属于当前 Mod 时覆盖已保存文本，避免被其它状态刷新冲掉 */
  const [noteDraft, setNoteDraft] = useState<{ name: string; text: string } | null>(null);
  const [savingNote, setSavingNote] = useState(false);
  const [hotkeys, setHotkeys] = useState<ModHotkey[]>([]);
  const [hotkeysLoading, setHotkeysLoading] = useState(false);

  const containerRef = useRef<HTMLDivElement>(null);

  const visible = useMemo(
    () => sortMods(filterMods(mods, keyword), sort, pinned, order),
    [mods, keyword, sort, pinned, order],
  );

  // 与参考一致：选中项回落到首个 Mod，删掉 / 被筛掉时也不会让面板空着
  useEffect(() => {
    setSelected((prev) => {
      if (visible.length === 0) {
        return null;
      }
      return visible.some((mod) => mod.name === prev) ? prev : visible[0].name;
    });
  }, [visible]);

  useEffect(() => {
    window.localStorage.setItem(WIDTH_KEY, String(detailWidth));
  }, [detailWidth]);

  // 拖拽分隔条调整详情宽度（双击复位），拖动期间锁掉文本选择
  useEffect(() => {
    if (!resizing) {
      return;
    }
    const handleMove = (event: MouseEvent) => {
      const right = containerRef.current?.getBoundingClientRect().right ?? 0;
      const next = right - event.clientX - 14;
      setDetailWidth(Math.min(MAX_DETAIL_WIDTH, Math.max(MIN_DETAIL_WIDTH, next)));
    };
    const stop = () => setResizing(false);
    const previousUserSelect = document.body.style.userSelect;
    document.body.style.userSelect = "none";
    window.addEventListener("mousemove", handleMove);
    window.addEventListener("mouseup", stop);
    return () => {
      document.body.style.userSelect = previousUserSelect;
      window.removeEventListener("mousemove", handleMove);
      window.removeEventListener("mouseup", stop);
    };
  }, [resizing]);

  // 与参考项目一致：没有显式选中时回落到当前第一个 Mod，详情面板始终有内容
  const selectedMod = useMemo(
    () => visible.find((mod) => mod.name === selected) ?? visible[0] ?? null,
    [visible, selected],
  );

  // 换 Mod 时封面比例先回到 4:3，等新图 onLoad 再按真实比例调整
  useEffect(() => {
    setCoverRatio(4 / 3);
  }, [selectedMod?.name]);

  // 换 Mod 时重置备注草稿并重新读快捷键（只读扫描 ini）
  useEffect(() => {
    const name = selectedMod?.name;
    setNoteDraft(null);
    setHotkeys([]);
    if (!name) {
      return;
    }
    let cancelled = false;
    setHotkeysLoading(true);
    void loadHotkeys(name)
      .then((list) => {
        if (!cancelled) {
          setHotkeys(list);
        }
      })
      .finally(() => {
        if (!cancelled) {
          setHotkeysLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [selectedMod?.name, loadHotkeys]);

  const selectedName = selectedMod?.name ?? "";
  const storedNote = notes[selectedName] ?? "";
  const noteText = noteDraft && noteDraft.name === selectedName ? noteDraft.text : storedNote;
  const noteDirty = noteText !== storedNote;

  const saveNote = async () => {
    if (!selectedMod || !noteDirty || savingNote) {
      return;
    }
    setSavingNote(true);
    const saved = await onSaveNote(selectedMod.name, noteText);
    // 保存成功后回到「以已保存文本为准」，顺带吃掉被后端裁掉的空白；失败则保留草稿
    if (saved) {
      setNoteDraft(null);
    }
    setSavingNote(false);
  };

  const kindLabel = (kind: string) => {
    if (kind === "cycle") {
      return "循环";
    }
    if (kind === "toggle") {
      return "开关";
    }
    if (kind === "hold") {
      return "长按";
    }
    return kind;
  };

  const locked = busy !== null;
  const enabledCount = useMemo(() => mods.filter((mod) => mod.enabled).length, [mods]);

  const toggle = (mod: ModItem) => {
    // 单选只约束「启用」；关闭永远只关自己
    if (singleMode && !mod.enabled) {
      onToggleSingle(mod.name);
    } else {
      onToggle(mod.name);
    }
  };

  const pick = useCallback((name: string) => {
    setSelected(name);
    setDetailCollapsed(false);
  }, []);

  /** 拖拽排序进行中的 Mod（只有拖行首手柄才会置位，避免误拖整行） */
  const dragName = useRef<string | null>(null);
  const [dragOverName, setDragOverName] = useState<string | null>(null);

  const startRowDrag = (name: string, event: DragEvent) => {
    dragName.current = name;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", name);
  };

  const overRowDrag = (name: string, event: DragEvent) => {
    if (!dragName.current || dragName.current === name) {
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    setDragOverName(name);
  };

  const endRowDrag = () => {
    dragName.current = null;
    setDragOverName(null);
  };

  /** 落下：把拖拽 Mod 移到目标位置，保存完整顺序并自动切到「自定义」排序 */
  const dropRowDrag = (targetName: string, event: DragEvent) => {
    event.preventDefault();
    const from = dragName.current;
    endRowDrag();
    if (!from || from === targetName || !onSaveOrder) {
      return;
    }
    const list = visible.map((mod) => mod.name);
    const fromIdx = list.indexOf(from);
    const toIdx = list.indexOf(targetName);
    if (fromIdx < 0 || toIdx < 0) {
      return;
    }
    list.splice(toIdx, 0, ...list.splice(fromIdx, 1));
    // 不在当前筛选 / 分区里的 Mod 按原有相对顺序追加在后面，顺序不会丢
    const rest = (order.length > 0 ? order : mods.map((mod) => mod.name)).filter(
      (name) => !list.includes(name),
    );
    setSort("custom");
    onSaveOrder([...list, ...rest]);
  };

  /** 当前筛选结果里第一个启用的 Mod（默认排序下排最前），用于「定位」 */
  const firstEnabled = useMemo(() => visible.find((mod) => mod.enabled) ?? null, [visible]);

  const focusEnabled = () => {
    if (!firstEnabled) {
      return;
    }
    pick(firstEnabled.name);
    // 列表 / 画廊都用 data-mod-name 标记，滚到可视区而不是只改选中态
    const node = containerRef.current?.querySelector<HTMLElement>(
      `[data-mod-name="${CSS.escape(firstEnabled.name)}"]`,
    );
    node?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  };

  const modLabel = (mod: ModItem) => displayModName(mod.name);
  const switchLabel = (mod: ModItem) => `${mod.enabled ? "停用" : "启用"} ${modLabel(mod)}`;

  const emptyState =
    mods.length === 0 ? (
      <div className="fill-empty">
        {sectionId !== "base" && (
          <div className="fill-empty-skin" aria-hidden="true">
            👗
          </div>
        )}
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={null} />
        <p className="fill-empty-title">{emptyTitle ?? "这个目录还没有 Mod"}</p>
        <p className="fill-empty-hint">
          {emptyHint ??
            "把 Mod 文件夹放进该角色目录（一个文件夹 = 一个 Mod），或用右上角「导入 Mod」。"}
        </p>
      </div>
    ) : (
      <div className="fill-empty">
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={null} />
        <p className="fill-empty-title">没有匹配的 Mod</p>
        <p className="fill-empty-hint">换个关键词，或改一下排序方式</p>
        <div className="character-empty-actions">
          <Button size="small" onClick={() => setKeyword("")}>
            清空搜索
          </Button>
        </div>
      </div>
    );

  return (
    <div className="mod-board-shell">
      <div
        ref={containerRef}
        className={`mod-view-container view-mode-${view}${resizing ? " is-resizing" : ""}`}
      >
        <div className="mod-view-panel">
          {titlebar}
          {sectionsBar}
          <div className="mod-sort-bar">
            <div className="mod-sort-main">
              <label className="mod-search">
                <SearchOutlined aria-hidden="true" />
                <input
                  type="text"
                  value={keyword}
                  onChange={(event) => setKeyword(event.target.value)}
                  placeholder="搜索 Mod"
                  aria-label="搜索 Mod"
                />
                {keyword && (
                  <button
                    type="button"
                    className="mod-search-clear"
                    aria-label="清空搜索"
                    onClick={() => setKeyword("")}
                  >
                    ✕
                  </button>
                )}
              </label>

              <span className="mod-sort-label">排序</span>
              {SORT_OPTIONS.map((option) => (
                <button
                  key={option.value}
                  type="button"
                  className={`mod-sort-option${sort === option.value ? " is-active" : ""}`}
                  title={option.title}
                  onClick={() => setSort(option.value)}
                >
                  {option.label}
                </button>
              ))}

            </div>

            <div className="mod-sort-aside">
              <button
                type="button"
                className="mod-focus-btn"
                disabled={!firstEnabled}
                aria-label="定位到当前启用的 Mod"
                title={
                  firstEnabled
                    ? `定位到当前启用的「${modLabel(firstEnabled)}」`
                    : "当前没有启用的 Mod"
                }
                onClick={focusEnabled}
              >
                <AimOutlined aria-hidden="true" />
                定位
              </button>
              <Tooltip title="重新扫描该角色目录">
                <Button
                  size="small"
                  icon={<ReloadOutlined aria-hidden="true" />}
                  aria-label="刷新"
                  onClick={onRefresh}
                  disabled={locked}
                />
              </Tooltip>
            </div>
          </div>

          {visible.length === 0 || mods.length === 0 ? (
            <div className="mod-view-empty">{emptyState}</div>
          ) : view === "gallery" ? (
            <div className="mod-gallery-grid-wrap">
              <div className="mod-gallery-grid">
                {visible.map((mod) => {
                  const active = mod.name === selectedMod?.name && !detailCollapsed;
                  return (
                    <div
                      key={mod.name}
                      data-mod-name={mod.name}
                      className={`mod-gallery-card${active ? " is-selected" : ""}`}
                      role="button"
                      tabIndex={0}
                      aria-pressed={active}
                      aria-label={`${modLabel(mod)}（${formatSize(mod.size)}）`}
                      onClick={() => pick(mod.name)}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          pick(mod.name);
                        }
                      }}
                    >
                      <div className="mod-gallery-card-image">
                        {assetSrc(mod.preview ?? null) ? (
                          <img
                            src={assetSrc(mod.preview ?? null) ?? ""}
                            alt=""
                            loading="lazy"
                          />
                        ) : (
                          <span className="mod-gallery-card-placeholder">无预览</span>
                        )}
                      </div>
                      <div className="mod-gallery-card-footer">
                        <span className="mod-gallery-card-name" title={mod.name}>
                          {modLabel(mod)}
                        </span>
                        <span
                          className="mod-gallery-card-toggle"
                          onClick={(event) => event.stopPropagation()}
                          onKeyDown={(event) => event.stopPropagation()}
                        >
                          <Switch
                            size="small"
                            checked={mod.enabled}
                            disabled={locked || folderDisabled}
                            onChange={() => toggle(mod)}
                            aria-label={switchLabel(mod)}
                          />
                        </span>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          ) : (
            <div className="mods-list">
              {visible.map((mod) => {
                const active = mod.name === selectedMod?.name;
                const isPinned = pinned.includes(mod.name);
                return (
                  <div
                    key={mod.name}
                    data-mod-name={mod.name}
                    className={`mod-row${active ? " is-selected" : ""}${
                      mod.enabled ? "" : " is-disabled"
                    }${dragOverName === mod.name ? " is-drag-over" : ""}`}
                    role="button"
                    tabIndex={0}
                    aria-pressed={active}
                    aria-label={`${modLabel(mod)}（${formatSize(mod.size)}）`}
                    onClick={() => pick(mod.name)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter" || event.key === " ") {
                        event.preventDefault();
                        pick(mod.name);
                      }
                    }}
                    onDragOver={(event) => overRowDrag(mod.name, event)}
                    onDrop={(event) => dropRowDrag(mod.name, event)}
                    onDragLeave={endRowDrag}
                  >
                    <span
                      className="mod-row-drag"
                      draggable
                      title="拖拽调整顺序（自动切到自定义排序）"
                      aria-label={`拖拽排序 ${modLabel(mod)}`}
                      onDragStart={(event) => startRowDrag(mod.name, event)}
                      onDragEnd={endRowDrag}
                    >
                      ⋮⋮
                    </span>
                    <span
                      className="mod-row-switch"
                      onClick={(event) => event.stopPropagation()}
                      onKeyDown={(event) => event.stopPropagation()}
                    >
                      <Switch
                        size="small"
                        checked={mod.enabled}
                        disabled={locked || folderDisabled}
                        onChange={() => toggle(mod)}
                        aria-label={switchLabel(mod)}
                      />
                    </span>
                    <span className="mod-row-copy">
                      <span className="mod-row-name" title={mod.name}>
                        {modLabel(mod)}
                      </span>
                      <span className="mod-row-sub" title={mod.name}>
                        {modFolderName(mod.name)}
                      </span>
                      <span className="mod-row-tags">
                        <span className="mod-row-tag">
                          {formatSize(mod.size)} · {mod.iniCount} 个 ini
                        </span>
                      </span>
                    </span>
                    <span
                      className="mod-row-actions"
                      onClick={(event) => event.stopPropagation()}
                      onKeyDown={(event) => event.stopPropagation()}
                    >
                      <button
                        type="button"
                        className={`mod-row-pin${isPinned ? " is-on" : ""}`}
                        aria-pressed={isPinned}
                        aria-label={`${isPinned ? "取消置顶" : "置顶"} ${modLabel(mod)}`}
                        title={isPinned ? "取消置顶" : "置顶（总是排在列表最前）"}
                        onClick={() => onTogglePin(mod.name, !isPinned)}
                      >
                        {isPinned ? (
                          <PushpinFilled aria-hidden="true" />
                        ) : (
                          <PushpinOutlined aria-hidden="true" />
                        )}
                      </button>
                      <button
                        type="button"
                        className="mod-row-delete"
                        aria-label={`删除 ${modLabel(mod)}`}
                        title="删除（移入回收站）"
                        onClick={() => setPendingDelete(mod)}
                      >
                        ×
                      </button>
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {view === "gallery" && selectedMod && (
          <div
            className={`mod-gallery-splitter${detailCollapsed ? " is-collapsed" : ""}${
              resizing ? " is-active" : ""
            }`}
            onMouseDown={(event) => {
              if ((event.target as HTMLElement).closest(".mod-gallery-collapse-btn")) {
                return;
              }
              if (detailCollapsed) {
                return;
              }
              event.preventDefault();
              setResizing(true);
            }}
            onDoubleClick={(event) => {
              if ((event.target as HTMLElement).closest(".mod-gallery-collapse-btn")) {
                return;
              }
              setDetailWidth(DEFAULT_DETAIL_WIDTH);
            }}
          >
            <button
              type="button"
              className="mod-gallery-collapse-btn"
              title="收起详情面板（点击 Mod 卡片可重新展开）"
              aria-label="收起详情"
              onMouseDown={(event) => event.stopPropagation()}
              onClick={(event) => {
                event.stopPropagation();
                setDetailCollapsed(true);
              }}
            >
              <span className="mod-gallery-collapse-arrow" aria-hidden="true">
                ›
              </span>
              <span className="mod-gallery-collapse-label">收起</span>
            </button>
            <div className="mod-gallery-splitter-handle" aria-hidden="true">
              <span className="mod-gallery-splitter-dot" />
              <span className="mod-gallery-splitter-dot" />
              <span className="mod-gallery-splitter-dot" />
            </div>
          </div>
        )}

        <aside
          className={`mod-detail-panel${view === "gallery" ? " gallery-mode" : ""}${
            view === "gallery" && (!selectedMod || detailCollapsed) ? " is-collapsed" : ""
          }${selectedMod ? "" : " is-blank"}`}
          style={
            view === "gallery"
              ? {
                  flex: "0 0 auto",
                  width: selectedMod && !detailCollapsed ? `${detailWidth}px` : 0,
                  minWidth: 0,
                  maxWidth: "none",
                }
              : undefined
          }
          aria-label="Mod 详情"
        >
          {selectedMod ? (
            <div className="mod-detail-card">
              <div className="mod-detail-cover" style={{ aspectRatio: coverRatio }}>
                {assetSrc(selectedMod.preview ?? null) ? (
                  <img
                    className="mod-detail-image"
                    src={assetSrc(selectedMod.preview ?? null) ?? ""}
                    alt=""
                    onLoad={(event) => {
                      const { naturalWidth, naturalHeight } = event.currentTarget;
                      if (naturalWidth > 0 && naturalHeight > 0) {
                        setCoverRatio(naturalWidth / naturalHeight);
                      }
                    }}
                  />
                ) : (
                  <span className="mod-detail-placeholder">该 Mod 未提供预览图</span>
                )}
                <span className={`mod-detail-badge${selectedMod.enabled ? " is-on" : ""}`}>
                  {selectedMod.enabled ? "启用中" : "已停用"}
                </span>
              </div>

              <div className="mod-detail-title">
                <h3 title={selectedMod.name}>{modLabel(selectedMod)}</h3>
                <button
                  type="button"
                  className="mod-detail-rename"
                  disabled={locked}
                  onClick={() => onRenameMod(selectedMod)}
                >
                  <EditOutlined aria-hidden="true" /> 重命名
                </button>
              </div>

              {/* 只在磁盘名与显示名不同时补一行（停用前缀 / 已规范化），避免重复同名 */}
              {modFolderName(selectedMod.name) !== modLabel(selectedMod) && (
                <div className="mod-detail-path" title={selectedMod.name}>
                  {modFolderName(selectedMod.name)}
                </div>
              )}

              <dl className="mod-detail-rows">
                <div className="mod-detail-row">
                  <dt>分区</dt>
                  <dd className="mod-detail-section-pick">
                    <Select
                      size="small"
                      value={sectionId}
                      aria-label="归档到外观分区"
                      popupMatchSelectWidth={false}
                      options={sections.map((item) => {
                        const name =
                          item.kind === "base"
                            ? "原角色"
                            : item.kind === "official"
                              ? `${item.name} · 官方`
                              : item.name;
                        // 与参考一致：下拉里带上各分区的 Mod 计数
                        const stats =
                          typeof item.modCount === "number"
                            ? ` · ${item.enabledCount ?? 0} 启用 / ${item.modCount} Mod`
                            : "";
                        return { value: item.id, label: `${name}${stats}` };
                      })}
                      onChange={(value) => onArchive(selectedMod.name, value)}
                    />
                    <span className="mod-section-pick-note">只调整整理位置，不改变启用状态</span>
                  </dd>
                </div>
                <div className="mod-detail-row">
                  <dt>状态</dt>
                  <dd>
                    <Switch
                      size="small"
                      checked={selectedMod.enabled}
                      disabled={locked || folderDisabled}
                      onChange={() => toggle(selectedMod)}
                      aria-label={switchLabel(selectedMod)}
                    />
                    <span className="mod-detail-state">
                      {selectedMod.enabled ? "游戏内生效" : "3DMigoto 会跳过"}
                    </span>
                  </dd>
                </div>
                <div className="mod-detail-row">
                  <dt>大小</dt>
                  <dd>{formatSize(selectedMod.size)}</dd>
                </div>
                <div className="mod-detail-row">
                  <dt>脚本</dt>
                  <dd>{selectedMod.iniCount} 个 ini</dd>
                </div>
              </dl>

              <div className="mod-detail-section">
                <div className="mod-detail-section-head">
                  <span className="mod-detail-section-title">备注</span>
                  <span className="mod-detail-count">{noteText.length}/500</span>
                </div>
                <textarea
                  className="mod-note-input"
                  rows={3}
                  maxLength={500}
                  value={noteText}
                  placeholder="给这个 Mod 写点备注，只保存在本机"
                  aria-label={`${modLabel(selectedMod)} 的备注`}
                  onChange={(event) =>
                    setNoteDraft({ name: selectedMod.name, text: event.target.value })
                  }
                />
                <div className="mod-note-actions">
                  <Button
                    size="small"
                    type="primary"
                    disabled={!noteDirty}
                    loading={savingNote}
                    onClick={() => void saveNote()}
                  >
                    保存
                  </Button>
                  {noteDirty && <span className="mod-detail-hint">有未保存的修改</span>}
                </div>
              </div>

              <div className="mod-detail-section">
                <div className="mod-detail-section-head">
                  <span className="mod-detail-section-title">快捷键</span>
                  {hotkeys.length > 0 && (
                    <span className="mod-detail-count">{hotkeys.length} 个</span>
                  )}
                </div>
                {hotkeysLoading ? (
                  <span className="mod-detail-empty">读取中…</span>
                ) : hotkeys.length === 0 ? (
                  <span className="mod-detail-empty">暂无快捷键</span>
                ) : (
                  <ul className="mod-hotkey-list">
                    {hotkeys.map((item) => (
                      <li key={`${item.name}-${item.key}`} className="mod-hotkey-row">
                        <span className="mod-hotkey-name" title={item.name}>
                          {item.name}
                        </span>
                        <kbd className="mod-hotkey-key">{item.key}</kbd>
                        {item.kind && (
                          <span className="mod-hotkey-kind">{kindLabel(item.kind)}</span>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
              </div>

              <div className="mod-detail-actions">
                <Button
                  size="small"
                  icon={pinned.includes(selectedMod.name) ? <PushpinFilled /> : <PushpinOutlined />}
                  onClick={() =>
                    onTogglePin(selectedMod.name, !pinned.includes(selectedMod.name))
                  }
                >
                  {pinned.includes(selectedMod.name) ? "取消置顶" : "置顶"}
                </Button>
                <Button
                  size="small"
                  icon={<FolderOpenOutlined aria-hidden="true" />}
                  onClick={() => onRevealMod(selectedMod)}
                >
                  打开目录
                </Button>
                <Button
                  size="small"
                  danger
                  icon={<DeleteOutlined aria-hidden="true" />}
                  onClick={() => setPendingDelete(selectedMod)}
                >
                  删除
                </Button>
              </div>
            </div>
          ) : null}
        </aside>
      </div>

      <div className="mod-list-foot">
        <div className="mod-foot-row">
          <Typography.Text type="secondary" style={{ fontSize: 11 }}>
            停用 = 给 Mod 文件夹加 DISABLED_ 前缀（3DMigoto 会跳过），游戏内按 F10 重载。
          </Typography.Text>
          <span className="mod-foot-actions">
            <Button
              type="text"
              size="small"
              disabled={locked}
              onClick={() => onSetAllEnabled(true)}
            >
              全部启用
            </Button>
            <Button
              type="text"
              size="small"
              disabled={locked || folderDisabled}
              onClick={() => onSetAllEnabled(false)}
            >
              全部停用
            </Button>
          </span>
        </div>
        {!singleMode && enabledCount > 1 && (
          <Typography.Text
            type="warning"
            style={{ display: "block", fontSize: 11, marginTop: 2 }}
          >
            同一角色启用多个 Mod 可能互相冲突（约定：一个角色只启用一个）
          </Typography.Text>
        )}
      </div>

      <Modal
        open={pendingDelete !== null}
        onCancel={() => setPendingDelete(null)}
        footer={null}
        centered
        width={420}
        destroyOnHidden
        className="mod-delete-modal"
        rootClassName="mod-delete-root"
        aria-label="确认删除 Mod"
      >
        <div className="mod-delete-head">
          <span className="mod-delete-icon" aria-hidden="true">
            ⚠️
          </span>
          <h3>确认删除</h3>
        </div>
        <p className="mod-delete-text">
          确定要把模组 “{pendingDelete ? modLabel(pendingDelete) : ""}” 移入回收站吗？
          <br />
          之后可在系统回收站中恢复。
        </p>
        <div className="mod-delete-actions">
          <button
            type="button"
            className="mod-delete-confirm"
            onClick={() => {
              const target = pendingDelete;
              setPendingDelete(null);
              if (target) {
                onDeleteMod(target);
              }
            }}
          >
            移入回收站
          </button>
          <button
            type="button"
            className="mod-delete-cancel"
            onClick={() => setPendingDelete(null)}
          >
            取消
          </button>
        </div>
      </Modal>
    </div>
  );
});
