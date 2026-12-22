//! Convert the answer panel to a true NSPanel (required for foreign-app green fullscreen).

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// Last frontmost app that is not Screen Assistant (set from NSWorkspace activate).
static FOREIGN_FOCUS_PID: AtomicI32 = AtomicI32::new(0);

#[cfg(target_os = "macos")]
pub fn note_workspace_activated_app(pid: i32) {
    let ours = std::process::id() as i32;
    if pid == ours {
        FOREIGN_FOCUS_PID.store(0, Ordering::SeqCst);
    } else {
        FOREIGN_FOCUS_PID.store(pid, Ordering::SeqCst);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn note_workspace_activated_app(_pid: i32) {}

fn need_side_overlay() -> bool {
    FOREIGN_FOCUS_PID.load(Ordering::SeqCst) != 0 || frontmost_is_foreign()
}


use std::sync::Mutex;
use std::time::{Duration, Instant};

static PANEL_STYLE_APPLIED: AtomicBool = AtomicBool::new(false);

use tauri::{AppHandle, Manager};
use tauri_nspanel::{
    catch_style_mask_exception, tauri_panel, CollectionBehavior, ManagerExt, Panel,
    PanelBuilder, PanelLevel, StyleMask, WebviewWindowExt,
};
use tracing::{info, warn};

use crate::{dev_ui, lab_stealth, panel_lock, panel_pin, PANEL, PANEL_HUD};

static SWIZZLE_ATTEMPTED: AtomicBool = AtomicBool::new(false);

tauri_panel! {
    panel!(AssistantPanel {
        config: {
            can_become_key_window: false,
            can_become_main_window: false,
        }
    })
}

fn pinned_level() -> i64 {
    // Above zoom-maximized app windows; still below menu bar+1 on some setups.
    PanelLevel::ScreenSaver.value()
}

fn pinned_behavior() -> CollectionBehavior {
    // CanJoinAllSpaces + MoveToActiveSpace: required for foreign-app green fullscreen.
    CollectionBehavior::new()
        .can_join_all_spaces()
        .move_to_active_space()
        .full_screen_auxiliary()
        .ignores_cycle()
}

fn roaming_behavior() -> CollectionBehavior {
    CollectionBehavior::new()
        .can_join_all_spaces()
        .full_screen_auxiliary()
        .ignores_cycle()
}

fn style_nonactivating() -> StyleMask {
    StyleMask::new()
        .nonactivating_panel()
        .utility_window()
}


/// Which webview label receives orchestrator UI events (HUD when it owns the active Space).
pub fn panel_ui_label(app: &AppHandle) -> &'static str {
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        if hud.is_visible() {
            return PANEL_HUD;
        }
    }
    PANEL
}


/// Release `.app` uses bundled `panel/index.html`; NSPanel PanelBuilder often shows a blank webview with the asset protocol.
pub fn bundled_release_panel() -> bool {
    !cfg!(debug_assertions)
}

pub fn ensure_nspanel(app: &AppHandle) {
    if bundled_release_panel() {
        return;
    }
    if app.get_webview_panel(PANEL).is_ok() {
        return;
    }
    if app.get_webview_window(PANEL).is_some() {
        if convert_webview_to_panel(app).is_ok() && app.get_webview_panel(PANEL).is_ok() {
            info!("panel-nspanel: swizzled existing webview to NSPanel");
            return;
        }
        teardown_panel(app);
    }
    if app.get_webview_window(PANEL).is_some() {
        warn!("panel-nspanel: panel label still in use; skipping PanelBuilder");
        return;
    }
    build_native_panel(app);
}

pub fn convert_webview_to_panel(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_panel(PANEL).is_ok() {
        return Ok(());
    }
    let Some(window) = app.get_webview_window(PANEL) else {
        return Ok(());
    };
    let panel = window.to_panel::<AssistantPanel>()?;
    let _ = panel;
    info!("panel-nspanel: swizzled WebviewWindow -> NSPanel");
    Ok(())
}

