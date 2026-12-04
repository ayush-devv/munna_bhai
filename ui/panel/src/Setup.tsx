import { useEffect, useState } from "react";
import { api, errMsg } from "./api";

export function ApiKeyForm({ onSaved }: { onSaved: () => void }) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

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

  const request = async () => {
    try {
      const granted = await api.requestPermission();
      setMsg(
        granted
          ? "Access granted — if capture still fails, quit the app fully and start again."
          : "Not granted yet — use Open Settings, enable the toggle, then quit and restart the app.",
      );
      onChanged();
    } catch (e) {
      setMsg(errMsg(e));
    }
  };
  const open = async () => {
    try {
      await api.openPermissionSettings();
      setMsg("Enable Screen Assistant in the list, then quit this app and run ./scripts/dev.sh again.");
    } catch (e) {
      setMsg(errMsg(e));
    }
  };

  const appLabel = identity?.includes(".app/")
    ? "Screen Assistant"
    : identity?.split("/").pop() ?? "Screen Assistant";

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
      </div>
      <div className="muted small">
        macOS usually needs a full quit after you toggle permission (not just closing the panel). Prefer{" "}
        <code>./scripts/dev.sh</code> so the app runs as Screen Assistant.app.
      </div>
      {msg && <div className="small">{msg}</div>}
    </div>
  );
}
