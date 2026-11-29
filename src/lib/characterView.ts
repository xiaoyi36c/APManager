import type { ModItem } from "../types";
import {
  characterSearchTerms,
  defaultCharacterFolders,
  findCharacter,
  parseFolder,
} from "./characters";
import { characterFolder, displayModName, folderRank, stripDisabledPrefix } from "./modGroup";

export const CATEGORY_OPTIONS = ["全部", "角色", "场景", "武器", "特效", "其它"] as const;

export type CharacterCategory = (typeof CATEGORY_OPTIONS)[number];
export type CharacterCategoryKey = Exclude<CharacterCategory, "全部">;

export type CharacterSort = "common" | "roster" | "name" | "mods";

export interface CharacterCardData {
  /** Mods 下的一级目录名 */
  folder: string;
  /** 显示名（名册中文名 / 去掉前置分类的目录名） */
  label: string;
  /** 名册英文名，未收录目录为 null */
  en: string | null;
  category: CharacterCategoryKey;
  mods: ModItem[];
  enabled: number;
  totalSize: number;
  /** 名册中的默认角色目录 */
  isDefault: boolean;
  /** 预览图 asset:// 地址（角色目录里没有 preview 图片时为 null） */
  preview: string | null;
}

const DEFAULT_FOLDERS = new Set(defaultCharacterFolders());

function categoryOf(folder: string): CharacterCategoryKey {
  const plain = stripDisabledPrefix(folder);
  const { prefix } = parseFolder(plain);
  if (prefix === "角色" || prefix === "场景" || prefix === "武器" || prefix === "特效") {
    return prefix;
  }
  return findCharacter(plain) ? "角色" : "其它";
}

function makeCard(
  folder: string,
  mods: ModItem[],
  previews: Record<string, string>,
): CharacterCardData {
  const plain = stripDisabledPrefix(folder);
  const { rest } = parseFolder(plain);
  const entry = findCharacter(rest) ?? findCharacter(plain);
  return {
    folder,
    label: entry?.cn ?? rest,
    en: entry?.en ?? null,
    category: categoryOf(folder),
    mods,
    enabled: mods.filter((mod) => mod.enabled).length,
    totalSize: mods.reduce((sum, mod) => sum + mod.size, 0),
    isDefault: DEFAULT_FOLDERS.has(plain),
    preview: previews[folder] ?? previews[plain] ?? null,
  };
}

/**
 * 由 mod 列表 + 磁盘目录生成角色卡片：
 * 默认角色目录常驻（即使为空），用户新建目录照常出现。
 */
export function buildCharacterCards(
  mods: ModItem[],
  folders: string[],
  previews: Record<string, string> = {},
): CharacterCardData[] {
  const buckets = new Map<string, ModItem[]>();

  for (const mod of mods) {
    const folder = characterFolder(mod.name);
    if (folder === null) {
      continue;
    }
    const list = buckets.get(folder);
    if (list) {
      list.push(mod);
    } else {
      buckets.set(folder, [mod]);
    }
  }

  // 默认目录已停用（DISABLED 前缀）时只保留磁盘上的那个，避免同名两张卡
  const disabledDefaults = new Set(
    folders.filter((folder) => stripDisabledPrefix(folder) !== folder).map(stripDisabledPrefix),
  );
  const defaults = defaultCharacterFolders().filter((folder) => !disabledDefaults.has(folder));
  const listed = [...defaults, ...folders.filter((folder) => !DEFAULT_FOLDERS.has(folder))];
  const names = [
    ...listed,
    ...[...buckets.keys()].filter((folder) => !listed.includes(folder)),
  ];

  return names
    .map((folder) => makeCard(folder, buckets.get(folder) ?? [], previews))
    .sort((a, b) => {
      const diff = folderRank(a.folder) - folderRank(b.folder);
      return diff !== 0 ? diff : a.folder.localeCompare(b.folder, "zh-Hans-CN");
    });
}

/** 检索归一化：小写 + 去空格（英文名 / 全拼都按无空格比较） */
function normalize(text: string): string {
  return text.toLowerCase().replace(/\s+/g, "");
}

/** 目录命中：中文名 / 英文名 / 别名 / 拼音 / 首字母 / 目录名 / 内含 Mod 名 */
export function matchesFolder(
  folder: string,
  label: string,
  mods: ModItem[],
  keyword: string,
): boolean {
  const query = normalize(keyword.trim());
  if (!query) {
    return true;
  }

  const plain = stripDisabledPrefix(folder);
  const { rest } = parseFolder(plain);
  const entry = findCharacter(rest) ?? findCharacter(plain);
  const terms = [label, plain, entry?.en ?? ""];
  if (entry) {
    terms.push(...characterSearchTerms(entry));
  }
  if (terms.some((term) => normalize(term).includes(query))) {
    return true;
  }
  return mods.some(
    (mod) =>
      normalize(mod.name).includes(query) || normalize(displayModName(mod.name)).includes(query),
  );
}

/** 卡片命中（供角色页调用） */
export function matchesCharacter(card: CharacterCardData, keyword: string): boolean {
  return matchesFolder(card.folder, card.label, card.mods, keyword);
}

/** 卡片筛选：分类 + 是否只看有 Mod + 关键词 */
export function filterCards(
  cards: CharacterCardData[],
  options: { keyword: string; category: CharacterCategory; onlyWithMods: boolean },
): CharacterCardData[] {
  return cards.filter((card) => {
    if (options.category !== "全部" && card.category !== options.category) {
      return false;
    }
    if (options.onlyWithMods && card.mods.length === 0) {
      return false;
    }
    return matchesCharacter(card, options.keyword);
  });
}

