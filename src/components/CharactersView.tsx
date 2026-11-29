import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { DragEvent } from "react";
import {
  App as AntdApp,
  Button,
  Dropdown,
  Empty,
  Input,
  Modal,
  Segmented,
  Select,
  Typography,
} from "antd";
import {
  ArrowLeftOutlined,
  FileAddOutlined,
  FolderOpenOutlined,
  ImportOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
} from "@ant-design/icons";

import { CharacterCard } from "./CharacterCard";
import { ModList } from "./ModList";
import { ModSectionRail } from "./ModSectionRail";
import type { ModViewMode } from "./ModList";
import type { ModOpResult } from "../hooks/useLauncher";
import { api } from "../lib/api";
import {
  BASE_SECTION_ID,
  BASE_SECTION_NAME,
  buildSections,
  sectionNameOf,
} from "../lib/modSections";
import type { ModSectionView } from "../lib/modSections";
import { skinsOf } from "../lib/skinCatalog";
import {
  CATEGORY_OPTIONS,
  buildCharacterCards,
  filterCards,
  folderPathLabel,
  normalizeFolderName,
  renameFolderName,
  sortCards,
} from "../lib/characterView";
import type {
  CharacterCardData,
  CharacterCategory,
  CharacterSort,
} from "../lib/characterView";
import {
  displayModName,
  hasDisabledPrefix,
  stripDisabledPrefix,
} from "../lib/modGroup";
import { formatSize } from "../lib/format";
import { isTauri } from "../lib/tauri-env";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { BusyAction, ModHotkey, ModItem, ModMeta } from "../types";

/** 角色页需要的写操作（数据层统一返回 ok / 文案，页面负责 toast） */
export interface CharacterActions {
  createFolder: (name: string, category: string) => Promise<ModOpResult>;
  renameFolder: (from: string, to: string) => Promise<ModOpResult>;
  deleteFolder: (name: string) => Promise<ModOpResult>;
  openModFolder: (folder: string) => void;
  openFolderPath: (path: string) => void;
  toggleMod: (name: string) => void;
  toggleModSingle: (name: string) => Promise<ModOpResult>;
  renameMod: (name: string, newName: string) => Promise<ModOpResult>;
  deleteMod: (name: string) => Promise<ModOpResult>;
  setFolderEnabled: (folder: string, enabled: boolean) => Promise<ModOpResult>;
  pickModSources: (mode: "files" | "folder") => Promise<string[]>;
  importMods: (folder: string, sources: string[]) => Promise<ModOpResult>;
  refresh: () => void;
}

interface CharactersViewProps {
  mods: ModItem[];
  /** Mods 下的一级目录（含空目录） */
  folders: string[];
  /** 角色目录 → 预览图 asset:// 地址 */
  previews: Record<string, string>;
  busy: BusyAction;
  /** 页面内统一搜索关键字（角色 / 英文 / 拼音 / 内含 Mod 名） */
  query: string;
  selectedFolder: string | null;
  onSelectFolder: (folder: string | null) => void;
  onQueryChange: (query: string) => void;
  onClearQuery: () => void;
  actions: CharacterActions;
}

const SORT_OPTIONS: { label: string; value: CharacterSort; title?: string }[] = [
  { label: "常用", value: "common", title: "按你拖拽调整过的顺序显示，拖拽卡片即可调整" },
  { label: "图鉴顺序", value: "roster" },
  { label: "名称", value: "name" },
  { label: "Mod 数量", value: "mods" },
];

/** 角色卡「常用」顺序的 localStorage 键（仅 UI 偏好，不进 mod_meta.json） */
const CARD_ORDER_KEY = "apmanager.cardOrder";

const CATEGORY_SELECT = ["角色", "场景", "武器", "特效"].map((value) => ({  label: value,
  value,
}));

