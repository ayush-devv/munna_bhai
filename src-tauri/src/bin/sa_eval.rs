//! Eval bridge: runs the app's real preprocessing (encode + OCR), router and prompt builder over
//! golden PNGs and prints one JSONL row per image:
//! `{"id","tier","reason","model","body"}` — the evals send `body` to the API unchanged.
//!
//! Usage: sa-eval --golden <dir> [--config <pipeline.toml>] [--verify]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use screen_assistant_lib::capture::RawFrame;
use screen_assistant_lib::config::{self, PipelineConfig};
use screen_assistant_lib::assist_mode::AssistMode;
use screen_assistant_lib::llm::prompt::build_messages_body;
use screen_assistant_lib::preprocess::{self, hash::frame_key};
use screen_assistant_lib::assist_mode::route_with_mode;
use screen_assistant_lib::store::session::PromptContext;
use serde_json::{json, Value};
use std::collections::HashMap;

struct Args {
    golden: PathBuf,
    config: Option<PathBuf>,
    verify: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut golden = None;
    let mut config = None;
    let mut verify = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--golden" => golden = it.next().map(PathBuf::from),
            "--config" => config = it.next().map(PathBuf::from),
            "--verify" => verify = true,
            "-h" | "--help" => {
                return Err(
                    "usage: sa-eval --golden <dir> [--config <pipeline.toml>] [--verify]".into(),
                )
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Args {
        golden: golden.ok_or("--golden <dir> is required")?,
        config,
        verify,
    })
}

fn load_config(path: Option<&Path>) -> Result<PipelineConfig, String> {
    let paths = match path {
        Some(p) => vec![p.to_path_buf()],
        None => config::candidate_paths(None, None),
    };
    config::load_first(&paths)
        .map(|(_, c)| c)
        .map_err(|e| e.to_string())
}

fn load_labels(golden: &Path) -> HashMap<String, String> {
    let path = golden.join("labels.jsonl");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return HashMap::new();
    };
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let row: Value = serde_json::from_str(line).unwrap_or(Value::Null);
        let Some(id) = row.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let mode = row.get("mode").and_then(|v| v.as_str()).unwrap_or("default");
        map.insert(id.to_string(), mode.to_string());
    }
    map
}

fn load_png(path: &Path) -> Result<RawFrame, String> {
    let img = image::open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .into_rgba8();
    let (w, h) = img.dimensions();
    Ok(RawFrame::new(img.into_raw(), w, h))
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sa-eval: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let args = parse_args()?;
    let cfg = load_config(args.config.as_deref())?;
    let mut pngs: Vec<PathBuf> = std::fs::read_dir(&args.golden)
        .map_err(|e| format!("{}: {e}", args.golden.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
        .collect();
    pngs.sort();
    if pngs.is_empty() {
        return Err(format!("no .png files in {}", args.golden.display()));
    }
    tokio::task::spawn_blocking(preprocess::ocr::warm_up)
        .await
        .map_err(|e| e.to_string())?;
    let labels = load_labels(&args.golden);
    for path in pngs {
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let frame = Arc::new(load_png(&path)?);
        let hash = frame_key(&frame.rgba, frame.width, frame.height);
        let (prepared, timings) = preprocess::prepare(frame, hash, &cfg.preprocess)
            .await
            .map_err(|e| format!("{id}: {e}"))?;
        let mode = labels
            .get(&id)
            .map(|s| AssistMode::from_label(s))
            .unwrap_or(AssistMode::Default);
        let (tier, reason) = route_with_mode(&prepared, args.verify, &cfg, mode);
        let model = tier.model(&cfg).to_string();
        let ocr_words = prepared
            .ocr
            .as_ref()
            .map(|o| o.0.split_whitespace().count())
            .unwrap_or(0);
        let ctx = PromptContext {
            prior: vec![],
            prepared,
            exchanges: vec![],
            question: String::new(),
        };
        let body = build_messages_body(&cfg, &ctx, &model, mode);
        let row = json!({
            "id": id,
            "mode": mode.label(),
            "tier": format!("{tier:?}"),
            "reason": reason,
            "model": model,
            "ocr_words": ocr_words,
            "encode_ms": timings.encode_ms,
            "ocr_ms": timings.ocr_ms,
            "body": body,
        });
        println!("{row}");
    }
    Ok(())
}
