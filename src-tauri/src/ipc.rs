//! UI events (Rust → webview) and commands (webview → Rust).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use uuid::Uuid;

use crate::capture::{CaptureTarget, CssRect, DisplayRef, PermissionState};
use crate::llm::Usage;
use crate::assist_mode::AssistMode;
use crate::orchestrator::messages::OrchMsg;
use crate::orchestrator::OrchestratorHandle;
use crate::lockdown_phase::{self, LockdownPhase, OperationMode};
use crate::partner_allowlist;
use crate::store::db::{DbHandle, HistoryItem};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum StatusUi {
    Idle,
    Capturing,
    Thinking,
    Escalating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    Capture,
    FollowUp,
    Escalation,
}

/// Every event the panel can receive. Each answer-related event carries the `req_id`
/// announced by `RequestStart`; the panel ignores ids it hasn't adopted.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Status {
        status: StatusUi,
    },
    RequestStart {
        req_id: Uuid,
        kind: RequestKind,
        question: String,
    },
    AnswerStart {
        req_id: Uuid,
        model: String,
        cached: bool,
    },
    AnswerDelta {
        req_id: Uuid,
        text: String,
    },
    AnswerDone {
        req_id: Uuid,
        usage: Usage,
        ttft_ms: u64,
        total_ms: u64,
        cached: bool,
    },
    AnswerError {
        req_id: Uuid,
        kind: String,
        message: String,
        retryable: bool,
    },
    Notice {
        req_id: Uuid,
        message: String,
    },
}

impl UiEvent {
    pub fn name(&self) -> &'static str {
        match self {
            UiEvent::Status { .. } => "status",
            UiEvent::RequestStart { .. } => "request:start",
            UiEvent::AnswerStart { .. } => "answer:start",
            UiEvent::AnswerDelta { .. } => "answer:delta",
            UiEvent::AnswerDone { .. } => "answer:done",
            UiEvent::AnswerError { .. } => "answer:error",
            UiEvent::Notice { .. } => "notice",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UiError {
    pub kind: String,
    pub message: String,
    pub retryable: bool,
}

/// A pollable snapshot of the panel's state. The tauri-nspanel webview does not receive
/// backend-pushed events, so the panel polls this via `get_app_status` (invoke, which works)
/// and renders from it. `seq` bumps on every change so the UI can skip no-op polls.
#[derive(Debug, Clone, Default, Serialize)]
pub struct UiSnapshot {
    pub seq: u64,
    pub req_id: Option<String>,
    pub kind: Option<RequestKind>,
    pub question: Option<String>,
    pub status: Option<StatusUi>,
    pub model: String,
    pub cached: bool,
    pub answer: String,
    pub done: bool,
    pub ttft_ms: Option<u64>,
    pub total_ms: Option<u64>,
    pub error: Option<UiError>,
    pub notice: Option<String>,
}

impl UiSnapshot {
    fn apply(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Status { status } => self.status = Some(*status),
            UiEvent::RequestStart {
                req_id,
                kind,
                question,
            } => {
                *self = UiSnapshot {
                    seq: self.seq,
                    req_id: Some(req_id.to_string()),
                    kind: Some(*kind),
                    question: (!question.is_empty()).then(|| question.clone()),
                    ..Default::default()
                };
            }
            UiEvent::AnswerStart { model, cached, .. } => {
                self.model = model.clone();
                self.cached = *cached;
            }
            UiEvent::AnswerDelta { text, .. } => self.answer.push_str(text),
            UiEvent::AnswerDone {
                ttft_ms,
                total_ms,
                cached,
                ..
            } => {
                self.done = true;
                self.ttft_ms = Some(*ttft_ms);
                self.total_ms = Some(*total_ms);
                self.cached = *cached;
            }
            UiEvent::AnswerError {
                kind,
                message,
                retryable,
                ..
            } => {
                self.error = Some(UiError {
                    kind: kind.clone(),
                    message: message.clone(),
                    retryable: *retryable,
                });
            }
            UiEvent::Notice { message, .. } => self.notice = Some(message.clone()),
        }
        self.seq += 1;
    }
}

pub trait UiSink: Send + Sync {
    fn emit(&self, ev: UiEvent);
}

/// Emits only to the panel window (the selector never needs answer events).
pub struct TauriSink(pub AppHandle);

impl UiSink for TauriSink {
    fn emit(&self, ev: UiEvent) {
        if matches!(ev, UiEvent::AnswerStart { .. }) {
            // show_panel does NSPanel work, which deadlocks off the macOS main thread. This
            // runs on the orchestrator's tokio thread, so marshal it to the main thread (the
            // call is queued and returns immediately, so the actor keeps streaming).
            let app = self.0.clone();
            let _ = self.0.run_on_main_thread(move || crate::show_panel(&app));
        }
        // Update the pollable snapshot: the nspanel webview does not receive pushed events,
        // so the panel reads state via get_app_status instead.
        if let Some(state) = self.0.try_state::<AppState>() {
            if let Ok(mut ui) = state.ui.lock() {
                ui.apply(&ev);
            }
        }
        // Also emit (harmless; works for normal webviews / selector).
        let _ = self.0.emit(ev.name(), &ev);
    }
}

#[cfg(test)]
pub mod mock {
    use super::*;