/**
 * 卡片排序：常用（拖拽调整过的顺序，缺省按图鉴顺序）/ 图鉴顺序 / 名称 / Mod 数量。
 * `commonOrder` 是用户拖拽后的目录顺序，不在列表里的目录按原顺序附加在后。
 */
export function sortCards(
  cards: CharacterCardData[],
  sort: CharacterSort,
  commonOrder: string[] = [],
): CharacterCardData[] {
  if (sort === "common") {
    if (commonOrder.length === 0) {
      return cards;
    }
    const rank = new Map(commonOrder.map((folder, index) => [folder, index]));
    return [...cards].sort(
      (a, b) =>
        (rank.get(a.folder) ?? Number.MAX_SAFE_INTEGER) -
          (rank.get(b.folder) ?? Number.MAX_SAFE_INTEGER) ||
        folderRank(a.folder) - folderRank(b.folder),
    );
  }
  if (sort === "name") {
    return [...cards].sort((a, b) => a.label.localeCompare(b.label, "zh-Hans-CN"));
  }
  if (sort === "mods") {
    return [...cards].sort(
      (a, b) =>
        b.mods.length - a.mods.length || a.label.localeCompare(b.label, "zh-Hans-CN"),
    );
  }
  return cards;
}

export type ModSort = "name" | "enabled" | "size" | "time" | "custom";

/** 详情页 Mod 筛选：完整路径或显示名包含关键词 */
export function filterMods(mods: ModItem[], keyword: string): ModItem[] {
  const query = keyword.trim().toLowerCase();
  if (!query) {
    return mods;
  }
  return mods.filter(
    (mod) =>
      mod.name.toLowerCase().includes(query) ||
      displayModName(mod.name).toLowerCase().includes(query),
  );
}

/**
 * 详情页 Mod 排序：置顶始终在前，其余按所选方式。
 * `order` 是「自定义」排序用的 Mod 相对路径列表（mod_meta.json 里的顺序），
 * 不在列表里的 Mod 按名称排在后面。
 */
export function sortMods(
  mods: ModItem[],
  sort: ModSort,
  pinned: string[] = [],
  order: string[] = [],
): ModItem[] {
  const byName = (a: ModItem, b: ModItem) =>
    displayModName(a.name).localeCompare(displayModName(b.name), "zh-Hans-CN");

  const pinnedSet = new Set(pinned);
  const byPin = (a: ModItem, b: ModItem) =>
    Number(pinnedSet.has(b.name)) - Number(pinnedSet.has(a.name));

  if (sort === "custom") {
    const rank = new Map(order.map((name, index) => [name, index]));
    const byOrder = (a: ModItem, b: ModItem) => {
      const ra = rank.get(a.name);
      const rb = rank.get(b.name);
      if (ra !== undefined && rb !== undefined) return ra - rb;
      if (ra !== undefined) return -1;
      if (rb !== undefined) return 1;
      return byName(a, b);
    };
    return [...mods].sort((a, b) => byPin(a, b) || byOrder(a, b));
  }
  if (sort === "enabled") {
    return [...mods].sort(
      (a, b) => byPin(a, b) || Number(b.enabled) - Number(a.enabled) || byName(a, b),
    );
  }
  if (sort === "size") {
    return [...mods].sort((a, b) => byPin(a, b) || b.size - a.size || byName(a, b));
  }
  if (sort === "time") {
    // 新的在前（加入管理器时间 = 文件夹创建/修改时间）
    return [...mods].sort(
      (a, b) =>
        byPin(a, b) ||
        (b.createdAt ?? 0) - (a.createdAt ?? 0) ||
        byName(a, b),
    );
  }
  return [...mods].sort((a, b) => byPin(a, b) || byName(a, b));
}

/** 目录名前缀（与后端 mods.rs 的 FOLDER_PREFIXES 保持一致） */
const FOLDER_PREFIXES = ["角色", "场景", "武器", "特效"];

/** 角色目录不再带「角色_」前缀；用户粘贴旧名字时去掉 */
function stripCharacterPrefix(name: string): string {
  return name.startsWith("角色_") ? name.slice("角色_".length) : name;
}

/** 新建目录名：角色直接用名字，场景 / 武器 / 特效保留分类前缀（与后端一致） */
export function normalizeFolderName(name: string, category: string): string {
  const trimmed = stripCharacterPrefix(name.trim());
  if (category === "场景" || category === "武器" || category === "特效") {
    if (FOLDER_PREFIXES.some((prefix) => trimmed.startsWith(`${prefix}_`))) {
      return trimmed;
    }
    return `${category}_${trimmed}`;
  }
  return trimmed;
}

/** 重命名后的目录名：沿用原目录的非角色前缀（与后端 rename_folder 一致） */
export function renameFolderName(from: string, to: string): string {
  const trimmed = stripCharacterPrefix(to.trim());
  if (FOLDER_PREFIXES.some((prefix) => trimmed.startsWith(`${prefix}_`))) {
    return trimmed;
  }
  const prefix = FOLDER_PREFIXES.find((item) => from.startsWith(`${item}_`));
  return prefix && prefix !== "角色" ? `${prefix}_${trimmed}` : trimmed;
}

/** 详情页副标题：具体角色目录 */
export function folderPathLabel(folder: string): string {
  return `Mods\\${folder}`;
}

/** 卡片印章文字：显示名首字 */
export function cardInitial(card: CharacterCardData): string {
  return card.label.charAt(0) || "?";
}
