import { useState } from "react";
import type { HistoryItem } from "./api";
import { AnswerView } from "./AnswerView";

function relTime(ts: number): string {
  const diff = Math.max(0, Date.now() / 1000 - ts);
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  return `${Math.floor(diff / 86400)}d ago`;
}

function fbLabel(f: number): string {
  return f > 0 ? "👍" : f < 0 ? "👎" : "";
}

interface Props {
  items: HistoryItem[];
  error: string | null;
}

export function History({ items, error }: Props) {
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState<HistoryItem["id"] | null>(null);
  const sel = items.find((i) => i.id === selected) ?? null;

  return (
    <div className="history">
      <button type="button" className="history-toggle" onClick={() => setOpen((o) => !o)}>
        {open ? "▾" : "▸"} History ({items.length})
      </button>
      {open && (
        <>
          {error && <div className="error-text">{error}</div>}
          <ul className="history-list">
            {items.map((it) => (
              <li key={it.id}>
                <button
                  type="button"
                  className={`history-item${it.id === selected ? " selected" : ""}`}
                  onClick={() => setSelected(it.id === selected ? null : it.id)}
                >
                  <span className="history-title">
                    {it.read_line || it.question || "(no question)"}
                  </span>
                  <span className="history-meta">
                    {it.model} · {relTime(it.ts)} {fbLabel(it.feedback)}
                  </span>
                </button>
              </li>
            ))}
            {items.length === 0 && !error && <li className="muted small">No history yet.</li>}
          </ul>
          {sel && (
            <div className="history-detail">
              {sel.question && <div className="question">{sel.question}</div>}
              <AnswerView text={sel.answer} />
            </div>
          )}
        </>
      )}
    </div>
  );
}
