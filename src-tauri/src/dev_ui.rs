//! Development webview URLs — debug builds load the Vite dev server, not empty `ui/dist`.
use std::time::Duration;

use tauri::{AppHandle, Manager, Url, WebviewUrl};
use tracing::{debug, info};

fn dev_origin() -> String {
    let port = std::env::var("SCREEN_ASSISTANT_UI_PORT").unwrap_or_else(|_| "5173".into());
    // Must match tauri.conf `devUrl` host — devCsp allows localhost, not 127.0.0.1.
    format!("http://localhost:{port}")
}

/// Vite only under `tauri dev` (debug), not release `.app`.
#[cfg(all(dev, debug_assertions))]
fn vite_dev_urls() -> bool { true }
#[cfg(not(all(dev, debug_assertions)))]
fn vite_dev_urls() -> bool { false }

/// Panel entry in the Vite MPA.
pub fn panel_url() -> WebviewUrl {
    if let Some(origin) = crate::static_ui_server::origin() {
        let url = format!("{origin}/panel/index.html");
        if let Ok(parsed) = url.parse::<Url>() {
            info!(%url, "panel_url: release static server");
            return WebviewUrl::External(parsed);
        }
    }
    if vite_dev_urls() {
        let url = format!("{}/panel/index.html", dev_origin());
        if let Ok(parsed) = url.parse::<Url>() {
            return WebviewUrl::External(parsed);
        }
    }
    info!("panel_url: bundled panel/index.html");
    WebviewUrl::App("panel/index.html".into())
}

/// Region selector entry in the Vite MPA.
pub fn selector_url() -> WebviewUrl {
    if let Some(origin) = crate::static_ui_server::origin() {
        let url = format!("{origin}/selector/index.html");
        if let Ok(parsed) = url.parse::<Url>() {
            return WebviewUrl::External(parsed);
        }
    }
    if vite_dev_urls() {
        let url = format!("{}/selector/index.html", dev_origin());
        if let Ok(parsed) = url.parse::<Url>() {
            return WebviewUrl::External(parsed);
        }
    }
    WebviewUrl::App("selector/index.html".into())
}

/// Point the panel at Vite once the dev server is up (avoids a blank webview on fast restart).
#[cfg(all(dev, debug_assertions))]
pub fn sync_panel_to_vite(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let target: Url = match panel_url() {
            WebviewUrl::External(u) => u,
            _ => return,
        };
        for attempt in 0..40 {
            if let Some(w) = app.get_webview_window(super::PANEL) {
                if w.url().ok().as_ref() == Some(&target) {
                    debug!("panel already on vite");
                    return;
                }
                if w.navigate(target.clone()).is_ok() {
                    debug!(%target, "panel navigated to vite");
                    return;
                }
            }
            if attempt == 0 {
                debug!("waiting for vite before panel navigate");
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });
}

#[cfg(not(all(dev, debug_assertions)))]
pub fn sync_panel_to_vite(_app: &AppHandle) {}