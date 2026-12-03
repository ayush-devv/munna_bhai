import type { Status } from "./api";

interface Props {
  status: Status;
  model: string;
  cached: boolean;
  ttftMs: number | null;
  totalMs: number | null;
  onCancel: () => void;
}

export function StatusBar({ status, model, cached, ttftMs, totalMs, onCancel }: Props) {
  return (
    <div className="status-bar">
      <span className={`status-dot status-${status.toLowerCase()}`} />
      <span className="status-text">{status}</span>
      {model && <span className="badge">{model}</span>}
      {cached && <span className="badge badge-cached">cached</span>}
      {ttftMs != null && <span className="badge">ttft {Math.round(ttftMs)} ms</span>}
      {totalMs != null && <span className="badge">total {Math.round(totalMs)} ms</span>}
      <span className="spacer" />
      {status !== "Idle" && (
        <button type="button" className="btn-small btn-danger" onClick={onCancel}>
          Cancel
        </button>
      )}
    </div>
  );
}
