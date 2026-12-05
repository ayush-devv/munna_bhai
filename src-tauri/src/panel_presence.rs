//! Panel visibility across macOS Spaces (including other apps' green fullscreen).

use std::sync::Once;
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindow};

use crate::{ensure_panel, PANEL};

const SPACE_REASSERT_MS: &[u64] = &[0, 50, 150, 300, 600, 1200, 2000, 3500];

static STACK_MAINTAINER: Once = Once::new();

pub fn start_stack_maintainer(app: &AppHandle) {
    STACK_MAINTAINER.call_once(|| {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let ms = if crate::panel_lock::is_locked(&handle) {
                    350
                } else {
                    500
                };
                tokio::time::sleep(Duration::from_millis(ms)).await;
                let outer = handle.clone();
                let inner = outer.clone();
                let _ = outer.run_on_main_thread(move || maintain_on_main(&inner, "tick"));
            }
        });
    });
}

#[cfg(target_os = "macos")]
pub fn configure_fullscreen_overlay(window: &WebviewWindow) {
    macos::configure_overlay_window(window);
}

#[cfg(not(target_os = "macos"))]
pub fn configure_fullscreen_overlay(_window: &WebviewWindow) {}

pub fn is_on_active_space(window: &WebviewWindow) -> bool {
    #[cfg(target_os = "macos")]
    {
        return macos::is_on_active_space(window);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        true
    }
}

pub fn elevate_panel(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    macos::apply_level_and_behavior(window);
    let _ = window.set_always_on_top(true);
}

pub fn apply_space_membership(window: &WebviewWindow) {
    let locked = crate::panel_lock::is_locked(&window.app_handle());
    let _ = window.set_visible_on_all_workspaces(!locked);
    #[cfg(target_os = "macos")]
    macos::set_collection_behavior(window, locked);
    if !locked {
        let _ = window.set_visible_on_all_workspaces(true);
    }
}

pub fn apply_space_sticky(window: &WebviewWindow) {
    apply_space_membership(window);
}

pub fn apply_sticky(window: &WebviewWindow) {
    elevate_panel(window);
    apply_space_membership(window);
    #[cfg(target_os = "macos")]
    macos::configure_overlay_window(window);
}

pub fn on_active_space_changed(app: &AppHandle) {
    for &delay_ms in SPACE_REASSERT_MS {
        schedule_space_refresh(app, delay_ms);
    }
}

fn schedule_space_refresh(app: &AppHandle, delay_ms: u64) {
    let handle = app.clone();
    if delay_ms == 0 {
        let outer = handle.clone();
        let inner = outer.clone();
        let _ = outer.run_on_main_thread(move || on_active_space_changed_on_main(&inner));
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        let outer = handle.clone();
        let inner = outer.clone();
        let _ = outer.run_on_main_thread(move || on_active_space_changed_on_main(&inner));
    });
}

pub fn maintain_on_main(app: &AppHandle, reason: &'static str) {
    let locked = crate::panel_lock::is_locked(app);
    #[cfg(target_os = "macos")]
    if tauri_nspanel::ManagerExt::get_webview_panel(app, PANEL).is_ok() {
        if locked || app.get_webview_window(PANEL).and_then(|w| w.is_visible().ok()).unwrap_or(false) {
            crate::panel_nspanel::reassert_with_mode(app, reason);
        }
        return;
    }
    let Some(w) = app.get_webview_window(PANEL) else {
        return;
    };
    if !locked && !w.is_visible().unwrap_or(false) {
        return;
    }
    apply_sticky(&w);
    if locked {
        crate::panel_pin::pin_geometry(app, &w);
    }
    let _ = w.show();
}

pub fn on_active_space_changed_on_main(app: &AppHandle) {
    maintain_on_main(app, "space_refresh");
}

pub fn reassert_presence_on_main(app: &AppHandle) {
    ensure_panel(app);
    on_active_space_changed_on_main(app);
}

pub fn bring_panel_forward_if_visible(app: &AppHandle) {
    let outer = app.clone();
    let inner = outer.clone();
    let _ = outer.run_on_main_thread(move || maintain_on_main(&inner, "app_activated"));
}

#[cfg(feature = "proctor-lab")]
pub fn restore_lab_stealth(window: &WebviewWindow) {
    let _ = window.set_visible_on_all_workspaces(false);
    #[cfg(target_os = "macos")]
    macos::clear_cross_space(window);
}

#[cfg(target_os = "macos")]
pub fn install_workspace_observers(app: &AppHandle) {
    macos::install_observers(app);
}

#[cfg(not(target_os = "macos"))]
pub fn install_workspace_observers(_app: &AppHandle) {}

#[cfg(target_os = "macos")]
mod macos {
    use std::ptr::NonNull;
    use std::sync::Once;

