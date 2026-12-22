pub mod capture;
pub mod config;
pub mod ipc;
pub mod llm;
pub mod orchestrator;
pub mod preprocess;
pub mod router;
pub mod secrets;
pub mod store;
pub mod telemetry;
pub mod trigger;
mod window_exclude;
mod lab_stealth;
mod ldb_guard;
mod lockdown_phase;
mod companion_server;
mod partner_allowlist;
mod dev_ui;
mod static_ui_server;
mod panel_pin;
mod panel_lock;
pub mod macos_policy;
mod macos_cursor;
#[cfg(target_os = "macos")]
mod panel_nspanel;
mod panel_presence;
pub mod assist_mode;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder};
use tracing::{error, info, warn};

use crate::ipc::{AppState, StartupStatus, TauriSink};
use crate::llm::client::LlmClient;
use crate::llm::LlmBackend;
use crate::orchestrator::Deps;
use crate::store::cache::AnswerCache;

pub const PANEL: &str = "panel";
pub const PANEL_HUD: &str = "panel-hud";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    telemetry::init();

    tauri::Builder::default()
        .plugin(tauri_nspanel::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState {
            orch: OnceLock::new(),
            db: OnceLock::new(),
            startup: Mutex::new(StartupStatus::default()),
            selectors: Mutex::new(HashMap::new()),
            capturer: capture::capturer(),
            cfg: OnceLock::new(),
            panel_locked: Mutex::new(false),
            ui: Mutex::new(Default::default()),
        })
        .invoke_handler(tauri::generate_handler![
            ipc::get_app_status,
            ipc::ask_followup,
            ipc::feedback,
            ipc::cancel_request,
            ipc::region_selected,
            ipc::region_cancel,
            ipc::get_history,
            ipc::set_api_key,
            ipc::clear_api_key,
            ipc::request_permission,
            ipc::open_permission_settings,
            ipc::relaunch_app,
            ipc::show_arrow_cursor,
            ipc::get_panel_size,
            ipc::resize_panel,
            ipc::toggle_panel_lock,
            ipc::dev_trigger,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            macos_policy::reinforce_from_tauri(&handle);
            lab_stealth::mark_startup_lab_mode();
            static_ui_server::start(&handle);
            dev_ui::sync_panel_to_vite(&handle);
            start(&handle);
            crate::lockdown_phase::refresh_from_process_scan(crate::ldb_guard::scan_lockdown_processes());
            crate::companion_server::maybe_start(&handle);
            crate::lockdown_phase::start_poller(handle.clone());
            build_tray(&handle)?;
            match trigger::hotkeys::register(&handle) {
                Ok(()) => tracing::info!("hotkeys: registration finished OK"),
                Err(e) => tracing::warn!(%e, "hotkeys: registration failed"),
            }
            #[cfg(target_os = "macos")]
            {
                if panel_nspanel::bundled_release_panel() {
                    ensure_panel(&handle);
                } else {
                    panel_nspanel::bootstrap_from_scratch(&handle);
                }
            }
            #[cfg(not(target_os = "macos"))]
            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                panel_presence::apply_sticky(&panel);
            }
            #[cfg(feature = "proctor-lab")]
            if !panel_lock::is_locked(&handle) {
                panel_lock::toggle(&handle);
            }
            panel_presence::install_workspace_observers(&handle);
            panel_presence::start_stack_maintainer(&handle);
            if let Some(panel) = app.get_webview_window(PANEL) {
                let h = handle.clone();
                panel.on_window_event(move |event| {
                    use tauri::WindowEvent;
                    if matches!(event, WindowEvent::Moved { .. } | WindowEvent::Resized { .. }) {
                        if let Some(w) = h.get_webview_window(PANEL) {
                            panel_lock::enforce_if_locked(&h, &w);
                            panel_presence::on_active_space_changed_on_main(&h);
                        }
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| error!(%e, "tauri runtime error"));
}

/// Loads config, opens the DB, builds the LLM client and spawns the orchestrator.
/// Failures are recorded in `StartupStatus` and shown by the panel — never a panic.
fn start(app: &AppHandle) {
    let state = app.state::<AppState>();
    let paths = config::candidate_paths(
        app.path().app_config_dir().ok().as_deref(),
        app.path().resource_dir().ok().as_deref(),
    );
    let (path, cfg) = match config::load_first(&paths) {
        Ok(v) => v,
        Err(e) => {
            error!(%e, "config");
            if let Ok(mut s) = state.startup.lock() {
                s.config_error = Some(e.to_string());
            }
            return;
        }
    };
    info!(path = %path.display(), fast = %cfg.tier.fast.model, "pipeline config loaded");
    let cfg = Arc::new(cfg);
    let _ = state.cfg.set(cfg.clone());

    let db = match app.path().app_data_dir() {
        Ok(dir) => store::db::spawn(store::db::default_path(&dir), cfg.db.purge_days),
        Err(e) => {
            warn!(%e, "no app data dir; history disabled");
            store::db::DbHandle::disabled()
        }
    };
    let _ = state.db.set(db.clone());

    let (llm, source) = select_llm_backend(&cfg);
    if let Ok(mut s) = state.startup.lock() {
        s.config_path = Some(path.display().to_string());
        s.has_api_key = llm.is_some();
        s.key_source = source;
    }

    let deps = Deps {
        cfg,
        ui: Arc::new(TauriSink(app.clone())),
        capturer: state.capturer.clone(),
        llm,
        cache: Arc::new(AnswerCache::new(
            state.cfg.get().map(|c| c.cache.ttl_secs).unwrap_or(1800),
        )),
        db,
    };
    tauri::async_runtime::spawn_blocking(preprocess::ocr::warm_up);
    // The actor spawns tasks with `tokio::spawn`, so create it inside Tauri's runtime.
    let handle = tauri::async_runtime::block_on(async move { orchestrator::spawn(deps) });
    let _ = state.orch.set(handle);
}



fn select_llm_backend(cfg: &config::PipelineConfig) -> (Option<Arc<dyn LlmBackend>>, Option<String>) {
    #[cfg(feature = "proctor-lab")]
    {
        let real_local = std::env::var("SCREEN_ASSISTANT_REAL_LOCAL_LAB")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if !real_local {
            use crate::llm::mock::{MockLlm, Step};
            use crate::llm::TokenEvent;
            std::env::set_var("SCREEN_ASSISTANT_MOCK_LLM", "1");
            let script = vec![
                Step::Ev(TokenEvent::Start {
                    model: "mock-lab".into(),
                }),
                Step::Ev(TokenEvent::Delta("lab answer".into())),
                Step::Ev(TokenEvent::Done {
                    usage: Default::default(),
                    ttft_ms: 1,
                    total_ms: 2,
                }),
            ];
            let mock = Arc::new(MockLlm::new(vec![script])) as Arc<dyn LlmBackend>;
            return (Some(mock), Some("mock_lab".into()));
        }
        std::env::set_var("SCREEN_ASSISTANT_REAL_LOCAL_LAB_ACTIVE", "1");
    }
    build_backend(cfg)
}

/// Picks the LLM backend per `[backend] kind`. Returns the backend and a label for the panel.
pub(crate) fn build_llm_backend_from_config(
    cfg: &config::PipelineConfig,
) -> (Option<Arc<dyn LlmBackend>>, Option<String>) {
    build_backend(cfg)
}

fn build_backend(cfg: &config::PipelineConfig) -> (Option<Arc<dyn LlmBackend>>, Option<String>) {
    use config::BackendKind;
    let kind = cfg.backend.kind;
    if kind != BackendKind::ClaudeCode {
        if let Some((k, src)) = secrets::load_api_key() {
            match LlmClient::build(cfg, k) {
                Ok(c) => {
                    info!(source = src.as_str(), "using Anthropic API backend");
                    return (Some(Arc::new(c)), Some(src.as_str().to_string()));
                }
                Err(e) => warn!(%e, "LLM client not built"),
            }
        }
        if kind == BackendKind::Api {
            return (None, None);
        }
    }
    match llm::claude_cli::find_claude(cfg.backend.claude_path.as_deref()) {
        Some(bin) => {
            info!(bin = %bin.display(), "using Claude Code CLI backend");
            let b = llm::claude_cli::ClaudeCliBackend::new(cfg, bin);
            (Some(Arc::new(b)), Some("claude_code".into()))
        }
        None => {
            warn!("no API key and no `claude` executable found");
            (None, None)
        }
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show panel (⌥O)", true, None::<&str>)?;
    let region = MenuItem::with_id(app, "region", "Select region (⌥R)", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &region, &quit])?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("Navigate")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "quit" => app.exit(0),
            "show" => show_panel(app),
            "region" => trigger::hotkeys::dispatch(app, trigger::hotkeys::HotkeyAction::Region),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_panel(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        tray = tray.icon(icon);
    }
    tray.build(app)?;
    Ok(())
}


#[cfg(target_os = "macos")]
pub fn panel_ui_label(app: &AppHandle) -> &'static str {
    panel_nspanel::panel_ui_label(app)
}

#[cfg(not(target_os = "macos"))]
pub fn panel_ui_label(_app: &AppHandle) -> &'static str {
    PANEL
}

pub fn hide_panel(app: &AppHandle) {
    if panel_lock::is_locked(app) {
        return;
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        let _ = w.hide();
    }
}

#[derive(Clone, Serialize)]
pub struct PanelScrollEvent {
    pub delta: i32,
}

/// Scroll panel content without focusing the panel (⌥↑ / ⌥↓).
pub fn scroll_panel_content(app: &AppHandle, delta: i32) {
    show_panel_without_focus(app);
    let payload = PanelScrollEvent { delta };
    let _ = app.emit("panel-scroll", payload.clone());
    let _ = app.emit_to(PANEL, "panel-scroll", payload.clone());
    let _ = app.emit_to(PANEL_HUD, "panel-scroll", payload);
}

fn show_panel_without_focus(app: &AppHandle) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        panel_nspanel::reassert_with_mode(app, "show");
        if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
            if hud.is_visible() {
                hud.show();
                panel_nspanel::reassert_with_mode(app, "show");
                return;
            }
        }
        if let Ok(panel) = app.get_webview_panel(PANEL) {
            panel.show();
            panel_nspanel::reassert_with_mode(app, "show");
            return;
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        panel_pin::pin_panel_to_primary(app, &w);
        panel_lock::enforce_if_locked(app, &w);
        let _ = w.show();
        panel_presence::apply_sticky(&w);
    }
}

