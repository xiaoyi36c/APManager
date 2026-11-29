/**
 * 蓝色星原：旅谣 官方角色装扮表（皮肤表）。
 *
 * 数据来源（截至 2026-11-29，公测 1.0）：
 * - 官方公众号《公测版本内容一览》与公测公告「角色装扮」栏目：
 *   星临者·绮夜誓仪、涂山小玉·桃兔绮乐、阿比·羽梦颂歌、
 *   源千代·绯夜潜行、夏儿·星夜巡礼（均为 1.0 限时上架）。
 * - 「小小侠客养成记」活动：第 7 天奖励含佩佩专属睡衣装扮（官方未公布正式皮肤名）。
 * - 登录赠送诺诺时附带「一套角色外观」（官方未公布名称）。
 *
 * 角色名与 CHARACTER_ROSTER 的 `cn` 保持一致；`id` 会写进
 * mod_meta.json 的 `sectionOf`（形如 `skin:taotu-qile`），改名时不要动 id。
 */

/** 归一化：去空格与常见标点，用于角色名 / 皮肤名的宽松匹配 */
function normalizeSkinKey(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/[\s\-_:：/\\()（）·[\]【】]/g, "");
}

export interface OfficialSkin {
  /** 稳定 id（写入 sectionOf 的 `skin:<id>`） */
  id: string;
  /** 官方公布的皮肤名 */
  name: string;
  /** 社区/引擎里常见的别名，用于按 Mod 名自动识别 */
  aliases?: string[];
  /** 获取方式备注，仅供维护时查阅 */
  note?: string;
}

export interface SkinCatalogEntry {
  /** 角色中文名 */
  character: string;
  /** 该角色的官方装扮（不含默认服装：默认服装归「原角色」分区） */
  skins: OfficialSkin[];
}

export const OFFICIAL_SKINS: SkinCatalogEntry[] = [
  {
    character: "涂山小玉",
    skins: [
      {
        id: "taotu-qile",
        name: "桃兔绮乐",
        aliases: ["桃兔"],
        note: "1.0 限时角色装扮",
      },
    ],
  },
  {
    character: "源千代",
    skins: [
      {
        id: "feiye-qianxing",
        name: "绯夜潜行",
        note: "1.0 角色装扮（12/17 起上架）",
      },
    ],
  },
  {
    character: "阿比",
    skins: [{ id: "yumeng-songge", name: "羽梦颂歌", note: "1.0 角色装扮" }],
  },
  {
    character: "夏儿",
    skins: [{ id: "xingye-xunli", name: "星夜巡礼", note: "1.0 角色装扮（12/17 起上架）" }],
  },
  {
    character: "星临者（女）",
    skins: [{ id: "qiyeshiyi-f", name: "绮夜誓仪", note: "1.0 星临者装扮" }],
  },
  {
    character: "星临者（男）",
    skins: [{ id: "qiyeshiyi-m", name: "绮夜誓仪", note: "1.0 星临者装扮" }],
  },
  {
    character: "佩佩",
    skins: [
      {
        id: "peipei-shuiyi",
        name: "睡衣",
        aliases: ["睡衣装扮"],
        note: "「小小侠客养成记」第 7 天奖励（官方称佩佩专属睡衣装扮）",
      },
    ],
  },
  {
    character: "诺诺",
    skins: [
      {
        id: "nuonuo-waiguan",
        name: "角色外观",
        note: "登录赠送时附带（官方未公布正式名称）",
      },
    ],
  },
];

/** 分区 id 前缀：`skin:<id>`，与自定义分区的 `custom:<时间戳>` 区分 */
export const OFFICIAL_SECTION_PREFIX = "skin:";

export function officialSectionId(skinId: string): string {
  return `${OFFICIAL_SECTION_PREFIX}${skinId}`;
}

/** 某角色的官方装扮（按角色名 / 别名归一化匹配） */
export function skinsOf(characterName: string): OfficialSkin[] {
  const key = normalizeSkinKey(characterName);
  if (!key) {
    return [];
  }
  const entry = OFFICIAL_SKINS.find((item) => normalizeSkinKey(item.character) === key);
  return entry?.skins ?? [];
}
