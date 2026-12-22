//! Release `.app` serves bundled `ui/dist` over loopback HTTP (Finder cannot use Vite like `dev.sh`).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::thread;

use tauri::{AppHandle, Manager};
use tracing::{info, warn};

static ORIGIN: OnceLock<String> = OnceLock::new();

pub fn origin() -> Option<&'static str> {
    ORIGIN.get().map(|s| s.as_str())
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn safe_path(root: &Path, req_path: &str) -> Option<PathBuf> {
    let req_path = req_path.split('?').next().unwrap_or("/");
    let mut path = root.to_path_buf();
    for comp in Path::new(req_path).components() {
        match comp {
            Component::Normal(p) => path.push(p),
            Component::RootDir => {}
            _ => return None,
        }
    }
    if path.strip_prefix(root).is_err() {
        return None;
    }
    Some(path)
}

fn handle_client(mut stream: TcpStream, root: PathBuf) {
    let mut buf = [0u8; 2048];
    let n = stream.read(&mut buf).unwrap_or(0);
    if n == 0 {
        return;
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let line = req.lines().next().unwrap_or("");
    let path = line.split_whitespace().nth(1).unwrap_or("/");
    let mut file = safe_path(&root, path).filter(|p| p.is_file());
    if file.is_none() && (path == "/" || path.ends_with('/')) {
        file = safe_path(&root, "/panel/index.html");
    }
    let Some(file) = file else {
        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    };
    let Ok(bytes) = std::fs::read(&file) else {
        return;
    };
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        content_type(&file),
        bytes.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(&bytes);
}

/// Start once; serves `Resources/ui-dist` copied at bundle time.
pub fn start(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    if ORIGIN.get().is_some() {
        return;
    }
    let root = match app.path().resolve("ui-dist", tauri::path::BaseDirectory::Resource) {
        Ok(p) => p,
        Err(e) => {
            warn!(%e, "static ui: no ui-dist in Resources; use WebviewUrl::App fallback");
            return;
        }
    };
    if !root.join("panel/index.html").is_file() {
        warn!(path = %root.display(), "static ui: panel/index.html missing in bundle");
        return;
    }
    let port: u16 = std::env::var("SCREEN_ASSISTANT_STATIC_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(17_999);
    let addr = format!("127.0.0.1:{port}");
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            warn!(%e, %addr, "static ui: bind failed");
            return;
        }
    };
    let origin = format!("http://127.0.0.1:{port}");
    let _ = ORIGIN.set(origin.clone());
    info!(%origin, path = %root.display(), "static ui server for release .app");
    let root_thread = root.clone();
    thread::spawn(move || {
        for conn in listener.incoming() {
            if let Ok(stream) = conn {
                let root = root_thread.clone();
                thread::spawn(move || handle_client(stream, root));
            }
        }
    });
}
