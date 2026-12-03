use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

use crate::capture::Rect;
use crate::orchestrator::messages::OrchMsg;
use crate::orchestrator::state::StatusUi;
use crate::AppState;

#[derive(Clone, Serialize)]
pub struct AnswerStartPayload {
    pub req_id: Uuid,
    pub model: String,
}

#[derive(Clone, Serialize)]
pub struct AnswerDeltaPayload {
    pub req_id: Uuid,
    pub text: String,
}

#[derive(Clone, Serialize)]
pub struct AnswerDonePayload {
    pub req_id: Uuid,
    pub usage: crate::llm::Usage,
    pub ttft_ms: u64,
    pub total_ms: u64,
}

#[derive(Clone, Serialize)]
pub struct AnswerErrorPayload {
    pub req_id: Uuid,
    pub kind: String,
    pub message: String,
    pub retryable: bool,
}

pub fn emit_status(app: &AppHandle, status: StatusUi) {
    let _ = app.emit("status", status);
}

pub fn emit_answer_start(app: &AppHandle, p: AnswerStartPayload) {
    let _ = app.emit("answer:start", p);
}

pub fn emit_answer_delta(app: &AppHandle, req_id: Uuid, text: &str) {
    let _ = app.emit(
        "answer:delta",
        AnswerDeltaPayload {
            req_id,
            text: text.to_string(),
        },
    );
}

pub fn emit_answer_done(app: &AppHandle, req_id: Uuid, usage: crate::llm::Usage, ttft_ms: u64, total_ms: u64) {
    let _ = app.emit(
        "answer:done",
        AnswerDonePayload {
            req_id,
            usage,
            ttft_ms,
            total_ms,
        },
    );
}

pub fn emit_answer_error(app: &AppHandle, p: AnswerErrorPayload) {
    let _ = app.emit("answer:error", p);
}

fn orch_tx(state: &AppState) -> Option<tokio::sync::mpsc::UnboundedSender<OrchMsg>> {
    state
        .orch
        .0
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|h| h.tx.clone()))
}

#[tauri::command]
pub fn ask_followup(state: State<'_, AppState>, text: String) -> Result<(), String> {
    let tx = orch_tx(&state).ok_or("orchestrator not ready")?;
    tx.send(OrchMsg::FollowUp { text })
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub struct FeedbackArgs {
    pub req_id: Uuid,
    pub value: i32,
}

#[tauri::command]
pub fn feedback(state: State<'_, AppState>, req_id: Uuid, value: i32) -> Result<(), String> {
    let tx = orch_tx(&state).ok_or("orchestrator not ready")?;
    tx.send(OrchMsg::Feedback { req_id, value })
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub struct RegionArgs {
    pub display: u32,
    pub rect: Rect,
}

#[tauri::command]
pub fn region_selected(app: tauri::AppHandle, state: State<'_, AppState>, display: u32, rect: Rect) -> Result<(), String> {
    let tx = orch_tx(&state).ok_or("orchestrator not ready")?;
    crate::trigger::region::RegionController::close_selector(&app);
    tx.send(OrchMsg::RegionReady { display, rect })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn dev_trigger(state: State<'_, AppState>, mode: String) -> Result<(), String> {
    use crate::capture::CaptureTarget;
    use crate::send_hotkey_action;
    use crate::trigger::hotkeys::HotkeyAction;
    let action = match mode.as_str() {
        "a" => HotkeyAction::ActiveWindow,
        "s" => HotkeyAction::Display,
        "v" => HotkeyAction::Verify,
        _ => {
            let tx = orch_tx(&state).ok_or("orchestrator not ready")?;
            tx.send(OrchMsg::Trigger {
                target: CaptureTarget::Display(0),
                verify: false,
            })
            .map_err(|e| e.to_string())?;
            return Ok(());
        }
    };
    send_hotkey_action(&state, action);
    Ok(())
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
        std::process::Command::new("ms-settings:privacy")
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub struct AppState {
    pub orch: std::sync::Arc<crate::MutexOrch>,
    pub cfg: std::sync::Arc<crate::config::PipelineConfig>,
    pub region: std::sync::Arc<std::sync::Mutex<crate::trigger::region::RegionController>>,
}

impl AppState {
    pub fn set_orch(&self, orch: crate::orchestrator::OrchestratorHandle) {
        *self.orch.0.lock().expect("orch lock") = Some(orch);
    }
}
