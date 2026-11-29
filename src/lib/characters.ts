/**
 * 蓝色星原：旅谣 角色中英文对照。
 *
 * 中文按 promilia.wiki 角色图鉴（https://promilia.wiki/hero）；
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
  /** 全拼（无声调、无空格），用于角色检索 */
  pinyin?: string;
  /** 拼音首字母，用于「hyy」这类快搜 */
  initials?: string;
}

/**
 * 图鉴顺序：星临者 → 各阵营角色 → 无阵营
 *
 * 新增官方角色时必须同时补 `pinyin` / `initials`，否则只能按中英文命中。
 */
export const CHARACTER_ROSTER: CharacterEntry[] = [
  { en: "Starborn (Female)", cn: "星临者（女）", pinyin: "xinglinzhenv", initials: "xlz" },
  { en: "Starborn (Male)", cn: "星临者（男）", pinyin: "xinglinzhenan", initials: "xlz" },
  { en: "Han Youyou", cn: "寒悠悠", pinyin: "hanyouyou", initials: "hyy" },
  { en: "Luo Qing", cn: "洛卿", pinyin: "luoqing", initials: "lq" },
  { en: "Pengpeng", cn: "芃芃", aliases: ["Peng Peng"], pinyin: "pengpeng", initials: "pp" },
  { en: "Peipei", cn: "佩佩", pinyin: "peipei", initials: "pp" },
  { en: "Tushan Xiaoyu", cn: "涂山小玉", pinyin: "tushanxiaoyu", initials: "tsxy" },
  { en: "Lan Xiangzi", cn: "兰香子", pinyin: "lanxiangzi", initials: "lxz" },
  { en: "Lily", cn: "莉莉", pinyin: "lili", initials: "ll" },
  { en: "Ruby", cn: "红宝石", pinyin: "hongbaoshi", initials: "hbs" },
  { en: "Minamoto Chiyo", cn: "源千代", aliases: ["Gen Chiyo"], pinyin: "yuanqiandai", initials: "yqd" },
  { en: "Symphoria", cn: "西芙莉雅", aliases: ["Symphoria Tarandelion"], pinyin: "xifuliya", initials: "xfly" },
  { en: "Metsa", cn: "米砂", pinyin: "misha", initials: "ms" },
  { en: "Abby", cn: "阿比", aliases: ["Abyy"], pinyin: "abi", initials: "ab" },
  { en: "Terara", cn: "忒拉拉", pinyin: "telala", initials: "tll" },
  { en: "Luruka", cn: "璐璐卡", pinyin: "luluka", initials: "llk" },
  { en: "Mitty", cn: "米蒂", pinyin: "midi", initials: "md" },
  { en: "Kataru", cn: "卡塔露", pinyin: "katalu", initials: "ktl" },
  { en: "Morwyn", cn: "末音", aliases: ["Morwyn Halkon"], pinyin: "moyin", initials: "my" },
  { en: "Shalle", cn: "夏儿", aliases: ["Shalle Ensys"], pinyin: "xiaer", initials: "xe" },
  { en: "Faridah", cn: "法兰塔", pinyin: "falanta", initials: "flt" },
  { en: "Cathbelle", cn: "姬瑟贝露", pinyin: "jisebeilu", initials: "jsbl" },
  { en: "Anais", cn: "艾妮丝", aliases: ["Agnes"], pinyin: "ainisi", initials: "ans" },
  { en: "Maple", cn: "枫糖", pinyin: "fengtang", initials: "ft" },
  { en: "Nono", cn: "诺诺", pinyin: "nuonuo", initials: "nn" },
  { en: "Lumi", cn: "露米", pinyin: "lumi", initials: "lm" },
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

/** 默认角色目录名：直接用中文名（不再加「角色_」前缀） */
export function defaultCharacterFolders(): string[] {
  return CHARACTER_ROSTER.map((character) => character.cn);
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

/** 目录的显示名：只显示中文名（当前不支持多语言），未收录目录原样返回 */
export function folderLabel(folder: string): string {
  const { rest } = parseFolder(folder);
  const character = findCharacter(rest) ?? findCharacter(folder);
  return character ? character.cn : rest;
}

/** 角色检索词：中文名、英文名、别名、拼音、首字母（统一小写） */
export function characterSearchTerms(character: CharacterEntry): string[] {
  const terms: string[] = [character.cn, character.en, ...(character.aliases ?? [])];
  if (character.pinyin) {
    terms.push(character.pinyin);
  }
  if (character.initials) {
    terms.push(character.initials);
  }
  return terms.map((term) => term.toLowerCase());
}
