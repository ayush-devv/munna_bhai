//! Keep the panel visible above Chrome and across 3-finger Space swipes.

use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindow};

use crate::{ensure_panel, PANEL};

pub fn should_stick_across_spaces(app: &AppHandle) -> bool {
    crate::panel_lock::is_locked(app) || {
        #[cfg(feature = "proctor-lab")]
        {
            false
        }
        #[cfg(not(feature = "proctor-lab"))]
        {
            true
        }
    }
}

pub fn elevate_panel(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    macos::elevate_above_apps(window);
    let _ = window.set_always_on_top(true);
}

pub fn apply_space_sticky(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    macos::set_collection_behavior(window);
    let _ = window.set_visible_on_all_workspaces(true);
}

pub fn apply_sticky(window: &WebviewWindow) {
    elevate_panel(window);
    apply_space_sticky(window);
}

pub fn on_active_space_changed(app: &AppHandle) {
    for delay_ms in [0u64, 150, 400, 900] {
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

pub fn on_active_space_changed_on_main(app: &AppHandle) {
    let Some(w) = app.get_webview_window(PANEL) else {
        return;
    };
    if !w.is_visible().unwrap_or(false) {
        return;
    }
    apply_sticky(&w);
    if crate::panel_lock::is_locked(app) {
        crate::panel_pin::pin_geometry(app, &w);
    }
    let _ = w.show();
    #[cfg(target_os = "macos")]
    macos::order_front_after_space_change(&w);
}

pub fn reassert_presence_on_main(app: &AppHandle) {
    ensure_panel(app);
    on_active_space_changed_on_main(app);
}

pub fn bring_panel_forward_if_visible(app: &AppHandle) {
    let outer = app.clone();
    let inner = outer.clone();
    let _ = outer.run_on_main_thread(move || {
        let Some(w) = inner.get_webview_window(PANEL) else {
            return;
        };
        if !w.is_visible().unwrap_or(false) {
            return;
        }
        elevate_panel(&w);
        apply_space_sticky(&w);
        if crate::panel_lock::is_locked(&inner) {
            crate::panel_pin::pin_geometry(&inner, &w);
        }
        #[cfg(target_os = "macos")]
        macos::order_front(&w);
    });
}

#[cfg(feature = "proctor-lab")]
pub fn restore_lab_stealth(window: &WebviewWindow) {
    let _ = window.set_visible_on_all_workspaces(false);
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
        NSWindow, NSWindowCollectionBehavior, NSPopUpMenuWindowLevel, NSWorkspace,
        NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceDidActivateApplicationNotification,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
    use tauri::{AppHandle, WebviewWindow};

    static INSTALL: Once = Once::new();

    pub fn elevate_above_apps(window: &WebviewWindow) {
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.setLevel(NSPopUpMenuWindowLevel);
                ns.setHidesOnDeactivate(false);
                let mut behavior = ns.collectionBehavior();
                behavior.insert(NSWindowCollectionBehavior::CanJoinAllSpaces);
                behavior.insert(NSWindowCollectionBehavior::FullScreenAuxiliary);
                behavior.remove(NSWindowCollectionBehavior::MoveToActiveSpace);
                ns.setCollectionBehavior(behavior);
            }
        }
    }

    pub fn set_collection_behavior(window: &WebviewWindow) {
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                let mut behavior = ns.collectionBehavior();
                behavior.insert(NSWindowCollectionBehavior::CanJoinAllSpaces);
                behavior.insert(NSWindowCollectionBehavior::FullScreenAuxiliary);
                behavior.remove(NSWindowCollectionBehavior::MoveToActiveSpace);
                ns.setCollectionBehavior(behavior);
            }
        }
    }

    pub fn order_front(window: &WebviewWindow) {
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.orderFront(None);
            }
        }
    }

    pub fn order_front_after_space_change(window: &WebviewWindow) {
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.orderFrontRegardless();
            }
        }
    }

    pub fn install_observers(app: &AppHandle) {
        INSTALL.call_once(|| {
            let space_app = app.clone();
            let space_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                crate::panel_presence::on_active_space_changed(&space_app);
            });
            unsafe {
                subscribe(NSWorkspaceActiveSpaceDidChangeNotification, space_block);
            }
            let act_app = app.clone();
            let act_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                crate::panel_presence::bring_panel_forward_if_visible(&act_app);
            });
            unsafe {
                subscribe(NSWorkspaceDidActivateApplicationNotification, act_block);
            }
        });
    }

    fn subscribe(
        name: &'static objc2_foundation::NSNotificationName,
        block: RcBlock<dyn Fn(NonNull<NSNotification>)>,
    ) {
        let center = NSNotificationCenter::defaultCenter();
        let workspace = NSWorkspace::sharedWorkspace();
        unsafe {
            let _observer = center.addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(workspace.as_ref()),
                Some(&NSOperationQueue::mainQueue()),
                &block,
            );
        }
    }
}
