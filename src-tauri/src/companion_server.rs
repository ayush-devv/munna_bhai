//! Loopback HTTP API so a phone / second device can poll UI and send follow-ups when the Mac is in lockdown mode.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri::Manager;
use tracing::{info, warn};

use crate::assist_mode::AssistMode;
use crate::capture::CaptureTarget;
use crate::ipc::AppState;
use crate::lockdown_phase::{self, LockdownPhase, OperationMode};
use crate::orchestrator::messages::OrchMsg;
use crate::partner_allowlist;

static STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize)]
pub struct CompanionMeta {
    pub lockdown_phase: LockdownPhase,
    pub operation_mode: OperationMode,
    pub companion_url: String,
    pub partner_id: Option<String>,
}

pub fn default_port() -> u16 {
    std::env::var("SCREEN_ASSISTANT_COMPANION_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(18_765)
}

fn companion_token() -> Option<Arc<str>> {
    std::env::var("SCREEN_ASSISTANT_COMPANION_TOKEN")
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .map(|t| Arc::from(t.as_str()))
}

pub fn maybe_start(app: &AppHandle) {
    if !lockdown_phase::companion_wanted() {
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let token = match companion_token() {
        Some(t) => t,
        None => {
            warn!(
                "companion API not started: set SCREEN_ASSISTANT_COMPANION_TOKEN (localhost only)"
            );
            STARTED.store(false, Ordering::SeqCst);
            return;
        }
    };
    let app = app.clone();
    let port = default_port();
    info!(port, "companion API listening on 127.0.0.1 (loopback)");
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run_listener(app, port, token).await {
            warn!(%e, "companion API stopped");
            STARTED.store(false, Ordering::SeqCst);
        }
    });
}

async fn run_listener(app: AppHandle, port: u16, token: Arc<str>) -> io::Result<()> {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    loop {
        let (stream, _) = listener.accept().await?;
        let app = app.clone();
        let token = token.clone();
        tauri::async_runtime::spawn(async move {
            let _ = handle_connection(stream, app, token).await;
        });
    }
}

async fn handle_connection(
    mut stream: tokio::net::TcpStream,
    app: AppHandle,
    token: Arc<str>,
) -> io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buf = vec![0u8; 32_768];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let (status, body) = dispatch(&app, &req, &token);
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.shutdown().await?;
    Ok(())
}

fn unauthorized() -> (u16, String) {
    (401, r#"{"error":"unauthorized"}"#.into())
}

fn bad_request(msg: &str) -> (u16, String) {
    (
        400,
        serde_json::json!({ "error": msg }).to_string(),
    )
}

fn ok_json<T: Serialize>(v: &T) -> (u16, String) {
    (200, serde_json::to_string(v).unwrap_or_else(|_| "{}".into()))
}

fn auth_ok(req: &str, token: &str) -> bool {
    for line in req.lines().skip(1) {
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(rest) = line.strip_prefix("Authorization:").or_else(|| line.strip_prefix("authorization:")) {
            let rest = rest.trim();
            if let Some(bearer) = rest.strip_prefix("Bearer ") {
                return bearer.trim() == token;
            }
        }
    }
    false
}

fn method_path(req: &str) -> Option<(&str, &str)> {
    let line = req.lines().next()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?;
    let path = parts.next()?;
    Some((method, path))
}

fn body_json<'a, T: Deserialize<'a>>(req: &'a str) -> Result<T, String> {
    let body = req.split("\r\n\r\n").nth(1).unwrap_or("").trim();
    if body.is_empty() {
        return Err("empty body".into());
    }
    serde_json::from_str(body).map_err(|e| e.to_string())
}

fn build_status(app: &AppHandle) -> serde_json::Value {
    let state = app.state::<AppState>();
    let ui = state.ui.lock().map(|u| u.clone()).unwrap_or_default();
    let startup = state.startup.lock().map(|s| s.clone()).unwrap_or_default();
    let port = default_port();
    let meta = CompanionMeta {
        lockdown_phase: lockdown_phase::phase(),
        operation_mode: lockdown_phase::operation_mode(),
        companion_url: format!("http://127.0.0.1:{port}"),
        partner_id: partner_allowlist::partner_id(),
    };
    serde_json::json!({
        "startup": startup,
        "permission": state.capturer.check_permission(),
        "panel_locked": state.panel_locked.lock().map(|g| *g).unwrap_or(false),
        "ui": ui,
        "companion": meta,
    })
}

fn dispatch(app: &AppHandle, req: &str, token: &str) -> (u16, String) {
    if !auth_ok(req, token) {
        let (c, b) = unauthorized();
        return (c, b);
    }
    let Some((method, path)) = method_path(req) else {
        return bad_request("bad request line");
    };
    match (method, path) {
        ("GET", "/v1/status" | "/v1/status/") => {
            let (c, b) = ok_json(&build_status(app));
            (c, b)
        }
        ("POST", "/v1/followup" | "/v1/followup/") => {
            #[derive(Deserialize)]
            struct Body {
                text: String,
            }
            let Body { text } = match body_json(req) {
                Ok(b) => b,
                Err(e) => return bad_request(&e),
            };
            let text = text.trim();
            if text.is_empty() {
                return bad_request("text required");
            }
            let state = app.state::<AppState>();
            if let Err(e) = state.send(OrchMsg::FollowUp {
                text: text.to_string(),
            }) {
                return bad_request(&e);
            }
            ok_json(&serde_json::json!({ "ok": true }))
        }
        ("POST", "/v1/capture" | "/v1/capture/") => {
            #[derive(Deserialize)]
            struct Body {
                #[serde(default)]
                verify: bool,
            }
            let Body { verify } = body_json(req).unwrap_or(Body { verify: false });
            let state = app.state::<AppState>();
            if let Err(e) = state.send(OrchMsg::Trigger {
                target: CaptureTarget::Display(None),
                verify,
                mode: AssistMode::Default,
            }) {
                return bad_request(&e);
            }
            ok_json(&serde_json::json!({ "ok": true }))
        }
        ("POST", "/v1/cancel" | "/v1/cancel/") => {
            let state = app.state::<AppState>();
            if let Err(e) = state.send(OrchMsg::Cancel) {
                return bad_request(&e);
            }
            ok_json(&serde_json::json!({ "ok": true }))
        }
        _ => (404, r#"{"error":"not found"}"#.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_parses_bearer() {
        let req = "GET /v1/status HTTP/1.1\r\nAuthorization: Bearer secret\r\n\r\n";
        assert!(auth_ok(req, "secret"));
        assert!(!auth_ok(req, "other"));
    }

    #[test]
    fn method_path_parses() {
        let req = "POST /v1/followup HTTP/1.1\r\n\r\n{}";
        assert_eq!(method_path(req), Some(("POST", "/v1/followup")));
    }
}
