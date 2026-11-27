import { memo, useMemo } from "react";

import { ModList } from "./ModList";
import { displayModName, characterFolder } from "../lib/modGroup";
import { folderLabel } from "../lib/characters";
import type { BusyAction, ModItem } from "../types";

interface CharactersViewProps {
  mods: ModItem[];
  busy: BusyAction;
  /** 侧栏搜索关键字（过滤 Mod 名） */
  query: string;
  /** 侧栏选中的角色目录（点二级条目选中，不走搜索框） */
  selectedFolder: string | null;
  onToggle: (name: string) => void;
  onRefresh: () => void;
  onOpenFolder: () => void;
}

/** 角色管理：Mod 启停与目录管理 */
export const CharactersView = memo(function CharactersView({
  mods,
  busy,
  query,
  selectedFolder,
  onToggle,
  onRefresh,
  onOpenFolder,
}: CharactersViewProps) {
  const keyword = query.trim().toLowerCase();
  const visible = useMemo(() => {
    let list = mods;
    if (selectedFolder) {
      list = list.filter((mod) => characterFolder(mod.name) === selectedFolder);
    }
    if (keyword) {
      list = list.filter(
        (mod) =>
          mod.name.toLowerCase().includes(keyword) ||
          displayModName(mod.name).toLowerCase().includes(keyword),
      );
    }
    return list;
  }, [mods, selectedFolder, keyword]);

  return (
    <div className="page-wrap page-with-heading">
      <header className="page-heading">
        <div>
          <h1>角色与模型</h1>
        </div>
        <span className="page-heading-meta">{visible.length} / {mods.length} 项</span>
      </header>
      <ModList
        mods={visible}
        title={
          selectedFolder
            ? folderLabel(selectedFolder)
            : query.trim()
              ? "搜索结果"
              : "全部模型"
        }
        total={visible.length}
        busy={busy}
        onToggle={onToggle}
        onRefresh={onRefresh}
        onOpenFolder={onOpenFolder}
      />
    </div>
  );
});