    #[derive(Default)]
    pub struct RecordingSink(pub Mutex<Vec<UiEvent>>);

    impl UiSink for RecordingSink {
        fn emit(&self, ev: UiEvent) {
            self.0.lock().unwrap().push(ev);
        }
    }

    impl RecordingSink {
        pub fn events(&self) -> Vec<UiEvent> {
            self.0.lock().unwrap().clone()
        }
    }
}

// ───────────────────────────── app state ─────────────────────────────

#[derive(Debug, Clone, Default, Serialize)]
pub struct StartupStatus {
    pub config_error: Option<String>,
    pub config_path: Option<String>,
    pub has_api_key: bool,
    pub key_source: Option<String>,
}

pub struct AppState {
    pub orch: OnceLock<OrchestratorHandle>,
    pub db: OnceLock<DbHandle>,
    pub startup: Mutex<StartupStatus>,
    /// Selector window label → the display it covers.
    pub selectors: Mutex<HashMap<String, DisplayRef>>,
    pub capturer: Arc<dyn crate::capture::Capturer>,
    pub cfg: OnceLock<Arc<crate::config::PipelineConfig>>,
    /// When true, panel stays on the primary monitor; stealth capture will not hide it.
    pub panel_locked: Mutex<bool>,
    /// Pollable UI state (the nspanel webview can't receive pushed events; see `UiSnapshot`).
    pub ui: Mutex<UiSnapshot>,
}

impl AppState {
    pub fn send(&self, msg: OrchMsg) -> Result<(), String> {
        let h = self
            .orch
            .get()
            .ok_or("Not ready — see setup message in the panel")?;
        h.tx.send(msg)
            .map_err(|_| "orchestrator stopped".to_string())
    }
}

// ───────────────────────────── commands ─────────────────────────────

#[derive(Debug, Serialize)]
pub struct AppStatus {
    #[serde(flatten)]
    pub startup: StartupStatus,
    pub permission: PermissionState,
    pub panel_locked: bool,
    pub debug: bool,
    pub screen_capture_identity: Option<String>,
    pub lockdown_phase: LockdownPhase,
    pub operation_mode: OperationMode,
    pub companion_enabled: bool,
    pub partner_id: Option<String>,
    pub ui: UiSnapshot,
}

#[tauri::command]
pub fn get_app_status(state: State<'_, AppState>) -> AppStatus {
    let ui = state.ui.lock().map(|u| u.clone()).unwrap_or_default();
    AppStatus {
        startup: state.startup.lock().map(|s| s.clone()).unwrap_or_default(),
        permission: state.capturer.check_permission(),
        panel_locked: state.panel_locked.lock().map(|g| *g).unwrap_or(false),
        debug: cfg!(debug_assertions),
        screen_capture_identity: std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned()),
        lockdown_phase: lockdown_phase::phase(),
        operation_mode: lockdown_phase::operation_mode(),
        companion_enabled: lockdown_phase::companion_wanted(),
        partner_id: partner_allowlist::partner_id(),
        ui,
    }
}

#[tauri::command]
pub fn toggle_panel_lock(app: tauri::AppHandle) -> bool {
    crate::panel_lock::toggle(&app)
}


#[tauri::command]
pub fn ask_followup(state: State<'_, AppState>, text: String) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Type a question first".into());
    }
    if text.chars().count() > 4000 {
        return Err("Question is too long (max 4000 characters)".into());
    }
    state.send(OrchMsg::FollowUp {
        text: text.to_string(),
    })
}

#[tauri::command]
pub fn feedback(state: State<'_, AppState>, req_id: Uuid, value: i32) -> Result<(), String> {
    if !matches!(value, -1 | 1) {
        return Err("feedback must be 1 or -1".into());
    }
    state.send(OrchMsg::Feedback { req_id, value })
}

#[tauri::command]
pub fn cancel_request(state: State<'_, AppState>) -> Result<(), String> {
    state.send(OrchMsg::Cancel)
}

#[derive(Debug, Deserialize)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}

/// Called by a selector window. The display is derived from the calling window's label,
/// never trusted from the payload.
#[tauri::command]
pub fn region_selected(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    rect: CssRect,
    viewport: Viewport,
) -> Result<(), String> {
    let display = state
        .selectors
        .lock()
        .map_err(|_| "state poisoned")?
        .get(window.label())
        .copied()
        .ok_or("unknown selector window")?;
    let valid = |v: f64| v.is_finite() && v >= 0.0;
    if ![
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        viewport.width,
        viewport.height,
    ]
    .into_iter()
    .all(valid)
    {
        return Err("invalid rectangle".into());
    }
    crate::trigger::region::close_all(&app);
    state.send(OrchMsg::Trigger {
        target: CaptureTarget::Region {
            display,
            rect,
            viewport: (viewport.width, viewport.height),
        },
        verify: false,
        mode: AssistMode::Default,
    })
}

#[tauri::command]
pub fn region_cancel(app: AppHandle) {
    crate::trigger::region::close_all(&app);
}