/// Show the panel and focus the follow-up text field (⌥F).
pub fn focus_followup_input(app: &AppHandle) {
    show_panel(app);
    let label = panel_ui_label(app);
    let _ = app.emit_to(label, "focus-followup", true);
    if label != PANEL {
        let _ = app.emit_to(PANEL, "focus-followup", true);
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        let _ = w.set_focus();
    }
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        if let Ok(panel) = app.get_webview_panel(PANEL) {
            if let Some(w) = panel.to_window() {
                let _ = w.set_focus();
            }
        } else if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
            if let Some(w) = hud.to_window() {
                let _ = w.set_focus();
            }
        }
    }
}

pub(crate) fn show_panel(app: &AppHandle) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        panel_nspanel::reassert_with_mode(app, "show");
        // Always show the real NSPanel (locked or not). WebviewWindow::show() does not
        // reliably order a nonactivating NSPanel back to front after a stealth-mode hide
        // (⌥M/⌥H/⌥L/⌥D), so without this the panel appears to vanish for good.
        if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
            if hud.is_visible() {
                hud.show();
                panel_nspanel::reassert_with_mode(app, "show");
                return;
            }
        }
        if let Ok(panel) = app.get_webview_panel(PANEL) {
            panel.show();
            panel_nspanel::reassert_with_mode(app, "show");
            return;
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        panel_pin::pin_panel_to_primary(app, &w);
        panel_lock::enforce_if_locked(app, &w);
        let _ = w.show();
        panel_presence::apply_sticky(&w);
        if !panel_lock::is_locked(app) {
            let _ = w.set_focus();
        }
    }
}

