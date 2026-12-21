import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Permission = "Granted" | "Denied" | "Unknown";
export type Status = "Idle" | "Capturing" | "Thinking" | "Escalating";
export type RequestKind = "capture" | "follow_up" | "escalation";
export type DevMode = "a" | "s" | "v" | "r";

export interface UiSnapshot {
  seq: number;
  req_id: string | null;
  kind: RequestKind | null;
  question: string | null;
  status: Status | null;
  model: string;
  cached: boolean;
  answer: string;
  done: boolean;
  ttft_ms: number | null;
  total_ms: number | null;
  error: { kind: string; message: string; retryable: boolean } | null;
  notice: string | null;
}

export interface AppStatus {
  screen_capture_identity?: string | null;
  panel_locked?: boolean;
  config_error: string | null;
  config_path: string | null;
  has_api_key: boolean;
  key_source: string | null;
  permission: Permission;
  debug: boolean;
  ui?: UiSnapshot;
}

export interface HistoryItem {
  id: string | number;
  ts: number;
  model: string;
  question: string | null;
  read_line: string | null;
  answer: string;
  feedback: -1 | 0 | 1;
}

export interface StatusEvent {
  type?: "status";
  status: Status;
}
export interface RequestStartEvent {
  type?: string;
  req_id: string;
  kind: RequestKind;
  question: string | null;
}
export interface AnswerStartEvent {
  type?: string;
  req_id: string;
  model: string;
  cached: boolean;
}
export interface AnswerDeltaEvent {
  type?: string;
  req_id: string;
  text: string;
}
export interface Usage {
  input_tokens: number;
  output_tokens: number;
  cache_read_input_tokens: number;
}
export interface AnswerDoneEvent {
  type?: string;
  req_id: string;
  usage: Usage;
  ttft_ms: number | null;
  total_ms: number;
  cached: boolean;
}
export interface AnswerErrorEvent {
  type?: string;
  req_id: string;
  kind: string;
  message: string;
  retryable: boolean;
}
export interface NoticeEvent {
  type?: string;
  req_id: string;
  message: string;
}

export interface PanelEvents {
  status: StatusEvent;
  "request:start": RequestStartEvent;
  "answer:start": AnswerStartEvent;
  "answer:delta": AnswerDeltaEvent;
  "answer:done": AnswerDoneEvent;
  "answer:error": AnswerErrorEvent;
  notice: NoticeEvent;
}

/** Convert an invoke() rejection (usually a plain string) into a message. */
export function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  try {
    return JSON.stringify(e);
  } catch {
    return String(e);
  }
}

export const api = {
  getAppStatus: () => invoke<AppStatus>("get_app_status"),
  togglePanelLock: () => invoke<boolean>("toggle_panel_lock"),
  askFollowup: (text: string) => invoke<void>("ask_followup", { text }),
  feedback: (reqId: string, value: 1 | -1) =>
    invoke<void>("feedback", { reqId, value }),
  cancelRequest: () => invoke<void>("cancel_request"),
  getHistory: (limit: number) => invoke<HistoryItem[]>("get_history", { limit }),
  setApiKey: (key: string) => invoke<void>("set_api_key", { key }),
  clearApiKey: () => invoke<void>("clear_api_key"),
  requestPermission: () => invoke<boolean>("request_permission"),
  openPermissionSettings: () => invoke<void>("open_permission_settings"),
  relaunchApp: () => invoke<void>("relaunch_app"),
  showArrowCursor: () => invoke<void>("show_arrow_cursor"),
  getPanelSize: () => invoke<{ width: number; height: number }>("get_panel_size"),
  resizePanel: (width: number, height: number) =>
    invoke<void>("resize_panel", { width, height }),
  devTrigger: (mode: DevMode) => invoke<void>("dev_trigger", { mode }),
};

type Handlers = { [K in keyof PanelEvents]?: (payload: PanelEvents[K]) => void };

/**
 * Subscribe to panel events. Returns a synchronous cleanup that is safe under
 * React StrictMode: listen() resolves asynchronously, so any unlisten fn that
 * arrives after cleanup has run is invoked immediately.
 */
export function subscribe(handlers: Handlers): () => void {
  let cancelled = false;
  const unlistens: UnlistenFn[] = [];
  for (const name of Object.keys(handlers) as Array<keyof PanelEvents>) {
    const handler = handlers[name] as ((p: unknown) => void) | undefined;
    if (!handler) continue;
    listen<unknown>(name, (e) => {
      if (!cancelled) handler(e.payload);
    })
      .then((un) => {
        if (cancelled) un();
        else unlistens.push(un);
      })
      .catch((err) => console.error(`listen(${name}) failed`, err));
  }
  return () => {
    cancelled = true;
    unlistens.splice(0).forEach((un) => un());
  };
}
