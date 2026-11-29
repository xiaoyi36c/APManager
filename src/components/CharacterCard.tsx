import { memo } from "react";
import { Button } from "antd";
import {
  DeleteOutlined,
  EditOutlined,
  FolderOpenOutlined,
} from "@ant-design/icons";

import { cardInitial } from "../lib/characterView";
import type { CharacterCardData } from "../lib/characterView";
import { formatSize } from "../lib/format";
import { Tooltip } from "./SafeTooltip";

interface CharacterCardProps {
  card: CharacterCardData;
  busy: boolean;
  onOpen: (folder: string) => void;
  onRename: (card: CharacterCardData) => void;
  onDelete: (card: CharacterCardData) => void;
  onOpenFolder: (folder: string) => void;
}

/** 角色一览卡片：印章式封面 + 名称/英文名 + Mod 统计 + 悬停操作 */
export const CharacterCard = memo(function CharacterCard({
  card,
  busy,
  onOpen,
  onRename,
  onDelete,
  onOpenFolder,
}: CharacterCardProps) {
  const empty = card.mods.length === 0;
  const subtitle = card.en ?? card.folder;

  return (
    <article
      className={`character-card${empty ? " is-empty" : ""}`}
      data-category={card.category}
    >
      <div
        className="character-card-main"
        role="button"
        tabIndex={0}
        aria-label={`打开 ${card.label}（${card.mods.length} 个 Mod，${card.enabled} 个启用）`}
        onClick={() => onOpen(card.folder)}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            onOpen(card.folder);
          }
        }}
      >
        <div className="character-cover" aria-hidden="true">
          <span className="character-initial">{cardInitial(card)}</span>
          {card.preview && (
            <img
              className="character-cover-image"
              src={card.preview}
              alt=""
              loading="lazy"
            />
          )}
          <span className="character-category">{card.category}</span>
          <span
            className={`character-count${card.enabled > 0 ? " is-on" : ""}`}
            title={`${card.enabled} 个启用 / 共 ${card.mods.length} 个`}
          >
            {card.enabled}/{card.mods.length}
          </span>
        </div>
        <div className="character-card-body">
          <div className="character-name" title={card.label}>
            {card.label}
          </div>
          <div className="character-sub" title={subtitle}>
            {subtitle}
          </div>
          <div className="character-meta">
            <span>{card.mods.length} 个 Mod</span>
            <span>{formatSize(card.totalSize)}</span>
          </div>
        </div>
      </div>

      <div className="character-card-actions">
        <Tooltip title="打开目录" placement="bottom" mouseEnterDelay={0.3}>
          <Button
            type="text"
            size="small"
            icon={<FolderOpenOutlined aria-hidden="true" />}
            aria-label={`打开 ${card.label} 目录`}
            onClick={() => onOpenFolder(card.folder)}
          />
        </Tooltip>
        <Tooltip title="重命名" placement="bottom" mouseEnterDelay={0.3}>
          <Button
            type="text"
            size="small"
            icon={<EditOutlined aria-hidden="true" />}
            aria-label={`重命名 ${card.label}`}
            disabled={busy}
            onClick={() => onRename(card)}
          />
        </Tooltip>
        <Tooltip title="删除" placement="bottom" mouseEnterDelay={0.3}>
          <Button
            type="text"
            size="small"
            danger
            icon={<DeleteOutlined aria-hidden="true" />}
            aria-label={`删除 ${card.label}`}
            disabled={busy}
            onClick={() => onDelete(card)}
          />
        </Tooltip>
      </div>
    </article>
  );
});
