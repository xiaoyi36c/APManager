import { defaultCharacterFolders, findCharacter, parseFolder } from "./characters";

/** 名册顺序：默认角色目录（直接用中文名）按图鉴顺序排在最前 */
const DEFAULT_RANK = new Map<string, number>(
  defaultCharacterFolders().map((folder, index) => [folder, index]),
);

/** 与 3DMigoto 的 exclude_recursive = DISABLED* 一致：前缀不区分大小写、不要求下划线 */
const DISABLED_HEAD = "DISABLED";

export function hasDisabledPrefix(name: string): boolean {
  return (
    name.length >= DISABLED_HEAD.length &&
    name.slice(0, DISABLED_HEAD.length).toLowerCase() === DISABLED_HEAD.toLowerCase()
  );
}

/** 去掉 DISABLED 前缀及其后的一个分隔符（_ / - / 空格） */
export function stripDisabledPrefix(name: string): string {
  if (!hasDisabledPrefix(name)) {
    return name;
  }
  return name.slice(DISABLED_HEAD.length).replace(/^[_\-\s]/, "");
}

/** 磁盘上的文件夹名：只取叶子目录、保留 DISABLED 前缀（副标题用，和参考一致） */
export function modFolderName(name: string): string {
  return name.split(/[\\/]/).pop() ?? name;
}

/** 列表显示用的短名：去掉目录、DISABLED 前缀与扩展名 */
export function displayModName(name: string): string {
  const base = name.split(/[\\/]/).pop() ?? name;
  return stripDisabledPrefix(base).replace(/\.(ini|txt)$/i, "");
}

/** Mod 的角色目录名：相对路径第一段（Mods\<角色名>\<Mod>） */
export function characterFolder(name: string): string | null {
  const parts = name.split(/[\\/]/);
  return parts.length > 1 ? parts[0] : null;
}

/**
 * 目录排序权重：名册角色按图鉴顺序、场景类靠后、其余按字母序。
 * 角色卡片网格与侧栏共用，避免两套排序。
 */
export function folderRank(folder: string): number {
  const plain = stripDisabledPrefix(folder);
  const preset = DEFAULT_RANK.get(plain);
  if (preset !== undefined) {
    return preset;
  }
  const { prefix } = parseFolder(plain);
  if (prefix === "场景") {
    return 800;
  }
  if (prefix) {
    return 810;
  }
  return findCharacter(plain) ? 820 : 900;
}