    use block2::RcBlock;
    use objc2_app_kit::{
        NSMainMenuWindowLevel, NSWindow, NSWindowCollectionBehavior, NSWindowLevel,
        NSWindowStyleMask, NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification,
        NSWorkspaceDidActivateApplicationNotification,
        NSWorkspaceDidUnhideApplicationNotification,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
    use tauri::{Manager, WebviewWindow};
    use tracing::{info, warn};

    const PANEL_LEVEL: NSWindowLevel = NSMainMenuWindowLevel + 1;

    static INSTALL: Once = Once::new();

    fn pinned_behavior() -> NSWindowCollectionBehavior {
        NSWindowCollectionBehavior::MoveToActiveSpace
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle
    }

    fn roaming_behavior() -> NSWindowCollectionBehavior {
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle
    }

    pub fn is_on_active_space(window: &WebviewWindow) -> bool {
        let Ok(ptr) = window.ns_window() else {
            return true;
        };
        if ptr.is_null() {
            return true;
        }
        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
        ns.isOnActiveSpace()
    }

    pub fn configure_overlay_window(window: &WebviewWindow) {
        let Ok(ptr) = window.ns_window() else {
            return;
        };
        if ptr.is_null() {
            return;
        }
        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
        let mut mask = ns.styleMask();
        mask |= NSWindowStyleMask::NonactivatingPanel;
        mask |= NSWindowStyleMask::UtilityWindow;
        ns.setStyleMask(mask);
        ns.setHidesOnDeactivate(false);
        ns.setLevel(PANEL_LEVEL);
    }

    pub fn set_collection_behavior(window: &WebviewWindow, locked: bool) {
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.setCollectionBehavior(if locked {
                    pinned_behavior()
                } else {
                    roaming_behavior()
                });
                ns.setHidesOnDeactivate(false);
            }
        }
    }

    pub fn apply_level_and_behavior(window: &WebviewWindow) {
        let locked = crate::panel_lock::is_locked(&window.app_handle());
        configure_overlay_window(window);
        set_collection_behavior(window, locked);
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.setLevel(PANEL_LEVEL);
            }
        }
    }

    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    static LAST_JOIN_ATTEMPT: Mutex<Option<Instant>> = Mutex::new(None);

    fn frontmost_bundle() -> Option<String> {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()?
            .bundleIdentifier()
            .map(|s| s.to_string())
    }

    pub fn ensure_on_active_fullscreen_space(window: &WebviewWindow) {
        let locked = crate::panel_lock::is_locked(&window.app_handle());
        if !locked {
            return;
        }
        {
            let mut last = LAST_JOIN_ATTEMPT.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            if last
                .map(|t| now.duration_since(t) < Duration::from_secs(2))
                .unwrap_or(false)
            {
                return;
            }
            *last = Some(now);
        }
        let Ok(ptr) = window.ns_window() else {
            return;
        };
        if ptr.is_null() {
            return;
        }
        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
        if ns.isOnActiveSpace() {
            return;
        }
        warn!(
            label = %window.label(),
            "presence: panel not on active Space; running fullscreen join"
        );
        configure_overlay_window(window);
        ns.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        ns.orderFrontRegardless();
        ns.setCollectionBehavior(pinned_behavior());
        ns.setLevel(PANEL_LEVEL);
        ns.setHidesOnDeactivate(false);
        ns.orderFrontRegardless();
        if ns.isOnActiveSpace() {
            info!(label = %window.label(), "presence: panel joined active fullscreen Space");
        } else {
            let behavior = ns.collectionBehavior().0;
            let visible = ns.isVisible();
            let front = frontmost_bundle().unwrap_or_else(|| "?".into());
            warn!(
                label = %window.label(),
                behavior,
                visible,
                frontmost = %front,
                "presence: join failed — isOnActiveSpace still false (panel on another Space; z-order cannot fix)"
            );
        }
    }

    pub fn clear_cross_space(window: &WebviewWindow) {
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                let mut b = ns.collectionBehavior();
                b.remove(NSWindowCollectionBehavior::CanJoinAllSpaces);
                b.remove(NSWindowCollectionBehavior::MoveToActiveSpace);
                b.remove(NSWindowCollectionBehavior::FullScreenAuxiliary);
                ns.setCollectionBehavior(b);
            }
        }
    }

    pub fn order_front(window: &WebviewWindow) {
        apply_level_and_behavior(window);
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.orderFront(None);
            }
        }
    }

    pub fn order_front_regardless(window: &WebviewWindow) {
        apply_level_and_behavior(window);
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.orderFrontRegardless();
            }
        }
    }

    pub fn install_observers(app: &tauri::AppHandle) {
        INSTALL.call_once(|| {
            let space_app = app.clone();
            let space_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    crate::panel_nspanel::note_workspace_activated_app(running.processIdentifier());
                }
                super::on_active_space_changed(&space_app);
            });
            unsafe {
                subscribe_global(NSWorkspaceActiveSpaceDidChangeNotification, space_block);
            }
            let act_app = app.clone();
            let act_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    let pid = running.processIdentifier();
                    crate::panel_nspanel::note_workspace_activated_app(pid);
                }
                super::bring_panel_forward_if_visible(&act_app);
            });
            unsafe {
                subscribe_global(NSWorkspaceDidActivateApplicationNotification, act_block);
            }
            let unhide_app = app.clone();
            let unhide_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    crate::panel_nspanel::note_workspace_activated_app(running.processIdentifier());
                }
                super::bring_panel_forward_if_visible(&unhide_app);
            });
            unsafe {
                subscribe_global(NSWorkspaceDidUnhideApplicationNotification, unhide_block);
            }
        });
    }

    fn subscribe_global(
        name: &'static objc2_foundation::NSNotificationName,
        block: RcBlock<dyn Fn(NonNull<NSNotification>)>,
    ) {
        let center = NSNotificationCenter::defaultCenter();
        unsafe {
            let _observer = center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                Some(&NSOperationQueue::mainQueue()),
                &block,
            );
        }
    }
}