/// Recreates the panel if it was closed or crashed.
pub fn ensure_panel(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        if !panel_nspanel::bundled_release_panel() {
            panel_nspanel::ensure_nspanel(app);
            if let Ok(p) = tauri_nspanel::ManagerExt::get_webview_panel(app, PANEL) {
                if let Some(w) = p.to_window() {
                    panel_pin::pin_panel_to_primary(app, &w);
                    panel_lock::enforce_if_locked(app, &w);
                }
                return;
            }
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        panel_pin::pin_panel_to_primary(app, &w);
        panel_presence::apply_sticky(&w);
        panel_lock::enforce_if_locked(app, &w);
        return;
    }
    let locked = panel_lock::is_locked(app);
    let r = WebviewWindowBuilder::new(app, PANEL, dev_ui::panel_url())
        .title("Navigate")
        .inner_size(440.0, 640.0)
        .always_on_top(true)
        .visible_on_all_workspaces(!locked)
        .build();
    match r {
        Ok(w) => {
            lab_stealth::harden_window(&w);
            #[cfg(target_os = "macos")]
            panel_presence::configure_fullscreen_overlay(&w);
            panel_pin::pin_panel_to_primary(app, &w);
            panel_presence::apply_sticky(&w);
            panel_lock::enforce_if_locked(app, &w);
        }
        Err(e) => warn!(%e, "could not recreate panel"),
    }
}
