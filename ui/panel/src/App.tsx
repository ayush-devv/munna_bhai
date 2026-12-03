import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { StatusBar } from "./StatusBar";
import { AnswerView } from "./AnswerView";
import { FollowUpBox } from "./FollowUpBox";
import { Setup } from "./Setup";
import { History } from "./History";

type Status = "Idle" | "Capturing" | "Thinking" | "CacheHit";

export default function App() {
  const [status, setStatus] = useState<Status>("Idle");
  const [answer, setAnswer] = useState("");
  const [model, setModel] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [needsPermission, setNeedsPermission] = useState(false);
  const activeReqId = useRef<string | null>(null);

  const resetForReq = useCallback((reqId: string) => {
    activeReqId.current = reqId;
    setAnswer("");
    setError(null);
  }, []);

  useEffect(() => {
    const unsubs: Array<() => void> = [];
    const setup = async () => {
      unsubs.push(
        await listen<Status>("status", (e) => setStatus(e.payload)),
      );
      unsubs.push(
        await listen<{ req_id: string; model: string }>("answer:start", (e) => {
          resetForReq(e.payload.req_id);
          setModel(e.payload.model);
        }),
      );
      unsubs.push(
        await listen<{ req_id: string; text: string }>("answer:delta", (e) => {
          const current = activeReqId.current;
          if (current && e.payload.req_id !== current) return;
          if (!current) activeReqId.current = e.payload.req_id;
          setAnswer((prev) => prev + e.payload.text);
        }),
      );
      unsubs.push(
        await listen<{ req_id: string; message: string; kind: string }>(
          "answer:error",
          (e) => {
            if (activeReqId.current && e.payload.req_id !== activeReqId.current)
              return;
            setError(e.payload.message);
            if (e.payload.kind === "permission") setNeedsPermission(true);
          },
        ),
      );
    };
    void setup();
    return () => unsubs.forEach((u) => u());
  }, [resetForReq]);

  const sendFollowUp = async (text: string) => {
    if (!text.trim()) return;
    await invoke("ask_followup", { text });
  };

  const feedback = async (value: number) => {
    if (!activeReqId.current) return;
    await invoke("feedback", { req_id: activeReqId.current, value });
  };

  return (
    <div className="app">
      <StatusBar status={status} model={model} />
      {needsPermission && <Setup onDismiss={() => setNeedsPermission(false)} />}
      {error && <div className="setup">{error}</div>}
      <AnswerView text={answer} />
      <History />
      <div className="actions">
        <button type="button" onClick={() => invoke("dev_trigger", { mode: "s" })}>
          Capture display (dev)
        </button>
        <button type="button" onClick={() => feedback(1)}>
          👍
        </button>
        <button type="button" onClick={() => feedback(-1)}>
          👎
        </button>
      </div>
      <FollowUpBox onSend={sendFollowUp} />
    </div>
  );
}