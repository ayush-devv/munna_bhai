mod capture;
mod config;
mod ipc;
mod llm;
mod orchestrator;
mod preprocess;
mod router;
mod secrets;
mod store;
mod telemetry;
mod trigger;

use std::sync::mpsc::sync_channel;
use std::sync::Arc;

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager,
};
use tracing::info;

use crate::capture::capturer;
use crate::config::{load_pipeline, pipeline_path};
use crate::ipc::AppState;
use crate::llm::client::LlmClient;
use crate::orchestrator::OrchestratorHandle;
use crate::store::cache::AnswerCache;
use crate::store::db::{self, MetricRow};
use crate::trigger::hotkeys::{register_hotkeys, HotkeyAction};
use crate::trigger::region::RegionController;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    telemetry::init();
    let path = pipeline_path();
    let cfg = Arc::new(
        load_pipeline(&path).unwrap_or_else(|e| panic!("load {}: {e}", path.display())),
    );
    info!(path = %path.display(), "pipeline config loaded");

    let api_key = secrets::load_api_key();
    let llm = Arc::new(api_key.and_then(|k| LlmClient::build(&cfg, k).ok()));
    let cache = Arc::new(AnswerCache::new(cfg.cache.ttl_secs));
    let (metrics_tx, metrics_rx) = sync_channel::<MetricRow>(256);
    db::spawn_metrics_writer(metrics_rx);

    if let Ok(conn) = db::open() {
        let _ = db::purge_old(&conn, cfg.db.purge_days);
    }

    let cap = capturer();
    let region = RegionController::default();

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState {
            orch: Arc::new(MutexOrch::none()),
            cfg: cfg.clone(),
            region: Arc::new(std::sync::Mutex::new(region)),
        })
        .invoke_handler(tauri::generate_handler![
            ipc::ask_followup,
            ipc::feedback,
            ipc::region_selected,
            ipc::dev_trigger,
            ipc::open_permission_settings,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let orch = orchestrator::spawn(
                handle.clone(),
                cfg.clone(),
                llm,
                cache,
                metrics_tx,
                cap,
            );
            app.state::<AppState>().set_orch(orch);

            let show_i = MenuItem::with_id(app, "show", "Show panel", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;
            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().cloned().unwrap())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "show" => {
                        if let Some(w) = app.get_webview_window("panel") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("panel") {
                            let _ = w.show();
                        }
                    }
                })
                .build(app)?;

            register_hotkeys(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

pub(crate) struct MutexOrch(pub std::sync::Mutex<Option<OrchestratorHandle>>);

impl MutexOrch {
    fn none() -> Self {
        Self(std::sync::Mutex::new(None))
    }
}


pub fn send_hotkey_action(state: &AppState, action: HotkeyAction) {
    use crate::capture::CaptureTarget;
    use crate::orchestrator::messages::OrchMsg;
    let orch = state.orch.0.lock().expect("orch lock");
    let Some(handle) = orch.as_ref() else {
        return;
    };
    match action {
        HotkeyAction::ActiveWindow => {
            let _ = handle.tx.send(OrchMsg::Trigger {
                target: CaptureTarget::ActiveWindow,
                verify: false,
            });
        }
        HotkeyAction::Display => {
            let _ = handle.tx.send(OrchMsg::Trigger {
                target: CaptureTarget::Display(0),
                verify: false,
            });
        }
        HotkeyAction::Verify => {
            let _ = handle.tx.send(OrchMsg::Trigger {
                target: CaptureTarget::Display(0),
                verify: true,
            });
        }
        HotkeyAction::Region => {
            if let Ok(mut region) = state.region.lock() {
                region.open_selector(&state.cfg);
            }
        }
    }
}