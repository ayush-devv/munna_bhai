use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::config::PipelineConfig;

#[derive(Default)]
pub struct RegionController {
    open: bool,
}

impl RegionController {
    pub fn open_selector(&mut self, _cfg: &PipelineConfig) {
        if self.open {
            return;
        }
        self.open = true;
    }

    pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
        if app.get_webview_window("selector").is_some() {
            return Ok(());
        }
        let url = if cfg!(debug_assertions) {
            WebviewUrl::External("http://localhost:5174".parse().expect("selector url"))
        } else {
            WebviewUrl::App("selector/index.html".into())
        };
        let w = WebviewWindowBuilder::new(app, "selector", url)
            .fullscreen(true)
            .decorations(false)
            .always_on_top(true)
            .build()?;
        let _ = w.show();
        Ok(())
    }

    pub fn close_selector(app: &AppHandle) {
        if let Some(w) = app.get_webview_window("selector") {
            let _ = w.close();
        }
    }
}