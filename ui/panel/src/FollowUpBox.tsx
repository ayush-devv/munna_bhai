import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errMsg } from "./api";
import { useKeepArrowCursor } from "./useKeepArrowCursor";

export function FollowUpBox() {
  const inputRef = useRef<HTMLInputElement>(null);
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const arrow = useKeepArrowCursor();

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen("focus-followup", () => {
      const el = inputRef.current;
      if (!el) return;
      el.focus();
      void api.showArrowCursor();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, []);

  const send = async () => {
    const t = text.trim();
    if (!t || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.askFollowup(t);
      setText("");
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="followup">
      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault();
          void send();
        }}
      >
        <input
          ref={inputRef}
          type="text"
          placeholder="Ask a follow-up… (⌥F focus, ⌥K/⌥J scroll)"
          value={text}
          onChange={(e) => setText(e.target.value)}
          onFocus={arrow.onFocus}
          onBlur={arrow.onBlur}
          onKeyDown={arrow.nudge}
          onInput={arrow.nudge}
          onMouseMove={arrow.nudge}
        />
        <button type="submit" className="btn" disabled={busy || !text.trim()}>
          Ask
        </button>
      </form>
      {error && <div className="error-text">{error}</div>}
    </div>
  );
}
