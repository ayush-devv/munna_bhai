import { useCallback, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Point = { x: number; y: number };

export function RegionCanvas() {
  const start = useRef<Point | null>(null);
  const [box, setBox] = useState<{
    x: number;
    y: number;
    w: number;
    h: number;
  } | null>(null);

  const onDown = (e: React.PointerEvent) => {
    start.current = { x: e.clientX, y: e.clientY };
    setBox({ x: e.clientX, y: e.clientY, w: 0, h: 0 });
  };

  const onMove = (e: React.PointerEvent) => {
    if (!start.current) return;
    const x0 = start.current.x;
    const y0 = start.current.y;
    setBox({
      x: Math.min(x0, e.clientX),
      y: Math.min(y0, e.clientY),
      w: Math.abs(e.clientX - x0),
      h: Math.abs(e.clientY - y0),
    });
  };

  const confirm = useCallback(async () => {
    if (!box || box.w < 4 || box.h < 4) return;
    await invoke("region_selected", {
      display: 0,
      rect: { x: box.x, y: box.y, width: box.w, height: box.h },
    });
  }, [box]);

  return (
    <div
      style={{
        position: "fixed",
        inset: 0,
        cursor: "crosshair",
        background: "rgba(0,0,0,0.35)",
      }}
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={() => void confirm()}
    >
      {box && (
        <div
          style={{
            position: "fixed",
            left: box.x,
            top: box.y,
            width: box.w,
            height: box.h,
            border: "2px solid #3b6cff",
            background: "rgba(59,108,255,0.15)",
            pointerEvents: "none",
          }}
        />
      )}
    </div>
  );
}