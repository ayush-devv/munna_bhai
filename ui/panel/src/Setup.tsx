import { useState } from "react";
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

export function PermissionCard({ onChanged }: { onChanged: () => void }) {
  const [msg, setMsg] = useState<string | null>(null);

  const request = async () => {
    try {
      const granted = await api.requestPermission();
      setMsg(granted ? "Access granted." : "Access not granted yet.");
      onChanged();
    } catch (e) {
      setMsg(errMsg(e));
    }
  };
  const open = async () => {
    try {
      await api.openPermissionSettings();
    } catch (e) {
      setMsg(errMsg(e));
    }
  };

  return (
    <div className="card">
      <div className="card-title">Screen Recording permission needed</div>
      <div className="row">
        <button type="button" className="btn" onClick={() => void request()}>
          Request access
        </button>
        <button type="button" className="btn btn-secondary" onClick={() => void open()}>
          Open Settings
        </button>
      </div>
      <div className="muted small">macOS may require restarting the app after granting.</div>
      {msg && <div className="small">{msg}</div>}
    </div>
  );
}
