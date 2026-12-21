import { useEffect, useState } from "react";
import { api, errMsg } from "./api";
import { useKeepArrowCursor } from "./useKeepArrowCursor";

export function ApiKeyForm({ onSaved }: { onSaved: () => void }) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const arrow = useKeepArrowCursor();

  const clearClaude = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.clearApiKey();
      setKey("");
      onSaved();
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    const trimmed = key.trim();
    if (!trimmed) return;
    setBusy(true);
    setError(null);
    try {
      await api.setApiKey(trimmed);
      setKey("");
      onSaved();
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="card">
      <div className="card-title">LLM: Claude Code (local) or API key</div>
      <p className="muted small">
        Leave the key empty to use your local Claude Code login (
        <code>claude</code> installed and logged in). Only paste a real Anthropic API key (
        <code>sk-ant-…</code>), not a Claude Code token.
      </p>
      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <input
          type="password"
          placeholder="sk-ant-…"
          value={key}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => setKey(e.target.value)}
          onFocus={arrow.onFocus}
          onBlur={arrow.onBlur}
          onKeyDown={arrow.nudge}
          onInput={arrow.nudge}
        />
        <button type="submit" className="btn" disabled={busy || !key.trim()}>
          {busy ? "Saving…" : "Save API key"}
        </button>
        <button
          type="button"
          className="btn btn-secondary"
          disabled={busy}
          onClick={() => void clearClaude()}
        >
          Use Claude Code
        </button>
      </form>
      {error && <div className="error-text">{error}</div>}
    </div>
  );
}

export function PermissionCard({
  onChanged,
  identity,
}: {
  onChanged: () => void;
  identity?: string | null;
}) {
  const [msg, setMsg] = useState<string | null>(null);

  useEffect(() => {
    const t = window.setInterval(() => onChanged(), 2000);
    return () => window.clearInterval(t);
  }, [onChanged]);

  const relaunch = async () => {
    try {
      await api.relaunchApp();
    } catch (e) {
      setMsg(errMsg(e));
    }
  };
  const request = async () => {
    try {
      const granted = await api.requestPermission();
      setMsg(
        granted
          ? "Access granted — use Restart app below (macOS applies Screen Recording only after a full quit)."
          : "If no system dialog appeared, open Settings, enable Navigate, then use Restart app.",
      );
      onChanged();
      if (granted) {
        window.setTimeout(() => void relaunch(), 800);
      }
    } catch (e) {
      setMsg(errMsg(e));
    }
  };
  const open = async () => {
    try {
      await api.openPermissionSettings();
      setMsg(
        "Turn ON only Navigate under /Applications/Navigate.app. Then click Restart app (closing the panel is not enough).",
      );
    } catch (e) {
      setMsg(errMsg(e));
    }
  };

  const appLabel = identity?.includes(".app/")
    ? "Navigate"
    : identity?.split("/").pop() ?? "Navigate";

  return (
    <div className="card">
      <div className="card-title">Screen Recording permission needed</div>
      <div className="muted small">
        System Settings → Privacy &amp; Security → Screen Recording → enable <strong>{appLabel}</strong>.
      </div>
      {identity && (
        <div className="muted small mono" style={{ wordBreak: "break-all" }}>
          Running as: {identity}
        </div>
      )}
      <div className="row">
        <button type="button" className="btn" onClick={() => void request()}>
          Request access
        </button>
        <button type="button" className="btn btn-secondary" onClick={() => void open()}>
          Open Settings
        </button>
        <button type="button" className="btn btn-secondary" onClick={() => void relaunch()}>
          Restart app
        </button>
      </div>
      <div className="muted small">
        macOS applies Screen Recording only after a <strong>full quit</strong>, not hiding the panel. If the toggle is
        already ON but capture still fails, turn it OFF and ON again, then Restart app. Reinstalling the app also
        requires granting permission again.
      </div>
      {msg && <div className="small">{msg}</div>}
    </div>
  );
}
