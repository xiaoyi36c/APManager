/**
 * 蓝色星原：旅谣 角色中英文对照。
 *
 * 中文按 promilia.wiki 角色图鉴（23 位，https://promilia.wiki/hero）；
 * 英文按官网 azurpromilia.manjuu.com 公布名，官网未公布的以内部编号资料补齐。
 * 目录名命中任一写法（不区分大小写）即视为同一角色。
 */
export interface CharacterEntry {
  /** 官网公布英文名（展示用） */
  en: string;
  /** 中文名（promilia.wiki 图鉴名，默认目录名） */
  cn: string;
  /** 常见别名（官网拼写差异 / 全名等），分组匹配时同样命中 */
  aliases?: string[];
}

/** 图鉴顺序：星临者 → 各阵营角色 → 无阵营 */
export const CHARACTER_ROSTER: CharacterEntry[] = [
  { en: "Starborn (Female)", cn: "星临者（女）" },
  { en: "Starborn (Male)", cn: "星临者（男）" },
  { en: "Han Youyou", cn: "寒悠悠" },
  { en: "Luo Qing", cn: "洛卿" },
  { en: "Pengpeng", cn: "芃芃", aliases: ["Peng Peng"] },
  { en: "Peipei", cn: "佩佩" },
  { en: "Tushan Xiaoyu", cn: "涂山小玉" },
  { en: "Lan Xiangzi", cn: "兰香子" },
  { en: "Lily", cn: "莉莉" },
  { en: "Ruby", cn: "红宝石" },
  { en: "Minamoto Chiyo", cn: "源千代", aliases: ["Gen Chiyo"] },
  { en: "Symphoria", cn: "西芙莉雅", aliases: ["Symphoria Tarandelion"] },
  { en: "Metsa", cn: "米砂" },
  { en: "Abby", cn: "阿比", aliases: ["Abyy"] },
  { en: "Terara", cn: "忒拉拉" },
  { en: "Luruka", cn: "璐璐卡" },
  { en: "Mitty", cn: "米蒂" },
  { en: "Kataru", cn: "卡塔露" },
  { en: "Morwyn", cn: "末音", aliases: ["Morwyn Halkon"] },
  { en: "Shalle", cn: "夏儿", aliases: ["Shalle Ensys"] },
  { en: "Faridah", cn: "法兰塔" },
  { en: "Cathbelle", cn: "姬瑟贝露" },
  { en: "Anais", cn: "艾妮丝", aliases: ["Agnes"] },
  { en: "Maple", cn: "枫糖" },
  { en: "Nono", cn: "诺诺" },
];

const LOOKUP = new Map<string, CharacterEntry>();
for (const character of CHARACTER_ROSTER) {
  LOOKUP.set(character.cn.toLowerCase(), character);
  LOOKUP.set(character.en.toLowerCase(), character);
  for (const alias of character.aliases ?? []) {
    LOOKUP.set(alias.toLowerCase(), character);
  }
}

/** 目录名 / 文本名对应哪位角色（不区分大小写），未知返回 null */
export function findCharacter(name: string): CharacterEntry | null {
  return LOOKUP.get(name.trim().toLowerCase()) ?? null;
}

/** 目录前置分类名（默认目录结构 Mods\<前置>_<主体>\） */
export const FOLDER_PREFIXES = ["角色", "场景", "武器", "特效"] as const;

/** 默认角色目录名：角色_<中文名>（准备 Mods 时由后端自动创建） */
export function defaultCharacterFolders(): string[] {
  return CHARACTER_ROSTER.map((character) => `角色_${character.cn}`);
}

/** 解析目录名：返回 (前置, 主体)；无前置时前置为空串 */
export function parseFolder(folder: string): { prefix: string; rest: string } {
  for (const prefix of FOLDER_PREFIXES) {
    if (folder.startsWith(`${prefix}_`)) {
      return { prefix, rest: folder.slice(prefix.length + 1) };
    }
  }
  return { prefix: "", rest: folder };
}

/** 目录的分组标题：命中名册显示「角色_中文名（英文名）」，其余原样 */
export function folderLabel(folder: string): string {
  const { rest } = parseFolder(folder);
  const character = findCharacter(rest) ?? findCharacter(folder);
  if (!character) {
    return folder;
  }
  const prefix = folder.startsWith("角色_") ? "角色_" : "";
  return `${prefix}${character.cn}（${character.en}）`;
}
