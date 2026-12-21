import { useEffect, useState, useCallback } from "react";
import { api } from "./api";

/** macOS WebKit hides the mouse on focused inputs with `cursor: default` — keep the arrow visible. */
export function useKeepArrowCursor() {
  const [focused, setFocused] = useState(false);

  useEffect(() => {
    if (!focused) return;
    void api.showArrowCursor();
    const interval = window.setInterval(() => void api.showArrowCursor(), 16);
    return () => window.clearInterval(interval);
  }, [focused]);

  const onFocus = useCallback(() => setFocused(true), []);
  const onBlur = useCallback(() => setFocused(false), []);

  const nudge = useCallback(() => {
    if (focused) void api.showArrowCursor();
  }, [focused]);

  return { onFocus, onBlur, nudge };
}