pub fn apply_panel_presence(app: &AppHandle, panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let locked = panel_lock::is_locked(app);
    let behavior = if locked {
        pinned_behavior()
    } else {
        roaming_behavior()
    };
    panel.set_hides_on_deactivate(false);
    panel.set_becomes_key_only_if_needed(true);
    panel.set_level(pinned_level());
    panel.set_collection_behavior(behavior.into());
}

pub fn reassert(app: &AppHandle) {
    reassert_with_mode(app, "tick");
}

pub fn reassert_with_mode(app: &AppHandle, reason: &'static str) {
    let Ok(panel) = app.get_webview_panel(PANEL) else {
        ensure_nspanel(app);
        return;
    };
    recreate_on_active_space_if_needed(app, reason);
    let locked = panel_lock::is_locked(app);
    if !locked {
        destroy_fullscreen_hud(app);
    }
    let hud_showing = app
        .get_webview_panel(PANEL_HUD)
        .map(|h| h.is_visible())
        .unwrap_or(false);
    if !panel.is_visible() && !hud_showing {
        panel.show();
    }
    if locked {
        if reason != "tick" && !panel.as_panel().isOnActiveSpace() {
            join_fullscreen_space(&panel);
        } else if reason == "tick" && !panel.as_panel().isOnActiveSpace() {
            // Rate-limited join attempt on tick (see LAST_JOIN).
            try_join_on_tick(&panel);
        }
        if let Some(w) = panel.to_window() {
            panel_pin::pin_geometry(app, &w);
        }
        if reason == "tick" {
            apply_panel_presence(app, &panel);
            if !frontmost_is_foreign() {
                refresh_pinned_level(&panel);
            }
        }
        if reason != "tick" {
            apply_panel_presence(app, &panel);
            join_fullscreen_space(&panel);
            if !need_side_overlay() && panel.as_panel().isOnActiveSpace() {
                bump_pinned_above_apps(&panel);
            }
        }
    } else if reason != "tick" {
        apply_panel_presence(app, &panel);
        panel.order_front_regardless();
    }
    if locked {
        sync_fullscreen_hud(app, &panel, reason);
        ensure_pinned_surface(app, &panel);
        if need_side_overlay() || !panel.as_panel().isOnActiveSpace() {
            if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
                if hud.is_visible() {
                    if !hud.as_panel().isOnActiveSpace() {
                        join_fullscreen_space(&hud);
                    }
                    refresh_pinned_level(&hud);
                    if reason != "tick" {
                        bump_pinned_above_apps(&hud);
                    } else {
                        bump_maximize_if_due(&hud);
                    }
                }
            }
        }
    }
}



pub fn teardown_panel(app: &AppHandle) {
    destroy_fullscreen_hud(app);
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        let _ = hud;
    }
    if let Ok(panel) = app.get_webview_panel(PANEL) {
        panel.hide();
        if let Some(w) = panel.to_window() {
            let _ = w.close();
        }
    }
    let _ = app.remove_webview_panel(PANEL);
    if let Some(w) = app.get_webview_window(PANEL) {
        let _ = w.close();
    }
}

fn build_native_panel(app: &AppHandle) {
    let locked = panel_lock::is_locked(app);
    let behavior = if locked {
        pinned_behavior()
    } else {
        roaming_behavior()
    };
    match PanelBuilder::<_, AssistantPanel>::new(app, PANEL)
        .url(dev_ui::panel_url())
        .title("Navigate")
        .size(tauri::Size::Logical(tauri::LogicalSize {
            width: 440.0,
            height: 640.0,
        }))
        .resizable(false)
        .floating(true)
        .hides_on_deactivate(false)
        .no_activate(true)
        .becomes_key_only_if_needed(true)
        .level(PanelLevel::ScreenSaver)
        .add_style_mask(style_nonactivating())
        .collection_behavior(behavior)
        .build()
    {
        Ok(panel) => {
            if let Some(w) = panel.to_window() {
                lab_stealth::harden_window(&w);
                panel_pin::pin_panel_to_primary(app, &w);
            }
            apply_panel_presence(app, &panel);
            join_fullscreen_space(&panel);
            panel.show();
            bump_pinned_above_apps(&panel);
            info!("panel-nspanel: native NSPanel built (no swizzle)");
        }
        Err(e) => warn!(%e, "panel-nspanel: native PanelBuilder failed"),
    }
}

