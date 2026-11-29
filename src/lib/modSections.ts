import type { ModItem, ModSection } from "../types";
import { officialSectionId } from "./skinCatalog";
import type { OfficialSkin } from "./skinCatalog";

/** 内置分区「原角色」：未归档的 Mod 都属于它 */
export const BASE_SECTION_ID = "base";
export const BASE_SECTION_NAME = "原角色";

export type ModSectionKind = "base" | "official" | "custom";

/** 界面用的分区：在定义上附加当前分区里的 Mod 与计数 */
export interface ModSectionView {
  id: string;
  name: string;
  subtitle: string;
  kind: ModSectionKind;
  mods: ModItem[];
  modCount: number;
  enabledCount: number;
}

/** 某个 Mod 归属的分区 id（没有记录 = 原角色） */
export function sectionIdOf(sectionOf: Record<string, string>, name: string): string {
  const id = sectionOf[name];
  return id && id !== BASE_SECTION_ID ? id : BASE_SECTION_ID;
}

/**
 * 组装分区列表：原角色 → 官方装扮 → 自定义分区（对齐参考项目的顺序）。
 * 指向已删除分区的 Mod 归回原角色，不会因为脏数据消失。
 */
export function buildSections(
  custom: ModSection[],
  mods: ModItem[],
  sectionOf: Record<string, string>,
  official: OfficialSkin[] = [],
): ModSectionView[] {
  const views: ModSectionView[] = [
    {
      id: BASE_SECTION_ID,
      name: BASE_SECTION_NAME,
      subtitle: "Original",
      kind: "base",
      mods: [],
      modCount: 0,
      enabledCount: 0,
    },
    ...official.map((skin) => ({
      id: officialSectionId(skin.id),
      name: skin.name,
      subtitle: "官方装扮",
      kind: "official" as const,
      mods: [],
      modCount: 0,
      enabledCount: 0,
    })),
    ...custom.map((section) => ({
      id: section.id,
      name: section.name,
      subtitle: section.subtitle ?? "",
      kind: "custom" as const,
      mods: [],
      modCount: 0,
      enabledCount: 0,
    })),
  ];

  const byId = new Map(views.map((view) => [view.id, view]));
  const base = views[0];
  for (const mod of mods) {
    const requested = sectionOf[mod.name];
    const target = (requested && byId.get(requested)) || base;
    target.mods.push(mod);
    target.modCount += 1;
    if (mod.enabled) {
      target.enabledCount += 1;
    }
  }
  return views;
}

/** 分区名（找不到时回到「原角色」） */
export function sectionNameOf(sections: ModSectionView[], id: string): string {
  return sections.find((section) => section.id === id)?.name ?? BASE_SECTION_NAME;
}
