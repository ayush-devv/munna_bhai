import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Point = { x: number; y: number };
type Box = { x: number; y: number; w: number; h: number };

const MIN_SIZE = 4;

export function RegionCanvas() {
  const start = useRef<Point | null>(null);
  const busy = useRef(false);
  const [box, setBox] = useState<Box | null>(null);

  const reset = () => {
    start.current = null;
    setBox(null);
  };

  const send = useCallback(async (cmd: string, args?: Record<string, unknown>) => {
    if (busy.current) return;
    busy.current = true;
    try {
      await invoke(cmd, args);
    } catch (e) {
      console.error(`${cmd} failed`, e);
    } finally {
      busy.current = false;
      reset();
    }
  }, []);

  const cancel = useCallback(() => void send("region_cancel"), [send]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        cancel();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [cancel]);

  const boxFrom = (e: React.PointerEvent): Box | null => {
    const s = start.current;
    if (!s) return null;
    return {
      x: Math.min(s.x, e.clientX),
      y: Math.min(s.y, e.clientY),
      w: Math.abs(e.clientX - s.x),
      h: Math.abs(e.clientY - s.y),
    };
  };

  const onDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    start.current = { x: e.clientX, y: e.clientY };
    setBox({ x: e.clientX, y: e.clientY, w: 0, h: 0 });
  };

  const onMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const b = boxFrom(e);
    if (b) setBox(b);
  };

  const onUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const b = boxFrom(e);
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    if (!b || b.w < MIN_SIZE || b.h < MIN_SIZE) {
      reset();
      return;
    }
    start.current = null;
    setBox(b);
    void send("region_selected", {
      rect: { x: b.x, y: b.y, width: b.w, height: b.h },
      viewport: { width: window.innerWidth, height: window.innerHeight },
    });
  };

  return (
    <div
      className="overlay"
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={onUp}
      onPointerCancel={reset}
      onContextMenu={(e) => {
        e.preventDefault();
        cancel();
      }}
    >
      {!box && <div className="hint">Drag to select · Esc to cancel</div>}
      {box && (
        <>
          <div
            className="selection"
            style={{ left: box.x, top: box.y, width: box.w, height: box.h }}
          />
          <div
            className="size-label"
            style={{ left: box.x, top: Math.max(0, box.y - 22) }}
          >
            {Math.round(box.w)} × {Math.round(box.h)}
          </div>
        </>
      )}
    </div>
  );
}
