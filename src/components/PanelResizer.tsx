import { useCallback, useRef, useState } from "react";

interface PanelResizerProps {
  /** 当前面板宽度 */
  width: number;
  minWidth?: number;
  maxWidth?: number;
  onWidthChange: (width: number) => void;
}

/** 中间栏与内容栏之间的拖拽分界线：按住左右拖动调整面板宽度 */
export function PanelResizer({
  width,
  minWidth = 200,
  maxWidth = 400,
  onWidthChange,
}: PanelResizerProps) {
  const [dragging, setDragging] = useState(false);
  const drag = useRef({ startX: 0, startW: 0 });

  const onMouseDown = useCallback(
    (event: React.MouseEvent) => {
      event.preventDefault();
      drag.current = { startX: event.clientX, startW: width };
      setDragging(true);
      document.body.classList.add("panel-resizing");

      const onMove = (ev: MouseEvent) => {
        const next = Math.min(
          maxWidth,
          Math.max(minWidth, drag.current.startW + ev.clientX - drag.current.startX),
        );
        onWidthChange(next);
      };
      const onUp = () => {
        setDragging(false);
        document.body.classList.remove("panel-resizing");
        window.removeEventListener("mousemove", onMove);
        window.removeEventListener("mouseup", onUp);
      };
      window.addEventListener("mousemove", onMove);
      window.addEventListener("mouseup", onUp);
    },
    [width, minWidth, maxWidth, onWidthChange],
  );

  const onKeyDown = useCallback(
    (event: React.KeyboardEvent) => {
      let next: number | null = null;
      if (event.key === "ArrowLeft") next = Math.max(minWidth, width - 12);
      if (event.key === "ArrowRight") next = Math.min(maxWidth, width + 12);
      if (event.key === "Home") next = minWidth;
      if (event.key === "End") next = maxWidth;
      if (next !== null) {
        event.preventDefault();
        onWidthChange(next);
      }
    },
    [width, minWidth, maxWidth, onWidthChange],
  );

  return (
    <div
      className={`panel-resizer${dragging ? " active" : ""}`}
      onMouseDown={onMouseDown}
      onKeyDown={onKeyDown}
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label="调整导航面板宽度"
      aria-valuemin={minWidth}
      aria-valuemax={maxWidth}
      aria-valuenow={width}
      aria-valuetext={`${width} 像素`}
      title="拖动或使用左右方向键调整面板宽度"
    />
  );
}
