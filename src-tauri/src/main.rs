// Prevents additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--check-screen-capture") {
        #[cfg(target_os = "macos")]
        {
            #[link(name = "CoreGraphics", kind = "framework")]
            extern "C" {
                fn CGPreflightScreenCaptureAccess() -> bool;
            }
            // SAFETY: no-args CoreGraphics API.
            println!("{}", unsafe { CGPreflightScreenCaptureAccess() });
            return;
        }
        #[cfg(not(target_os = "macos"))]
        {
            println!("true");
            return;
        }
    }
    screen_assistant_lib::macos_policy::init_before_tauri();
    screen_assistant_lib::run();
}