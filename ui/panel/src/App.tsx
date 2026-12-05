import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  errMsg,
  subscribe,
  type AnswerErrorEvent,
  type AppStatus,
  type DevMode,
  type HistoryItem,
  type RequestKind,
  type Status,
} from "./api";
import { StatusBar } from "./StatusBar";
import { AnswerView } from "./AnswerView";
import { FollowUpBox } from "./FollowUpBox";
import { ApiKeyForm, PermissionCard } from "./Setup";
import { History } from "./History";

const HISTORY_LIMIT = 20;

type FeedbackState = "none" | "up" | "down";

export default function App() {
  const [appStatus, setAppStatus] = useState<AppStatus | null>(null);
  const [appStatusError, setAppStatusError] = useState<string | null>(null);

  const [status, setStatus] = useState<Status>("Idle");
  const activeReqId = useRef<string | null>(null);
  const [reqId, setReqId] = useState<string | null>(null);
  const [kind, setKind] = useState<RequestKind | null>(null);
  const [question, setQuestion] = useState<string | null>(null);
  const [answer, setAnswer] = useState("");
  const [model, setModel] = useState("");
  const [cached, setCached] = useState(false);
  const [ttftMs, setTtftMs] = useState<number | null>(null);
  const [totalMs, setTotalMs] = useState<number | null>(null);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<AnswerErrorEvent | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<FeedbackState>("none");
  const [actionError, setActionError] = useState<string | null>(null);

  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [historyError, setHistoryError] = useState<string | null>(null);

  const refreshStatus = useCallback(async () => {
    try {
      setAppStatus(await api.getAppStatus());
      setAppStatusError(null);
    } catch (e) {
      setAppStatusError(errMsg(e));
    }
  }, []);

  const togglePanelLock = useCallback(async () => {
    try {
      const locked = await api.togglePanelLock();
      setAppStatus((s) => (s ? { ...s, panel_locked: locked } : s));
      setAppStatusError(null);
    } catch (e) {
      setActionError(errMsg(e));
    }
  }, []);


  const refreshHistory = useCallback(async () => {
    try {
      setHistory(await api.getHistory(HISTORY_LIMIT));
      setHistoryError(null);
    } catch (e) {
      setHistoryError(errMsg(e));
    }
  }, []);

  // App status on mount + whenever the window regains focus.
  useEffect(() => {
    void refreshStatus();
    void refreshHistory();
    const onFocus = () => void refreshStatus();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refreshStatus, refreshHistory]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<{ locked: boolean }>("panel-lock-changed", () => {
      void refreshStatus();
    }).then((fn) => {
      unlisten = fn;
    });
    const poll = window.setInterval(() => void refreshStatus(), 3000);
    return () => {
      unlisten?.();
      window.clearInterval(poll);
    };
  }, [refreshStatus]);


  // Backend events. Only request:start adopts a new active req_id.
  useEffect(() => {
    const isActive = (id: string) => id === activeReqId.current;
    return subscribe({
      status: (p) => {
        const s = typeof p === "string" ? (p as Status) : p.status;
        if (s) setStatus(s);
      },
      "request:start": (p) => {
        activeReqId.current = p.req_id;
        setReqId(p.req_id);
        setKind(p.kind);
        setQuestion(p.question ?? null);
        setAnswer("");
        setModel("");
        setCached(false);
        setTtftMs(null);
        setTotalMs(null);
        setDone(false);
        setError(null);
        setNotice(null);
        setFeedback("none");
        setActionError(null);
      },
      "answer:start": (p) => {
        if (!isActive(p.req_id)) return;
        setModel(p.model);
        setCached(p.cached);
      },
      "answer:delta": (p) => {
        if (!isActive(p.req_id)) return;
        setAnswer((prev) => prev + p.text);
      },
      "answer:done": (p) => {
        if (!isActive(p.req_id)) return;
        setDone(true);
        setTtftMs(p.ttft_ms ?? null);
        setTotalMs(p.total_ms ?? null);
        if (p.cached) setCached(true);
        void refreshHistory();
      },
      "answer:error": (p) => {
        if (!isActive(p.req_id)) return;
        setError(p);
        if (p.kind === "permission" || p.kind === "config" || p.kind === "auth") {
          void refreshStatus();
        }
      },
      notice: (p) => {
        if (!isActive(p.req_id)) return;
        setNotice(p.message);
      },
    });
  }, [refreshHistory, refreshStatus]);

  // The nspanel webview does not receive backend-pushed events, so poll the UI snapshot
  // (via get_app_status, which works over invoke) and drive the panel state from it.
  const lastUiSeq = useRef(-1);
  useEffect(() => {
    let alive = true;
    const apply = (s: AppStatus) => {
      if (!alive) return;
      setAppStatus(s);
      setAppStatusError(null);
      const ui = s.ui;
      if (!ui || ui.seq === lastUiSeq.current) return;
      lastUiSeq.current = ui.seq;
      if (ui.req_id !== activeReqId.current) {
        activeReqId.current = ui.req_id;
        setFeedback("none");
        setActionError(null);
      }
      setReqId(ui.req_id);
      setKind(ui.kind);
      setQuestion(ui.question);
      setAnswer(ui.answer);
      setModel(ui.model);
      setCached(ui.cached);
      setDone(ui.done);
      setTtftMs(ui.ttft_ms);
      setTotalMs(ui.total_ms);
      setError(
        ui.error
          ? {
              req_id: ui.req_id ?? "",
              kind: ui.error.kind,
              message: ui.error.message,
              retryable: ui.error.retryable,
            }
          : null,
      );
      setNotice(ui.notice);
      if (ui.status) setStatus(ui.status);
    };
    const poll = async () => {
      try {
        const s = await api.getAppStatus();
        apply(s);
      } catch (e) {
        if (alive) setAppStatusError(errMsg(e));
      }
    };
    void poll();
    const id = window.setInterval(poll, 250);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  const sendFeedback = async (value: 1 | -1) => {
    const id = activeReqId.current;
    if (!id || !done || feedback !== "none") return;
    setFeedback(value === 1 ? "up" : "down");
    setActionError(null);
    try {
      await api.feedback(id, value);
      void refreshHistory();
    } catch (e) {
      setFeedback("none");
      setActionError(errMsg(e));
    }
  };

  const cancel = async () => {
    try {
      await api.cancelRequest();
    } catch (e) {
      setActionError(errMsg(e));
    }
  };

  const devTrigger = async (mode: DevMode) => {
    try {
      await api.devTrigger(mode);
    } catch (e) {
      setActionError(errMsg(e));
    }
  };

  const showKeyForm =
    (appStatus != null && !appStatus.has_api_key) ||
    error?.kind === "config" ||
    error?.kind === "auth";
  const showPermission = appStatus?.permission === "Denied" || error?.kind === "permission";

  const onKeySaved = () => {
    void refreshStatus();
    if (error?.kind === "config" || error?.kind === "auth") setError(null);
  };

  return (
    <div className="app">
      <StatusBar
        status={status}
        model={model}
        cached={cached}
        ttftMs={done ? ttftMs : null}
        totalMs={done ? totalMs : null}
        onCancel={() => void cancel()}
      />

      {appStatus?.config_error && (
        <div className="banner banner-fatal">
          <div className="card-title">Configuration error — the assistant can't run</div>
          <div className="mono">{appStatus.config_error}</div>
          {appStatus.config_path && (
            <div className="muted small">Config file: {appStatus.config_path}</div>
          )}
        </div>
      )}
      {appStatusError && <div className="error-text">Could not load app status: {appStatusError}</div>}
      <div
        className={`lock-banner ${appStatus?.panel_locked ? "lock-banner-on" : "lock-banner-off"}`}
      >
        <span>
          {appStatus?.panel_locked
            ? "Locked to main screen — panel should stay on Space swipe"
            : "Not pinned — 3-finger swipe may move the panel away"}
        </span>
        <button type="button" className="btn btn-secondary" onClick={() => void togglePanelLock()}>
          {appStatus?.panel_locked ? "Unlock ⌥P" : "Pin main screen ⌥P"}
        </button>
      </div>


      {showKeyForm && <ApiKeyForm onSaved={onKeySaved} />}
      {showPermission && (
        <PermissionCard
          onChanged={() => void refreshStatus()}
          identity={appStatus?.screen_capture_identity}
        />
      )}

      <main className="main">
        {kind === "escalation" && !error && !answer && (
          <div className="muted small">Escalating to a stronger model…</div>
        )}
        {kind === "follow_up" && question && <div className="question">{question}</div>}
        {notice && <div className="notice">{notice}</div>}

        {error && (
          <div className="error-box">
            <div>{error.message}</div>
            {error.retryable && (
              <div className="muted small">Retry: press the hotkey again or ask a follow-up.</div>
            )}
          </div>
        )}

        <AnswerView
          text={answer}
          placeholder={reqId == null && !error ? "Press a hotkey to ask about your screen." : undefined}
        />

        {reqId != null && (
          <div className="feedback row">
            <button
              type="button"
              className={`btn-icon${feedback === "up" ? " active" : ""}`}
              disabled={!done || feedback !== "none"}
              onClick={() => void sendFeedback(1)}
              title="Good answer"
            >
              👍
            </button>
            <button
              type="button"
              className={`btn-icon${feedback === "down" ? " active" : ""}`}
              disabled={!done || feedback !== "none"}
              onClick={() => void sendFeedback(-1)}
              title="Bad answer — ask a stronger model"
            >
              👎
            </button>
            {/* A notice after 👎 means no escalation will come (it says why). */}
            {feedback === "down" && !notice && (
              <span className="muted small">Asking a stronger model…</span>
            )}
            {feedback === "up" && <span className="muted small">Thanks!</span>}
          </div>
        )}
        {actionError && <div className="error-text">{actionError}</div>}
      </main>

      <FollowUpBox />

      <History items={history} error={historyError} />

      {appStatus?.debug && (
        <div className="dev row">
          <span className="muted small">dev:</span>
          {(["a", "s", "v", "r"] as DevMode[]).map((m) => (
            <button key={m} type="button" className="btn-small" onClick={() => void devTrigger(m)}>
              {m.toUpperCase()}
            </button>
          ))}
        </div>
      )}

      <footer className="hotkeys">
        ⌥P lock panel · ⌥M MCQ · ⌥H HLD · ⌥L LLD · ⌥D DSA · ⌥B display · ⌥A window · ⌥V verify · ⌥R region
      </footer>
    </div>
  );
}