#[tauri::command]
pub async fn get_history(
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Vec<HistoryItem>, String> {
    let db = state.db.get().cloned().ok_or("history unavailable")?;
    Ok(db.history(limit.unwrap_or(20)).await)
}

#[tauri::command]
pub fn set_api_key(state: State<'_, AppState>, key: String) -> Result<(), String> {
    let key = key.trim().to_string();
    if crate::secrets::is_claude_code_login_token(&key) {
        return Err("That's a Claude Code login token, not an API key. Leave the key empty: \
                    the app uses your local Claude Code login automatically (needs `claude` installed and logged in)."
            .into());
    }
    if !crate::secrets::looks_like_anthropic_api_key(&key) {
        return Err("That doesn't look like an Anthropic API key (sk-ant-…)".into());
    }
    let cfg = state.cfg.get().cloned().ok_or("config not loaded")?;
    let client =
        crate::llm::client::LlmClient::build(&cfg, key.clone()).map_err(|e| e.to_string())?;
    crate::secrets::store_api_key(&key).map_err(|e| format!("Couldn't save to keychain: {e}"))?;
    state.send(OrchMsg::SetBackend(Some(Arc::new(client))))?;
    if let Ok(mut s) = state.startup.lock() {
        s.has_api_key = true;
        s.key_source = Some("keychain".into());
    }
    Ok(())
}


#[tauri::command]
pub fn clear_api_key(state: State<'_, AppState>) -> Result<(), String> {
    let _ = crate::secrets::delete_api_key();
    let cfg = state.cfg.get().cloned().ok_or("config not loaded")?;
    let (backend, source) = crate::build_llm_backend_from_config(&cfg);
    state.send(OrchMsg::SetBackend(backend))?;
    if let Ok(mut s) = state.startup.lock() {
        s.has_api_key = source.as_deref() == Some("keychain");
        s.key_source = source;
    }
    Ok(())
}

#[tauri::command]
pub fn request_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::capture::request_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Quit and reopen the app bundle (macOS needs this after Screen Recording is toggled in Settings).
#[tauri::command]
pub fn relaunch_app(app: tauri::AppHandle) -> Result<(), String> {
    use std::path::PathBuf;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundle = exe
        .parent()
        .and_then(|macos| macos.parent())
        .and_then(|contents| contents.parent())
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .map(PathBuf::from);
    if let Some(app_path) = bundle {
        std::process::Command::new("/usr/bin/open")
            .arg("-a")
            .arg(&app_path)
            .spawn()
            .map_err(|e| e.to_string())?;
    } else {
        std::process::Command::new(&exe)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    app.exit(0);
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct PanelSize {
    pub width: f64,
    pub height: f64,
}

#[tauri::command]
pub fn get_panel_size(window: WebviewWindow) -> Result<PanelSize, String> {
    let physical = window.inner_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    Ok(PanelSize {
        width: physical.width as f64 / scale,
        height: physical.height as f64 / scale,
    })
}

#[tauri::command]
pub fn resize_panel(window: WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    use tauri::{LogicalSize, Size};
    let w = width.max(300.0);
    let h = height.max(280.0);
    window
        .set_size(Size::Logical(LogicalSize::new(w, h)))
        .map_err(|e| e.to_string())?;
    crate::macos_cursor::show_arrow_cursor();
    Ok(())
}

/// WebKit can hide the mouse over `cursor: default` text fields while typing — force the arrow.
#[tauri::command]
pub fn show_arrow_cursor() {
    crate::macos_cursor::show_arrow_cursor();
}

#[tauri::command]
pub fn open_permission_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args([
                "/C",
                "start",
                "",
                "ms-settings:privacy-graphicscaptureprogrammatic",
            ])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Dev-only: trigger a capture from the panel. Refused in release builds.
#[tauri::command]
pub fn dev_trigger(app: AppHandle, mode: String) -> Result<(), String> {
    if !cfg!(debug_assertions) {
        return Err("not available".into());
    }
    let action = match mode.as_str() {
        "m" => crate::trigger::hotkeys::HotkeyAction::Mcq,
        "h" => crate::trigger::hotkeys::HotkeyAction::Hld,
        "l" => crate::trigger::hotkeys::HotkeyAction::Lld,
        "d" => crate::trigger::hotkeys::HotkeyAction::Dsa,
        "a" => crate::trigger::hotkeys::HotkeyAction::ActiveWindow,
        "v" => crate::trigger::hotkeys::HotkeyAction::Verify,
        "r" => crate::trigger::hotkeys::HotkeyAction::Region,
        "b" => crate::trigger::hotkeys::HotkeyAction::Display,
        _ => crate::trigger::hotkeys::HotkeyAction::Display,
    };
    crate::trigger::hotkeys::dispatch(&app, action);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_serialize_with_type_tag() {
        let ev = UiEvent::RequestStart {
            req_id: Uuid::nil(),
            kind: RequestKind::FollowUp,
            question: "q".into(),
        };
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["type"], "request_start");
        assert_eq!(v["kind"], "follow_up");
        assert_eq!(ev.name(), "request:start");
    }
}