/// macOS setup: only PanelBuilder path (green fullscreen needs real NSPanel from birth).
pub fn bootstrap_from_scratch(app: &AppHandle) {
    teardown_panel(app);
    if bundled_release_panel() {
        crate::ensure_panel(app);
        return;
    }
    build_native_panel(app);
}

static LAST_SPACE_REBUILD: Mutex<Option<Instant>> = Mutex::new(None);

pub fn recreate_on_active_space_if_needed(app: &AppHandle, reason: &'static str) {
    if !panel_lock::is_locked(app) {
        return;
    }
  if reason != "space_refresh" && reason != "app_activated" && reason != "tick" {
        return;
    }
    let mut last = LAST_SPACE_REBUILD.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_millis(500))
        .unwrap_or(false)
    {
        return;
    }

    let panel_visible = app
        .get_webview_panel(PANEL)
        .map(|p| p.is_visible())
        .unwrap_or(false);
    let hud_visible = app
        .get_webview_panel(PANEL_HUD)
        .map(|h| h.is_visible())
        .unwrap_or(false);
    let on_active = app
        .get_webview_panel(PANEL)
        .map(|p| p.as_panel().isOnActiveSpace())
        .unwrap_or(false);

    // Minimize → maximize again: often same Space but panel was ordered out.
    if (reason == "app_activated" || reason == "tick") && !panel_visible && !hud_visible {
        *last = Some(now);
        info!("panel-nspanel: restoring pinned panel after hide (minimize/maximize)");
        if let Ok(panel) = app.get_webview_panel(PANEL) {
            apply_panel_presence(app, &panel);
            panel.show();
            join_fullscreen_space(&panel);
            bump_pinned_above_apps(&panel);
        } else {
            build_native_panel(app);
        }
        return;
    }

    if reason != "space_refresh" {
        return;
    }
    if on_active && (panel_visible || hud_visible) {
        return;
    }
    *last = Some(now);
    info!("panel-nspanel: green fullscreen Space — rebuilding panel on active tile");
    teardown_panel(app);
    build_native_panel(app);
}


static LAST_JOIN: Mutex<Option<Instant>> = Mutex::new(None);

static LAST_MAXIMIZE_BUMP: Mutex<Option<Instant>> = Mutex::new(None);

fn refresh_pinned_level(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    panel.set_level(pinned_level());
    panel.set_hides_on_deactivate(false);
}

/// orderFrontRegardless can steal key focus; use only on Space/app changes or rate-limited maximize.
fn bump_pinned_above_apps(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    refresh_pinned_level(panel);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
}

fn bump_maximize_if_due(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let mut last = LAST_MAXIMIZE_BUMP.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_millis(900))
        .unwrap_or(false)
    {
        refresh_pinned_level(panel);
        return;
    }
    *last = Some(now);
    bump_pinned_above_apps(panel);
}

fn try_join_on_tick(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let mut last = LAST_JOIN.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_secs(2))
        .unwrap_or(false)
    {
        return;
    }
    *last = Some(now);
    join_fullscreen_space(panel);
}

fn release_keyboard_if_key(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    if panel.as_panel().isKeyWindow() {
        panel.resign_key_window();
    }
}

pub fn join_fullscreen_space(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    if panel.as_panel().isOnActiveSpace() {
        return;
    }
    warn!("panel-nspanel: off active Space; fullscreen join dance");
    let join = CollectionBehavior::new()
        .can_join_all_spaces()
        .move_to_active_space()
        .full_screen_auxiliary();
    panel.set_collection_behavior(join.into());
    panel.order_front_regardless();
    let ns = panel.as_panel();
    if ns.isOnActiveSpace() {
        panel.set_collection_behavior(pinned_behavior().into());
        info!("panel-nspanel: joined active fullscreen Space");
    } else {
        // Stay joinable until a later tick/HUD can land on the fullscreen tile.
        panel.set_collection_behavior(join.into());
        warn!(
            visible = ns.isVisible(),
            behavior = ns.collectionBehavior().0,
            on_active = ns.isOnActiveSpace(),
            "panel-nspanel: still not on active Space after join dance"
        );
    }
    panel.set_hides_on_deactivate(false);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
}