/** 目录 / Mod 名合法性（与后端 validate_name 对齐，仅做即时提示） */
function invalidName(name: string): string | null {
  const value = name.trim();
  if (!value) {
    return "名称不能为空";
  }
  if (value.length > 40) {
    return "名称最多 40 个字符";
  }
  if (/[<>:"|?*\\/]/.test(value)) {
    return "不能包含 < > : \" | ? * \\ / 等字符";
  }
  if (value === "." || value === ".." || /[. ]$/.test(value)) {
    return "不能以点或空格结尾";
  }
  return null;
}

/** 角色管理：角色一览卡片网格 + 角色详情（Mod 列表） */
export function CharactersView({
  mods,
  folders,
  previews,
  busy,
  query,
  selectedFolder,
  onSelectFolder,
  onQueryChange,
  onClearQuery,
  actions,
}: CharactersViewProps) {
  const { message, modal } = AntdApp.useApp();

  const [category, setCategory] = useState<CharacterCategory>("全部");
  const [onlyWithMods, setOnlyWithMods] = useState(false);
  const [sort, setSort] = useState<CharacterSort>("roster");
  const [singleMode, setSingleMode] = useState(
    () => window.localStorage.getItem("apmanager.singleMode") === "1",
  );
  // 列表 / 画廊记忆（参考项目同名行为：默认列表，切过就记住）
  const [modView, setModView] = useState<ModViewMode>(() =>
    window.localStorage.getItem("apmanager.modView") === "gallery" ? "gallery" : "list",
  );

  const [createOpen, setCreateOpen] = useState(false);
  const [createName, setCreateName] = useState("");
  const [createCategory, setCreateCategory] = useState("角色");
  const [renaming, setRenaming] = useState<CharacterCardData | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [modRenaming, setModRenaming] = useState<ModItem | null>(null);
  const [modRenameValue, setModRenameValue] = useState("");
  const [submitting, setSubmitting] = useState(false);
  /** 备注 / 置顶 / 外观分区（配置目录里的 mod_meta.json） */
  const [meta, setMeta] = useState<ModMeta>({
    notes: {},
    pinned: [],
    sections: {},
    sectionOf: {},
    order: {},
  });
  /** 当前角色选中的外观分区（按角色目录分别记忆） */
  const [activeSection, setActiveSection] = useState(BASE_SECTION_ID);
  /** 角色卡「常用」顺序（纯 UI 偏好，存 localStorage） */
  const [cardOrder, setCardOrderState] = useState<string[]>(() => {
    try {
      const parsed: unknown = JSON.parse(
        window.localStorage.getItem(CARD_ORDER_KEY) ?? "[]",
      );
      return Array.isArray(parsed) ? parsed.filter((item) => typeof item === "string") : [];
    } catch {
      return [];
    }
  });
  /** 拖拽导入：拖进窗口的 Mod 文件 / 文件夹（drop 后弹确认安装） */
  const [dropDragging, setDropDragging] = useState(false);
  const [dropOpen, setDropOpen] = useState(false);
  const [dropPaths, setDropPaths] = useState<string[]>([]);
  const [dropTarget, setDropTarget] = useState("");
  /** 当前角色目录的 ref：拖放监听只注册一次，drop 时从这里取默认目标 */
  const activeFolderRef = useRef<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    void api
      .getModMeta()
      .then((value) => {
        if (!cancelled) {
          setMeta({
            ...value,
            sections: value.sections ?? {},
            sectionOf: value.sectionOf ?? {},
            order: value.order ?? {},
          });
        }
      })
      .catch(() => {
        // 浏览器预览或读取失败时按空数据处理，不影响列表
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    window.localStorage.setItem("apmanager.singleMode", singleMode ? "1" : "0");
  }, [singleMode]);

  useEffect(() => {
    try {
      window.localStorage.setItem(CARD_ORDER_KEY, JSON.stringify(cardOrder));
    } catch {
      // localStorage 不可用时忽略，顺序只在本次会话内生效
    }
  }, [cardOrder]);

  // 拖拽导入：把 Mod 文件 / 文件夹拖进窗口（Tauri 原生拖放，浏览器预览下没有该事件）
  useEffect(() => {
    // getCurrentWebview 依赖 Tauri 运行时注入的窗口元数据，预览环境直接跳过
    if (!isTauri) {
      return;
    }
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    try {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          if (event.payload.type === "enter" || event.payload.type === "over") {
            setDropDragging(true);
            return;
          }
          setDropDragging(false);
          if (event.payload.type === "drop" && event.payload.paths.length > 0) {
            setDropPaths(event.payload.paths);
            setDropTarget(activeFolderRef.current ?? "");
            setDropOpen(true);
          }
        })
        .then((stop) => {
          if (cancelled) {
            stop();
          } else {
            unlisten = stop;
          }
        })
        .catch(() => {
          // 拖放事件不可用时忽略，导入仍可走「导入 Mod」按钮
        });
    } catch {
      // 运行时缺少窗口元数据时忽略
      return;
    }
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    window.localStorage.setItem("apmanager.modView", modView);
  }, [modView]);

  const cards = useMemo(
    () => buildCharacterCards(mods, folders, previews),
    [mods, folders, previews],
  );
  // 关键词 + 显示范围先筛一遍，分类只在此基础上切换，分类计数才不会随选中分类跳动
  const scoped = useMemo(
    () => filterCards(cards, { keyword: query, category: "全部", onlyWithMods }),
    [cards, query, onlyWithMods],
  );
  const categoryCounts = useMemo(() => {
    const map: Partial<Record<CharacterCategory, number>> = {};
    for (const card of scoped) {
      map[card.category] = (map[card.category] ?? 0) + 1;
    }
    return map;
  }, [scoped]);
  const categoryOptions = useMemo(
    () =>
      CATEGORY_OPTIONS.map((value) => ({
        value,
        label:
          value === "全部" || !categoryCounts[value]
            ? value
            : `${value} ${categoryCounts[value]}`,
      })),
    [categoryCounts],
  );
  const visible = useMemo(
    () =>
      sortCards(
        category === "全部"
          ? scoped
          : scoped.filter((card) => card.category === category),
        sort,
        cardOrder,
      ),
    [scoped, category, sort, cardOrder],
  );
  const activeCard = useMemo(
    () => cards.find((card) => card.folder === selectedFolder) ?? null,
    [cards, selectedFolder],
  );
  activeFolderRef.current = activeCard?.folder ?? null;

  /** 当前角色的分区（原角色 + 官方装扮 + 自定义），带各自的 Mod 与启用计数 */
  const sections = useMemo<ModSectionView[]>(
    () =>
      buildSections(
        meta.sections[activeCard?.folder ?? ""] ?? [],
        activeCard?.mods ?? [],
        meta.sectionOf,
        activeCard ? skinsOf(activeCard.label) : [],
      ),
    [meta.sections, meta.sectionOf, activeCard],
  );
  const currentSection = sections.find((section) => section.id === activeSection) ?? sections[0];

  // 换角色时恢复上次查看的分区
  useEffect(() => {
    if (!activeCard) {
      return;
    }
    const stored = window.localStorage.getItem(`apmanager.section.${activeCard.folder}`);
    setActiveSection(stored || BASE_SECTION_ID);
  }, [activeCard?.folder]);

  // 分区被删除 / 数据变化后选中项失效，回到原角色
  useEffect(() => {
    if (!sections.some((section) => section.id === activeSection)) {
      setActiveSection(BASE_SECTION_ID);
    }
  }, [sections, activeSection]);

  useEffect(() => {
    if (!activeCard) {
      return;
    }
    window.localStorage.setItem(`apmanager.section.${activeCard.folder}`, activeSection);
  }, [activeSection, activeCard?.folder]);

  /** 角色卡「常用」排序的拖拽状态（整卡可拖，只在「常用」排序下调整顺序） */
  const cardDrag = useRef<string | null>(null);
  const [cardDragOver, setCardDragOver] = useState<string | null>(null);

  const startCardDrag = (folder: string, event: DragEvent<HTMLElement>) => {
    cardDrag.current = folder;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", folder);
  };

  const overCardDrag = (folder: string, event: DragEvent<HTMLElement>) => {
    if (!cardDrag.current || cardDrag.current === folder) {
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    setCardDragOver(folder);
  };

  const endCardDrag = () => {
    cardDrag.current = null;
    setCardDragOver(null);
  };

  /** 落下：把拖拽卡片移到目标位置，保存「常用」顺序并自动切到常用排序 */
  const dropCardDrag = (folder: string, event: DragEvent<HTMLElement>) => {
    event.preventDefault();
    const from = cardDrag.current;
    endCardDrag();
    if (!from || from === folder) {
      return;
    }
    const list = visible.map((card) => card.folder);
    const fromIdx = list.indexOf(from);
    const toIdx = list.indexOf(folder);
    if (fromIdx < 0 || toIdx < 0) {
      return;
    }
    list.splice(toIdx, 0, ...list.splice(fromIdx, 1));
    // 被筛掉的目录按原相对顺序追加在后，顺序不丢
    const rest = cards.map((card) => card.folder).filter((item) => !list.includes(item));
    setSort("common");
    setCardOrderState([...list, ...rest]);
  };

  const notify = (result: ModOpResult) => {
    if (result.ok) {
      message.success(result.text);
    } else {
      message.error(result.text);
    }
  };

  const openCreate = () => {
    setCreateName("");
    setCreateCategory("角色");
    setCreateOpen(true);
  };

  const submitCreate = async () => {
    if (invalidName(createName)) {
      return;
    }
    setSubmitting(true);
    const result = await actions.createFolder(createName, createCategory);
    setSubmitting(false);
    notify(result);
    if (result.ok) {
      setCreateOpen(false);
      onSelectFolder(normalizeFolderName(createName, createCategory));
    }
  };

  const openRename = (card: CharacterCardData) => {
    setRenaming(card);
    setRenameValue(card.label);
  };

  const submitRename = async () => {
    if (!renaming || invalidName(renameValue)) {
      return;
    }
    setSubmitting(true);
    const result = await actions.renameFolder(renaming.folder, renameValue);
    setSubmitting(false);
    notify(result);
    if (result.ok) {
      if (selectedFolder === renaming.folder) {
        onSelectFolder(renameFolderName(renaming.folder, renameValue));
      }
      setRenaming(null);
    }
  };

  const confirmDelete = (card: CharacterCardData) => {
    const empty = card.mods.length === 0;
    modal.confirm({
      title: `删除角色「${card.label}」${empty ? "" : `及 ${card.mods.length} 个 Mod`}？`,
      content: (
        <div className="character-confirm">
          <p>目录：{folderPathLabel(card.folder)}</p>
          {!empty && (
            <p>
              共 {card.mods.length} 个 Mod，合计 {formatSize(card.totalSize)}。
            </p>
          )}
          <p className="character-confirm-warn">
            删除后不可恢复；需要保留请先点「打开目录」备份。
          </p>
        </div>
      ),
      okText: empty ? "删除空目录" : `删除 ${card.mods.length} 个 Mod`,
      okButtonProps: { danger: true },
      cancelText: "取消",
      onOk: async () => {
        const result = await actions.deleteFolder(card.folder);
        notify(result);
        if (result.ok && selectedFolder === card.folder) {
          onSelectFolder(null);
        }
      },
    });
  };

  const handleImport = async (mode: "files" | "folder") => {
    if (!activeCard) {
      return;
    }
    const sources = await actions.pickModSources(mode);
    if (sources.length === 0) {
      return;
    }
    notify(await actions.importMods(activeCard.folder, sources));
  };

  const submitRenameMod = async () => {
    if (!modRenaming || !modRenameValue.trim()) {
      return;
    }
    setSubmitting(true);
    const result = await actions.renameMod(modRenaming.name, modRenameValue);
    setSubmitting(false);
    notify(result);
    if (result.ok) {
      setModRenaming(null);
    }
  };

  const revealMod = (mod: ModItem) => {
    actions.openFolderPath(mod.path);
  };

  const saveModNote = async (name: string, note: string) => {
    try {
      setMeta(await api.setModNote(name, note));
      message.success(note.trim() ? "备注已保存" : "备注已清空");
      return true;
    } catch (error) {
      message.error(`保存备注失败：${String(error)}`);
      return false;
    }
  };

  const togglePin = async (name: string, pinned: boolean) => {
    // 先本地生效：置顶行立即跳到最前，不用等写盘回来
    setMeta((prev) => ({
      ...prev,
      pinned: pinned
        ? [...prev.pinned.filter((item) => item !== name), name]
        : prev.pinned.filter((item) => item !== name),
    }));
    try {
      setMeta(await api.setModPinned(name, pinned));
    } catch (error) {
      message.error(`置顶失败：${String(error)}`);
    }
  };

  const loadHotkeys = useCallback(async (name: string): Promise<ModHotkey[]> => {
    try {
      return await api.listModHotkeys(name);
    } catch {
      return [];
    }
  }, []);

  /** 新建自定义分区；返回错误文案给弹窗显示，成功返回 null */
  const createSection = async (name: string, subtitle: string): Promise<string | null> => {
    if (!activeCard) {
      return "没有选中角色";
    }
    try {
      const next = await api.createModSection(activeCard.folder, name, subtitle);
      setMeta(next);
      const created = (next.sections[activeCard.folder] ?? []).find(
        (section) => section.name === name.trim(),
      );
      if (created) {
        setActiveSection(created.id);
      }
      message.success(`已创建分区「${created?.name ?? name.trim()}」`);
      return null;
    } catch (error) {
      return String(error);
    }
  };

  /** 删除分区：Mod 只归回原角色，不删文件、不改启用状态 */
  const deleteSection = (section: ModSectionView) => {
    modal.confirm({
      title: `删除分区「${section.name}」？`,
      content: (
        <div className="character-confirm">
          <p>
            分区内的 {section.modCount} 个 Mod 不会被删除，会归回「{BASE_SECTION_NAME}」。
          </p>
          <p className="character-confirm-warn">只影响分区归属，不改动 Mod 文件与启用状态。</p>
        </div>
      ),
      okText: "归回并删除分区",
      okButtonProps: { danger: true },
      cancelText: "取消",
      onOk: async () => {
        try {
          setMeta(await api.deleteModSection(section.id));
          if (activeSection === section.id) {
            setActiveSection(BASE_SECTION_ID);
          }
          message.success("分区已删除，Mod 已归回原角色");
        } catch (error) {
          message.error(`删除分区失败：${String(error)}`);
        }
      },
    });
  };

  /** 归档：把 Mod 移进指定分区（base = 归回原角色） */
  const archiveMod = async (name: string, sectionId: string) => {
    try {
      setMeta(await api.setModSection(name, sectionId));
      const label =
        sectionId === BASE_SECTION_ID ? BASE_SECTION_NAME : sectionNameOf(sections, sectionId);
      message.success(`已归档到「${label}」`);
    } catch (error) {
      message.error(`归档失败：${String(error)}`);
    }
  };

  /** 保存「自定义」排序（mod_meta.json），失败只提示、界面保持拖完的样子 */
  const saveModOrder = async (next: string[]) => {
    if (!activeCard) {
      return;
    }
    try {
      setMeta(await api.setModOrder(activeCard.folder, next));
    } catch (error) {
      message.error(`保存排序失败：${String(error)}`);
    }
  };

  /** 确认安装拖进来的 Mod（ini / 文件夹 / zip 复制到目标角色目录） */
  const confirmDropInstall = async () => {
    if (dropPaths.length === 0 || !dropTarget || submitting) {
      return;
    }
    setSubmitting(true);
    try {
      notify(await actions.importMods(dropTarget, dropPaths));
      setDropOpen(false);
      setDropPaths([]);
      onSelectFolder(dropTarget);
    } finally {
      setSubmitting(false);
    }
  };

  /** 角色一览页的导入入口：选好文件 / 文件夹后弹「确认安装」选目标角色 */
  const importPicked = async (mode: "files" | "folder") => {
    const sources = await actions.pickModSources(mode);
    if (sources.length === 0) {
      return;
    }
    setDropPaths(sources);
    setDropTarget(activeCard?.folder ?? "");
    setDropOpen(true);
  };

  const dialogs = (
    <>
      <Modal
        open={createOpen}
        title="新增角色"
        okText="创建"
        cancelText="取消"
        confirmLoading={submitting}
        okButtonProps={{ disabled: invalidName(createName) !== null }}
        onOk={submitCreate}
        onCancel={() => setCreateOpen(false)}
      >
        <div className="character-form">
          <Input
            autoFocus
            value={createName}
            maxLength={40}
            placeholder="角色名，例如：寒悠悠"
            aria-label="角色名"
            onChange={(event) => setCreateName(event.target.value)}
            onPressEnter={submitCreate}
          />
          <Select
            aria-label="目录分类"
            value={createCategory}
            options={CATEGORY_SELECT}
            onChange={setCreateCategory}
            style={{ width: 120 }}
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            将创建目录 Mods\{normalizeFolderName(createName || "名字", createCategory)}
            {invalidName(createName) ? `（${invalidName(createName)}）` : ""}
          </Typography.Text>
        </div>
      </Modal>

      <Modal
        open={renaming !== null}
        title="重命名角色"
        okText="保存"
        cancelText="取消"
        confirmLoading={submitting}
        okButtonProps={{ disabled: invalidName(renameValue) !== null }}
        onOk={submitRename}
        onCancel={() => setRenaming(null)}
      >
        <div className="character-form">
          <Input
            autoFocus
            value={renameValue}
            maxLength={40}
            aria-label="新的角色名"
            onChange={(event) => setRenameValue(event.target.value)}
            onPressEnter={submitRename}
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            将重命名为 {renaming ? folderPathLabel(renameFolderName(renaming.folder, renameValue)) : ""}
          </Typography.Text>
          {renaming?.isDefault && (
            <Typography.Text type="secondary" style={{ fontSize: 12 }}>
              重命名默认角色目录后，将不再按图鉴顺序排在前面。
            </Typography.Text>
          )}
        </div>
      </Modal>

      <Modal
        open={modRenaming !== null}
        title="重命名 Mod"
        okText="保存"
        cancelText="取消"
        confirmLoading={submitting}
        okButtonProps={{ disabled: invalidName(modRenameValue) !== null }}
        onOk={submitRenameMod}
        onCancel={() => setModRenaming(null)}
      >
        <div className="character-form">
          <Input
            autoFocus
            value={modRenameValue}
            maxLength={60}
            aria-label="新的 Mod 名称"
            onChange={(event) => setModRenameValue(event.target.value)}
            onPressEnter={submitRenameMod}
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            只改 Mod 文件夹名，启用状态与内部文件保持不变。
          </Typography.Text>
        </div>
      </Modal>

      {/* 拖拽导入：把 Mod 文件 / 文件夹拖进窗口后确认目标角色 */}
      <Modal
        open={dropOpen}
        title="确认安装 Mod"
        okText="确认安装"
        cancelText="取消"
        confirmLoading={submitting}
        okButtonProps={{ disabled: dropPaths.length === 0 || !dropTarget }}
        onOk={() => void confirmDropInstall()}
        onCancel={() => setDropOpen(false)}
      >
        <div className="character-form">
          <p className="mod-drop-paths">
            {dropPaths.map((path) => (
              <span key={path} className="mod-drop-path" title={path}>
                {path}
              </span>
            ))}
          </p>
          <Select
            aria-label="目标角色"
            value={dropTarget || undefined}
            placeholder="选择目标角色"
            style={{ width: "100%" }}
            options={folders.map((item) => ({ value: item, label: item }))}
            onChange={(value) => setDropTarget(value)}
          />
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            ini / 文件夹 / zip / 7z / rar 都可以直接拖入，将复制到目标角色目录。
          </Typography.Text>
        </div>
      </Modal>

      {/* 拖入文件时的全屏遮罩（对齐参考 global-drop-overlay） */}
      {dropDragging && (
        <div className="mod-drop-overlay" role="status">
          <div className="mod-drop-overlay-card">
            <div className="mod-drop-overlay-icon" aria-hidden="true">
              📁
            </div>
            <h2>拖入 Mod 文件 / 文件夹</h2>
            <p>松开鼠标后确认安装信息</p>
          </div>
        </div>
      )}
    </>
  );

  if (!activeCard) {
    const enabled = mods.filter((mod) => mod.enabled).length;
    return (
      <div className="page-wrap page-scroll page-with-heading character-page">
        <header className="page-heading">
          <div>
            <h1>模型列表</h1>
          </div>
          <div className="character-head-side">
            <span className="page-heading-meta">
              {cards.length} 个目录 · {mods.length} 个 Mod · {enabled} 个启用
            </span>
            <div className="character-head-actions">
              <Button
                icon={<ImportOutlined aria-hidden="true" />}
                disabled={busy !== null}
                onClick={() => void importPicked("files")}
              >
                批量导入
              </Button>
              <Button
                icon={<FileAddOutlined aria-hidden="true" />}
                disabled={busy !== null}
                onClick={() => void importPicked("folder")}
              >
                整合包导入
              </Button>
              <Button
                icon={<ReloadOutlined aria-hidden="true" />}
                loading={busy === "mods"}
                onClick={actions.refresh}
              >
                刷新/整理
              </Button>
            </div>
          </div>
        </header>

        <div className="character-toolbar">
          <Input
            className="character-search"
            allowClear
            value={query}
            onChange={(event) => onQueryChange(event.target.value)}
            prefix={<SearchOutlined aria-hidden="true" />}
            placeholder="搜索角色 / 英文名 / 拼音 / Mod"
            aria-label="搜索角色"
          />
          <Segmented
            aria-label="分类筛选"
            value={category}
            options={categoryOptions}
            onChange={(value) => setCategory(value as CharacterCategory)}
          />
          <Segmented
            aria-label="显示范围"
            value={onlyWithMods ? "mods" : "all"}
            options={[
              { label: "有 Mod", value: "mods" },
              { label: "全部", value: "all" },
            ]}
            onChange={(value) => setOnlyWithMods(value === "mods")}
          />
          <Select
            aria-label="排序方式"
            value={sort}
            options={SORT_OPTIONS}
            style={{ width: 132 }}
            onChange={(value) => setSort(value)}
          />
          <span className="character-toolbar-hint">
            显示 {visible.length} / {cards.length} 项
          </span>
        </div>

        <div className="character-grid">
          <button type="button" className="character-card is-add" onClick={openCreate}>
            <span className="character-add-icon" aria-hidden="true">
              <PlusOutlined />
            </span>
            <span className="character-add-title">新增角色</span>
          </button>

          {visible.map((card) => (
            <CharacterCard
              key={card.folder}
              card={card}
              busy={busy !== null}
              onOpen={onSelectFolder}
              onRename={openRename}
              onDelete={confirmDelete}
              onOpenFolder={actions.openModFolder}
              onDragStart={(event) => startCardDrag(card.folder, event)}
              onDragOver={(event) => overCardDrag(card.folder, event)}
              onDrop={(event) => dropCardDrag(card.folder, event)}
              onDragEnd={endCardDrag}
              isDragOver={cardDragOver === card.folder}
            />
          ))}
        </div>

        {visible.length === 0 && (
          <div className="fill-empty character-empty">
            <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={null} />
            <p className="fill-empty-title">没有匹配的角色</p>
            <p className="fill-empty-hint">
              试试更短的关键词，或切回「全部 / 全部角色」查看。
            </p>
            <div className="character-empty-actions">
              <Button
                size="small"
                onClick={() => {
                  setCategory("全部");
                  setOnlyWithMods(false);
                }}
              >
                重置筛选
              </Button>
              {query.trim() !== "" && (
                <Button size="small" onClick={onClearQuery}>
                  清空搜索
                </Button>
              )}
            </div>
          </div>
        )}

        {dialogs}
      </div>
    );
  }

  const folder = activeCard.folder;
  const folderDisabled = hasDisabledPrefix(folder);
  const titlebar = (
    <div className="mod-view-titlebar">
      <Button
        type="text"
        icon={<ArrowLeftOutlined aria-hidden="true" />}
        aria-label="返回角色一览"
        onClick={() => onSelectFolder(null)}
      />
      <div
        className="mod-view-title-copy"
        title={`${activeCard.en ? `${activeCard.en} · ` : ""}${folderPathLabel(activeCard.folder)}`}
      >
        <h1>
          <span className="mod-view-name">{activeCard.label}</span>
          <span className="mod-view-badge" data-category={activeCard.category}>
            {activeCard.category}
          </span>
        </h1>
        <p>
          {activeCard.mods.length} Mod · {activeCard.enabled} 启用 ·{" "}
          {formatSize(activeCard.totalSize)}
        </p>
      </div>
      <div className="mod-view-titlebar-actions">
        {folderDisabled && (
          <span
            className="character-detail-note"
            title="该角色目录带 DISABLED 前缀，游戏内不会加载；点列表底部「全部启用」恢复"
          >
            目录已停用
          </span>
        )}
        <Dropdown
          trigger={["click"]}
          menu={{
            items: [
              {
                key: "files",
                icon: <FileAddOutlined aria-hidden="true" />,
                label: "选择 Mod 文件（.ini / .zip）",
              },
              {
                key: "folder",
                icon: <FolderOpenOutlined aria-hidden="true" />,
                label: "选择 Mod 文件夹",
              },
            ],
            onClick: ({ key }) => {
              void handleImport(key === "folder" ? "folder" : "files");
            },
          }}
        >
          <Button
            type="primary"
            size="small"
            icon={<ImportOutlined aria-hidden="true" />}
            loading={busy === "mods"}
          >
            导入 Mod
          </Button>
        </Dropdown>
        <button
          type="button"
          className={`character-mode-pill${singleMode ? " is-on" : ""}`}
          aria-pressed={singleMode}
          disabled={folderDisabled || busy !== null}
          title="开启后，启用一个 Mod 会自动停用同角色的其它 Mod"
          onClick={() => setSingleMode((value) => !value)}
        >
          <span className="character-mode-dot" aria-hidden="true" />
          单选
        </button>
        <button
          type="button"
          className={`view-mode-toggle ${modView === "gallery" ? "is-gallery" : "is-list"}`}
          aria-label={modView === "gallery" ? "切换到列表视图" : "切换到画廊视图"}
          title={modView === "gallery" ? "切回列表视图" : "切换到画廊视图（以大图网格展示 Mod）"}
          onClick={() => setModView(modView === "gallery" ? "list" : "gallery")}
        >
          <span className="view-mode-toggle-icon" aria-hidden="true">
            {modView === "gallery" ? (
              <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                <rect x="1" y="2" width="12" height="2" rx="1" fill="currentColor" />
                <rect x="1" y="6" width="12" height="2" rx="1" fill="currentColor" />
                <rect x="1" y="10" width="12" height="2" rx="1" fill="currentColor" />
              </svg>
            ) : (
              <svg width="14" height="14" viewBox="0 0 14 14" fill="none">
                <rect x="1" y="1" width="5" height="5" rx="1" fill="currentColor" />
                <rect x="8" y="1" width="5" height="5" rx="1" fill="currentColor" />
                <rect x="1" y="8" width="5" height="5" rx="1" fill="currentColor" />
                <rect x="8" y="8" width="5" height="5" rx="1" fill="currentColor" />
              </svg>
            )}
          </span>
          <span className="view-mode-toggle-label">
            {modView === "gallery" ? "进入列表" : "进入画廊"}
          </span>
        </button>
      </div>
    </div>
  );

  return (
    <div className="page-wrap page-with-heading character-page character-detail">
      <ModList
        key={activeCard.folder}
        titlebar={titlebar}
        sectionsBar={
          <ModSectionRail
            characterName={activeCard.label}
            sections={sections}
            activeId={currentSection.id}
            busy={busy !== null}
            onSelect={setActiveSection}
            onCreate={createSection}
            onDelete={deleteSection}
          />
        }
        mods={currentSection.mods}
        busy={busy}
        singleMode={singleMode}
        folderDisabled={folderDisabled}
        view={modView}
        sections={sections}
        sectionId={currentSection.id}
        onArchive={(name, id) => {
          void archiveMod(name, id);
        }}
        order={meta.order[activeCard.folder] ?? []}
        onSaveOrder={(next) => {
          void saveModOrder(next);
        }}
        emptyTitle={currentSection.id === BASE_SECTION_ID ? undefined : "当前分区还没有 Mod"}
        emptyHint={
          currentSection.id === BASE_SECTION_ID
            ? undefined
            : "在右侧详情的「分区」里选这个分区即可归档；切换分区不会改变启用状态。"
        }
        pinned={meta.pinned}
        notes={meta.notes}
        onSaveNote={saveModNote}
        onTogglePin={(name, pinned) => {
          void togglePin(name, pinned);
        }}
        loadHotkeys={loadHotkeys}
        onToggle={actions.toggleMod}
        onToggleSingle={(name) => {
          void actions.toggleModSingle(name).then(notify);
        }}
        onRefresh={actions.refresh}
        onRevealMod={revealMod}
        onRenameMod={(mod) => {
          setModRenaming(mod);
          setModRenameValue(displayModName(mod.name));
        }}
        onDeleteMod={(mod) => {
          void actions.deleteMod(mod.name).then(notify);
        }}
        onSetAllEnabled={(enabled) => {
          void actions.setFolderEnabled(folder, enabled).then((result) => {
            notify(result);
            // 「全部启用」会去掉角色目录的 DISABLED 前缀，选中项跟随新目录名
            if (result.ok && enabled && folderDisabled) {
              onSelectFolder(stripDisabledPrefix(folder));
            }
          });
        }}
      />

      {dialogs}
    </div>
  );
}
