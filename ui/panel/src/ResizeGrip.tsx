import { useCallback, useRef } from "react";
import { api } from "./api";

type DragState = {
  startScreenX: number;
  startScreenY: number;
  startW: number;
  startH: number;
};

/** Panel resize without macOS border resize cursors (arrow stays visible). */
export function ResizeGrip() {
  const drag = useRef<DragState | null>(null);

  const onPointerDown = useCallback(async (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const size = await api.getPanelSize();
    drag.current = {
      startScreenX: e.screenX,
      startScreenY: e.screenY,
      startW: size.width,
      startH: size.height,
    };
    void api.showArrowCursor();
  }, []);

  const onPointerMove = useCallback((e: React.PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const d = drag.current;
    const dw = e.screenX - d.startScreenX;
    const dh = e.screenY - d.startScreenY;
    void api.resizePanel(d.startW + dw, d.startH + dh);
    void api.showArrowCursor();
  }, []);

  const endDrag = useCallback((e: React.PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    drag.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    void api.showArrowCursor();
  }, []);

  return (
    <div
      className="resize-grip"
      aria-label="Resize panel"
      onPointerDown={(e) => void onPointerDown(e)}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
    />
  );
}