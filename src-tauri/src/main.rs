// Prevents additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    screen_assistant_lib::macos_policy::init_before_tauri();
    screen_assistant_lib::run();
}