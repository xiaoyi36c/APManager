import { useRef, useState } from "react";
import { Input, Modal } from "antd";
import { PlusOutlined } from "@ant-design/icons";

import type { ModSectionView } from "../lib/modSections";

interface ModSectionRailProps {
  /** 角色显示名，仅用于无障碍标签 */
  characterName: string;
  /** 原角色 + 自定义分区（带 Mod 计数） */
  sections: ModSectionView[];
  activeId: string;
  busy: boolean;
  onSelect: (id: string) => void;
  /** 返回 null 表示创建成功，否则是要显示的错误文案 */
  onCreate: (name: string, subtitle: string) => Promise<string | null>;
  /** 删除确认交给角色页（用 antd modal.confirm） */
  onDelete: (section: ModSectionView) => void;
}

/**
 * 外观分区导航（参考项目 AppearanceSectionNavigator）：
 * 分区只是筛选条件，切换不会启停 Mod，也不会移动文件。
 */
export function ModSectionRail({
  characterName,
  sections,
  activeId,
  busy,
  onSelect,
  onCreate,
  onDelete,
}: ModSectionRailProps) {
  const trackRef = useRef<HTMLDivElement>(null);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [subtitle, setSubtitle] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  const otherEnabled = sections.filter(
    (section) => section.id !== activeId && section.enabledCount > 0,
  );
  const otherEnabledCount = otherEnabled.reduce((sum, section) => sum + section.enabledCount, 0);
  const officialCount = sections.filter((section) => section.kind === "official").length;

  const openCreate = () => {
    setName("");
    setSubtitle("");
    setError("");
    setCreating(true);
  };

  const submitCreate = async () => {
    if (!name.trim()) {
      setError("请输入分区名称。");
      return;
    }
    setSaving(true);
    const failure = await onCreate(name, subtitle);
    setSaving(false);
    if (failure) {
      setError(failure);
      return;
    }
    setCreating(false);
  };

  const move = (index: number, step: -1 | 1) => {
    const next = (index + step + sections.length) % sections.length;
    tabRefs.current[next]?.focus();
    onSelect(sections[next].id);
    trackRef.current
      ?.querySelector<HTMLElement>(`[data-section-tab="${CSS.escape(sections[next].id)}"]`)
      ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  };

  return (
    <section className="mod-section-rail" aria-label={`${characterName} 的外观分区`}>
      <div className="mod-section-summary">
        <span className="mod-section-summary-title">外观分区</span>
        <span className="mod-section-summary-meta">
          {officialCount} 款官方皮肤 · {sections.length} 个分区
        </span>
        <span className="mod-section-summary-note">切换只筛选，不会自动启停</span>
      </div>

      <div className="mod-section-body">
        <div ref={trackRef} className="mod-section-track" role="tablist" aria-label="选择外观分区">
          {sections.map((section, index) => {
            const active = section.id === activeId;
            return (
              <div key={section.id} className={`mod-section-tab-wrap${active ? " is-active" : ""}`}>
                <button
                  ref={(node) => {
                    tabRefs.current[index] = node;
                  }}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  tabIndex={active ? 0 : -1}
                  data-section-tab={section.id}
                  className={`mod-section-tab${active ? " is-active" : ""}`}
                  data-kind={section.kind}
                  title={`${section.name}，${section.enabledCount} 个启用，共 ${section.modCount} 个 Mod`}
                  onClick={() => onSelect(section.id)}
                  onKeyDown={(event) => {
                    if (event.key === "ArrowRight") {
                      event.preventDefault();
                      move(index, 1);
                    } else if (event.key === "ArrowLeft") {
                      event.preventDefault();
                      move(index, -1);
                    }
                  }}
                >
                  <span className="mod-section-tab-name">
                    <span className="mod-section-tab-text">{section.name}</span>
                    {section.kind === "official" && (
                      <span className="mod-section-tab-badge">官方</span>
                    )}
                  </span>
                  <span className="mod-section-tab-meta">
                    <b className={section.enabledCount > 0 ? "is-on" : ""}>
                      {section.enabledCount} 启用
                    </b>
                    <span>{section.modCount} Mod</span>
                  </span>
                </button>
                {section.kind === "custom" && (
                  <button
                    type="button"
                    className="mod-section-manage"
                    aria-label={`管理分区 ${section.name}`}
                    title="删除这个分区"
                    onClick={() => onDelete(section)}
                  >
                    ⋯
                  </button>
                )}
              </div>
            );
          })}
        </div>

        <button
          type="button"
          className="mod-section-add"
          aria-label="新建自定义分区"
          disabled={busy}
          onClick={openCreate}
        >
          <PlusOutlined aria-hidden="true" />
          <span>新增分区</span>
        </button>
      </div>

      {otherEnabledCount > 0 && (
        <div className="mod-section-notice" role="status">
          <span className="mod-section-notice-text">
            其他分区仍有 <strong>{otherEnabledCount}</strong> 个 Mod 启用（
            {otherEnabled.map((section) => section.name).join("、")}）
          </span>
          <button type="button" onClick={() => onSelect(otherEnabled[0].id)}>
            查看
          </button>
        </div>
      )}

      <Modal
        open={creating}
        title="新建外观分区"
        okText="创建分区"
        cancelText="取消"
        confirmLoading={saving}
        okButtonProps={{ disabled: !name.trim() }}
        onOk={() => void submitCreate()}
        onCancel={() => setCreating(false)}
        destroyOnHidden
      >
        <div className="character-form">
          <Input
            autoFocus
            value={name}
            maxLength={60}
            placeholder="分区名称，例如：婚纱"
            aria-label="分区名称"
            onChange={(event) => {
              setName(event.target.value);
              setError("");
            }}
            onPressEnter={() => void submitCreate()}
          />
          <Input
            value={subtitle}
            maxLength={60}
            placeholder="副标题 / 英文名（可选）"
            aria-label="分区副标题"
            onChange={(event) => setSubtitle(event.target.value)}
            onPressEnter={() => void submitCreate()}
          />
          <p className="mod-section-hint">
            分区只负责整理与筛选，切换分区不会改变任何 Mod 的启用状态。
          </p>
          {error && (
            <span className="mod-section-error" role="alert">
              {error}
            </span>
          )}
        </div>
      </Modal>
    </section>
  );
}