fn our_bundle_id() -> String {
    use objc2_foundation::NSBundle;
    NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|s| s.to_string())
        .unwrap_or_else(|| "com.screenassistant.app".to_string())
}

fn frontmost_is_foreign() -> bool {
    use objc2_app_kit::NSWorkspace;
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return false;
    };
    let bid = app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default();
    let ours = our_bundle_id();
    !bid.is_empty() && bid != ours
}

fn sync_fullscreen_hud(
    app: &AppHandle,
    main: &tauri_nspanel::PanelHandle<tauri::Wry>,
    reason: &'static str,
) {
    let show_hud = need_side_overlay() || !main.as_panel().isOnActiveSpace();
    if !show_hud {
        destroy_fullscreen_hud(app);
        if !main.is_visible() {
            main.show();
            refresh_pinned_level(main);
        }
        return;
    }
    // Foreign app frontmost while pinned: use PanelBuilder HUD (swizzled main cannot stay above maximize).
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        if !hud.as_panel().isOnActiveSpace() {
            join_fullscreen_space(&hud);
        }
        if let Some(w) = hud.to_window() {
            panel_pin::pin_geometry(app, &w);
        }
        hud.show();
        bump_pinned_above_apps(&hud);
        main.hide();
        return;
    }
    info!(
        ours = %our_bundle_id(),
        "panel-nspanel: spawning panel-hud (green fullscreen / foreign app while pinned)"
    );
    match PanelBuilder::<_, AssistantPanel>::new(app, PANEL_HUD)
        .url(dev_ui::panel_url())
        .title("Navigate")
        .size(tauri::Size::Logical(tauri::LogicalSize {
            width: 440.0,
            height: 640.0,
        }))
        .resizable(false)
        .floating(true)
        .hides_on_deactivate(false)
        .no_activate(true)
        .becomes_key_only_if_needed(true)
        .level(PanelLevel::ScreenSaver)
        .add_style_mask(style_nonactivating())
        .collection_behavior(pinned_behavior())
        .build()
    {
        Ok(hud) => {
            if let Some(w) = hud.to_window() {
                lab_stealth::harden_window(&w);
                panel_pin::pin_geometry(app, &w);
            }
            join_fullscreen_space(&hud);
            hud.show();
            bump_pinned_above_apps(&hud);
            main.hide();
            info!("panel-nspanel: panel-hud created (foreign frontmost)");
        }
        Err(e) => {
            warn!(%e, "panel-nspanel: panel-hud build failed; falling back to main panel");
            main.show();
            bump_pinned_above_apps(main);
        }
    }
}

pub fn destroy_fullscreen_hud(app: &AppHandle) {
    if app.get_webview_panel(PANEL_HUD).is_err() {
        return;
    }
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        hud.hide();
        if let Some(w) = hud.to_window() {
            let _ = w.close();
        }
    }
    let _ = app.remove_webview_panel(PANEL_HUD);
    if let Ok(main) = app.get_webview_panel(PANEL) {
        if !main.is_visible() {
            main.show();
            join_fullscreen_space(&main);
            main.order_front_regardless();
        }
    }
    info!("panel-nspanel: panel-hud destroyed");
}
fn ensure_pinned_surface(app: &AppHandle, main: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    if !panel_lock::is_locked(app) {
        return;
    }
    let hud = app
        .get_webview_panel(PANEL_HUD)
        .map(|h| h.is_visible())
        .unwrap_or(false);
    if hud {
        return;
    }
    if !main.is_visible() {
        main.show();
    }
    join_fullscreen_space(main);
    refresh_pinned_level(main);
    bump_maximize_if_due(main);
}
