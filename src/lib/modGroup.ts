import type { ModItem } from "../types";
import {
  defaultCharacterFolders,
  findCharacter,
  folderLabel,
  parseFolder,
} from "./characters";

/** 散装 mod 的关键词分组（未按角色目录整理时兜底） */
export interface ModCategory {
  id: string;
  label: string;
  keywords: string[];
}

/** 根目录散文件的分组：场景 → 武器 → 特效 → 其它 */
const FALLBACK_CATEGORIES: ModCategory[] = [
  {
    id: "scene",
    label: "场景",
    keywords: [
      "场景",
      "地图",
      "环境",
      "建筑",
      "山水",
      "城镇",
      "地形",
      "scene",
      "map",
      "env",
      "stage",
      "world",
    ],
  },
  {
    id: "weapon",
    label: "武器",
    keywords: ["武器", "剑", "刀", "枪", "弓", "weapon", "sword", "blade", "bow"],
  },
  {
    id: "effect",
    label: "特效",
    keywords: ["特效", "光效", "effect", "fx", "vfx", "shader"],
  },
];

const OTHER_CATEGORY: ModCategory = { id: "other", label: "其它", keywords: [] };

/** 名册顺序：默认角色目录（角色_<中文名>）按图鉴顺序排在最前 */
const DEFAULT_RANK = new Map<string, number>(
  defaultCharacterFolders().map((folder, index) => [folder, index]),
);

export interface ModGroup {
  id: string;
  label: string;
  mods: ModItem[];
}

/** 侧栏显示用的短名：去掉目录、DISABLED_ 前缀与扩展名 */
export function displayModName(name: string): string {
  const base = name.split(/[\\/]/).pop() ?? name;
  return base.replace(/^DISABLED_/i, "").replace(/\.(ini|txt)$/i, "");
}

/** mod 的角色目录名：相对路径第一段（Mods\<角色名>\xxx.ini）；根目录散文件返回 null */
export function characterFolder(name: string): string | null {
  const parts = name.split(/[\\/]/);
  return parts.length > 1 ? parts[0] : null;
}

/** 角色目录的分组标题：命中名册显示「中文名（英文名）」，其余原样 */
function groupLabel(folder: string): string {
  return folderLabel(folder);
}

function matchCategory(name: string): string {
  const lower = name.toLowerCase();
  for (const category of FALLBACK_CATEGORIES) {
    if (category.keywords.some((keyword) => lower.includes(keyword.toLowerCase()))) {
      return category.id;
    }
  }
  return OTHER_CATEGORY.id;
}

/**
 * 按角色目录分组（Mods\<角色名>\…，名册角色按图鉴顺序、未知目录排后按字母序）；
 * 根目录散文件退回关键词分组（场景 / 武器 / 特效 / 其它）。空分组会被丢掉。
 */
export function groupMods(mods: ModItem[]): ModGroup[] {
  const characterBuckets = new Map<string, ModItem[]>();
  const fallbackBuckets = new Map<string, ModItem[]>();

  for (const mod of mods) {
    const folder = characterFolder(mod.name);
    if (folder) {
      const list = characterBuckets.get(folder);
      if (list) {
        list.push(mod);
      } else {
        characterBuckets.set(folder, [mod]);
      }
    } else {
      const id = matchCategory(`${mod.name} ${displayModName(mod.name)}`);
      const list = fallbackBuckets.get(id);
      if (list) {
        list.push(mod);
      } else {
        fallbackBuckets.set(id, [mod]);
      }
    }
  }

  const rank = (folder: string): number => {
    const preset = DEFAULT_RANK.get(folder);
    if (preset !== undefined) {
      return preset;
    }
    const { prefix } = parseFolder(folder);
    if (prefix === "场景") {
      return 800;
    }
    if (prefix) {
      return 810;
    }
    return findCharacter(folder) ? 820 : 900;
  };
  const characterIds = [...characterBuckets.keys()].sort((a, b) => {
    const diff = rank(a) - rank(b);
    return diff !== 0 ? diff : a.localeCompare(b, "zh-Hans-CN");
  });

  const groups: ModGroup[] = characterIds.map((folder) => ({
    id: folder,
    label: groupLabel(folder),
    mods: characterBuckets.get(folder) ?? [],
  }));

  for (const category of [...FALLBACK_CATEGORIES, OTHER_CATEGORY]) {
    const list = fallbackBuckets.get(category.id);
    if (list?.length) {
      groups.push({ id: category.id, label: category.label, mods: list });
    }
  }
  return groups;
}
