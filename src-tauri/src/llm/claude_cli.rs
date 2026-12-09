//! Backend that answers through the locally installed Claude Code CLI (`claude -p`).
//!
//! Claude Code handles its own login (your Claude subscription); this app never sees or
//! handles that token. Each request runs one `claude -p` process:
//! - input: one `stream-json` user message (image block + text) on stdin
//! - output: `stream-json` events on stdout; text deltas come from `stream_event` lines
//!
//! The process runs in an empty temp directory with `--setting-sources project`, so no
//! CLAUDE.md, user hooks, MCP servers or tools are loaded: it is a plain model call.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use super::{LlmBackend, LlmError, LlmRequest, TokenEvent, Usage};
use crate::config::PipelineConfig;

pub struct ClaudeCliBackend {
    bin: PathBuf,
    extra_args: Vec<String>,
    /// Max wait for the first stdout line (CLI start-up + auth) and between later lines.
    first_line: Duration,
    idle: Duration,
}

impl ClaudeCliBackend {
    pub fn new(cfg: &PipelineConfig, bin: PathBuf) -> Self {
        Self {
            bin,
            extra_args: cfg.backend.claude_extra_args.clone(),
            first_line: Duration::from_millis(cfg.timeouts.request_total_ms),
            idle: Duration::from_millis(cfg.timeouts.stream_idle_ms),
        }
    }

    fn args(&self, model: &str, system: &str) -> Vec<String> {
        let mut a: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--setting-sources",
            "project",
            "--strict-mcp-config",
            "--tools",
            "",
            "--disallowedTools",
            "mcp__*",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--max-turns",
            "1",
            "--model",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        a.push(model.to_string());
        a.push("--system-prompt".into());
        a.push(system.to_string());
        a.extend(self.extra_args.iter().cloned());
        a
    }
}

/// Finds the `claude` executable: an explicit config path, then `PATH`, then the usual
/// install locations (a GUI-launched app on macOS doesn't inherit the shell's `PATH`).
pub fn find_claude(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = configured.filter(|p| !p.trim().is_empty()) {
        let p = expand_home(p);
        return p.is_file().then_some(p);
    }
    let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("claude"))
                .collect()
        })
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        candidates.push(home.join(".local/bin/claude"));
        candidates.push(home.join(".claude/local/claude"));
        candidates.push(home.join(".npm-global/bin/claude"));
    }
    candidates.push("/opt/homebrew/bin/claude".into());
    candidates.push("/usr/local/bin/claude".into());
    candidates.into_iter().find(|p| p.is_file())
}

fn expand_home(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(p),
    }
}

/// Turns a Messages API body into (system, one user message's content blocks).
/// `stream-json` input takes user messages only, so earlier turns become a text transcript;
/// image blocks are kept as images.
pub fn flatten_body(body: &Value) -> (String, Vec<Value>) {
    let system = body["system"].as_str().unwrap_or_default().to_string();
    let msgs = body["messages"].as_array().cloned().unwrap_or_default();
    let last = msgs.len().saturating_sub(1);
    let mut blocks: Vec<Value> = Vec::new();
    for (i, m) in msgs.iter().enumerate() {
        let role = if m["role"] == "assistant" {
            "Assistant"
        } else {
            "User"
        };
        let label = |t: &str| {
            if i == last {
                t.to_string()
            } else {
                format!("[Earlier turn — {role}]\n{t}")
            }
        };
        match &m["content"] {
            Value::String(t) => blocks.push(json!({ "type": "text", "text": label(t) })),
            Value::Array(parts) => {
                for p in parts {
                    match p["type"].as_str() {
                        Some("image") => {
                            blocks.push(json!({ "type": "image", "source": p["source"] }))
                        }
                        Some("text") => blocks.push(json!({
                            "type": "text",
                            "text": label(p["text"].as_str().unwrap_or_default()),
                        })),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (system, blocks)
}

impl LlmBackend for ClaudeCliBackend {
    fn spawn_stream(
        &self,
        req: LlmRequest,
        cancel: CancellationToken,
    ) -> mpsc::Receiver<TokenEvent> {
        let (tx, rx) = mpsc::channel(64);
        let (system, content) = flatten_body(&req.body);
        let args = self.args(&req.model, &system);
        let bin = self.bin.clone();
        let (first_line, idle) = (self.first_line, self.idle);
        let model = req.model.clone();
        tokio::spawn(async move {
            let res = run(bin, args, content, model, first_line, idle, &tx, &cancel).await;
            if let Err(e) = res {
                let _ = tx.send(TokenEvent::Error(e)).await;
            }
        });
        rx
    }
}

#[allow(clippy::too_many_arguments)]
async fn run(
    bin: PathBuf,
    args: Vec<String>,
    content: Vec<Value>,
    model: String,
    first_line: Duration,
    idle: Duration,
    tx: &mpsc::Sender<TokenEvent>,
    cancel: &CancellationToken,
) -> Result<(), LlmError> {
    let started = Instant::now();
    // A fresh, private, empty directory per run: `--setting-sources project` loads
    // `.claude/settings.json` from the cwd, so a shared fixed path could pick up planted settings.
    let workdir = WorkDir::create()
        .map_err(|e| LlmError::Other(format!("Couldn't create a temp dir for Claude Code: {e}")))?;
    let mut child = Command::new(&bin)
        .args(&args)
        .current_dir(&workdir.0)
        // Use the Claude Code login, never an API key that happens to be in the env.
        .env_remove("ANTHROPIC_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            LlmError::Other(format!(
                "Couldn't start Claude Code ({}): {e}",
                bin.display()
            ))
        })?;

    let line = json!({
        "type": "user",
        "message": { "role": "user", "content": content },
        "parent_tool_use_id": null,
        "session_id": "",
    });
    // Write stdin from its own task: the image is often MBs, larger than the pipe buffer, and a
    // CLI that stops reading must not block cancellation. Killing the child ends the write (EPIPE).
    if let Some(mut stdin) = child.stdin.take() {
        let mut buf = serde_json::to_vec(&line).unwrap_or_default();
        buf.push(b'\n');
        tokio::spawn(async move {
            if let Err(e) = stdin.write_all(&buf).await {
                warn!(%e, "claude stdin");
            }
            // Dropping stdin closes it: one message, then the run ends.
        });
    }
    // Drain stderr continuously (keeping only the tail) so a chatty CLI never fills the pipe.
    let stderr = child
        .stderr
        .take()
        .map(|s| tokio::spawn(read_tail(s, 4096)));
    let stdout = child
        .stdout
        .take()
        .ok_or(LlmError::Other("no stdout".into()))?;
    let mut lines = BufReader::new(stdout).lines();

    let _ = tx.send(TokenEvent::Start { model }).await;
    let mut ttft_ms: Option<u64> = None;
    let mut streamed = false;
    let mut seen_line = false;
    loop {
        let wait = if seen_line { idle } else { first_line };
        let next = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.start_kill();
                return Err(LlmError::Cancelled);
            }
            r = tokio::time::timeout(wait, lines.next_line()) => r,
        };
        let line = match next {
            Err(_) => {
                let _ = child.start_kill();
                return Err(LlmError::Stalled);
            }
            Ok(Err(e)) => return Err(LlmError::Other(format!("reading Claude Code output: {e}"))),
            Ok(Ok(None)) => break,
            Ok(Ok(Some(l))) => l,
        };
        seen_line = true;
        let Ok(ev) = serde_json::from_str::<Value>(&line) else {
            debug!(line, "non-JSON line from claude");
            continue;
        };
        match ev["type"].as_str() {
            Some("stream_event") => {
                let e = &ev["event"];
                if e["type"] == "content_block_delta" && e["delta"]["type"] == "text_delta" {
                    if let Some(t) = e["delta"]["text"].as_str() {
                        ttft_ms.get_or_insert(started.elapsed().as_millis() as u64);
                        streamed = true;
                        if tx.send(TokenEvent::Delta(t.to_string())).await.is_err() {
                            let _ = child.start_kill();
                            return Ok(());
                        }
                    }
                }
            }
            // Older CLIs without partial messages: take the whole assistant text.
            Some("assistant") if !streamed => {
                let text: String = ev["message"]["content"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter(|b| b["type"] == "text")
                            .filter_map(|b| b["text"].as_str())
                            .collect()
                    })
                    .unwrap_or_default();
                if !text.is_empty() {
                    ttft_ms.get_or_insert(started.elapsed().as_millis() as u64);
                    streamed = true;
                    let _ = tx.send(TokenEvent::Delta(text)).await;
                }
            }
            Some("result") => {
                let _ = child.start_kill();
                if ev["is_error"].as_bool().unwrap_or(false) || ev["subtype"] != "success" {
                    let msg = ev["result"]
                        .as_str()
                        .or(ev["subtype"].as_str())
                        .unwrap_or("Claude Code returned an error");
                    return Err(classify(msg));
                }
                if !streamed {
                    if let Some(t) = ev["result"].as_str().filter(|t| !t.is_empty()) {
                        let _ = tx.send(TokenEvent::Delta(t.to_string())).await;
                    }
                }
                let u = &ev["usage"];
                let usage = Usage {
                    input_tokens: u["input_tokens"].as_u64().unwrap_or(0),
                    output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
                    cache_read_input_tokens: u["cache_read_input_tokens"].as_u64().unwrap_or(0),
                };
                let total_ms = started.elapsed().as_millis() as u64;
                let _ = tx
                    .send(TokenEvent::Done {
                        usage,
                        ttft_ms: ttft_ms.unwrap_or(total_ms),
                        total_ms,
                    })
                    .await;
                return Ok(());
            }
            _ => {}
        }
    }

    // stdout closed without a `result` line: report what the CLI said on stderr.
    // Bounded waits: a child that closed stdout but keeps running must not hang this task.
    let grace = Duration::from_secs(2);
    let status = match tokio::time::timeout(grace, child.wait()).await {
        Ok(s) => s.ok(),
        Err(_) => {
            let _ = child.start_kill();
            None
        }
    };
    let err = match stderr {
        Some(task) => tokio::time::timeout(grace, task)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default(),
        None => String::new(),
    };
    let tail: String = err
        .trim()
        .chars()
        .rev()
        .take(300)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Err(classify(&format!(
        "Claude Code exited ({}) without an answer{}{}",
        status
            .map(|s| s.to_string())
            .unwrap_or_else(|| "unknown".into()),
        if tail.is_empty() { "" } else { ": " },
        tail
    )))
}

/// Reads `r` to EOF, keeping only the last `keep` bytes.
async fn read_tail(mut r: impl tokio::io::AsyncRead + Unpin, keep: usize) -> String {
    let mut tail: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                tail.extend_from_slice(&buf[..n]);
                if tail.len() > keep {
                    tail.drain(..tail.len() - keep);
                }
            }
        }
    }
    String::from_utf8_lossy(&tail).into_owned()
}

/// A per-run temp directory, removed on drop.
struct WorkDir(PathBuf);

impl WorkDir {
    fn create() -> std::io::Result<Self> {
        let dir =
            std::env::temp_dir().join(format!("screen-assistant-claude-{}", uuid::Uuid::new_v4()));
        // `create_dir` (not `_all`) fails if the path already exists — it is always ours.
        std::fs::create_dir(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self(dir))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn classify(msg: &str) -> LlmError {
    let m = msg.to_lowercase();
    if m.contains("not logged in")
        || m.contains("/login")
        || m.contains("authentication")
        || m.contains("oauth")
        || m.contains("invalid api key")
    {
        LlmError::Other(format!(
            "Claude Code OAuth expired/revoked — run `claude auth logout` then `claude auth login` in Terminal.app; verify with `claude -p "say ok"` before using hotkeys. ({msg})"
        ))
    } else if m.contains("rate limit") || m.contains("usage limit") || m.contains("limit reached") {
        LlmError::RateLimit
    } else if m.contains("overloaded") {
        LlmError::Overloaded
    } else {
        LlmError::Other(msg.to_string())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::config::test_config;
    use std::os::unix::fs::PermissionsExt;

    /// Writes a fake `claude` that saves its stdin + args and prints `stdout`.
    fn fake_claude(dir: &Path, stdout: &str, sleep_s: u32) -> PathBuf {
        let out = dir.join("out.jsonl");
        std::fs::write(&out, stdout).unwrap();
        let bin = dir.join("claude");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{d}/args.txt'\ncat > '{d}/stdin.json'\nsleep {sleep_s}\ncat '{o}'\n",
            d = dir.display(),
            o = out.display()
        );
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sa-cli-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn request() -> LlmRequest {
        LlmRequest {
            model: "claude-haiku-5-5".into(),
            body: json!({
                "system": "SYS",
                "messages": [
                    { "role": "user", "content": "[Earlier capture] a terminal" },
                    { "role": "assistant", "content": "old answer" },
                    { "role": "user", "content": [
                        { "type": "image", "source": { "type": "base64", "media_type": "image/webp", "data": "AAAA" },
                          "cache_control": { "type": "ephemeral" } },
                        { "type": "text", "text": "What is this?" }
                    ]}
                ]
            }),
        }
    }

    async fn collect(mut rx: mpsc::Receiver<TokenEvent>) -> Vec<TokenEvent> {
        let mut v = Vec::new();
        while let Some(e) = rx.recv().await {
            v.push(e);
        }
        v
    }

    #[tokio::test]
    async fn streams_deltas_and_usage() {
        let d = tmpdir("ok");
        let out = [
            r#"{"type":"system","subtype":"init","model":"claude-haiku-5-5"}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello"}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello","usage":{"input_tokens":12,"output_tokens":3,"cache_read_input_tokens":5}}"#,
        ]
        .join("\n");
        let bin = fake_claude(&d, &out, 0);
        let b = ClaudeCliBackend::new(&test_config(), bin);
        let evs = collect(b.spawn_stream(request(), CancellationToken::new())).await;

        let text: String = evs
            .iter()
            .filter_map(|e| match e {
                TokenEvent::Delta(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "Hello");
        assert!(matches!(evs.first(), Some(TokenEvent::Start { .. })));
        match evs.last() {
            Some(TokenEvent::Done { usage, .. }) => {
                assert_eq!(usage.input_tokens, 12);
                assert_eq!(usage.output_tokens, 3);
                assert_eq!(usage.cache_read_input_tokens, 5);
            }
            other => panic!("expected Done, got {other:?}"),
        }

        let stdin: Value = serde_json::from_str(
            std::fs::read_to_string(d.join("stdin.json"))
                .unwrap()
                .trim(),
        )
        .unwrap();
        let content = stdin["message"]["content"].as_array().unwrap();
        assert_eq!(stdin["type"], "user");
        assert!(content[0]["text"].as_str().unwrap().contains("a terminal"));
        assert!(content
            .iter()
            .any(|b| b["type"] == "image" && b["source"]["data"] == "AAAA"));
        assert_eq!(content.last().unwrap()["text"], "What is this?");

        let args = std::fs::read_to_string(d.join("args.txt")).unwrap();
        assert!(args.contains("claude-haiku-5-5"));
        assert!(args.contains("--system-prompt\nSYS"));
        assert!(args.contains("--setting-sources\nproject"));
    }

    #[tokio::test]
    async fn error_result_is_reported() {
        let d = tmpdir("err");
        let out = r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#;
        let bin = fake_claude(&d, out, 0);
        let b = ClaudeCliBackend::new(&test_config(), bin);
        let evs = collect(b.spawn_stream(request(), CancellationToken::new())).await;
        match evs.last() {
            Some(TokenEvent::Error(LlmError::Other(m))) => assert!(m.contains("isn't logged in")),
            other => panic!("expected login error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn exit_without_result_is_an_error() {
        let d = tmpdir("noresult");
        let bin = fake_claude(&d, "", 0);
        let b = ClaudeCliBackend::new(&test_config(), bin);
        let evs = collect(b.spawn_stream(request(), CancellationToken::new())).await;
        assert!(matches!(
            evs.last(),
            Some(TokenEvent::Error(LlmError::Other(_)))
        ));
    }

    #[tokio::test]
    async fn cancel_kills_the_process() {
        let d = tmpdir("cancel");
        let bin = fake_claude(&d, "", 30);
        let b = ClaudeCliBackend::new(&test_config(), bin);
        let cancel = CancellationToken::new();
        let rx = b.spawn_stream(request(), cancel.clone());
        tokio::time::sleep(Duration::from_millis(200)).await;
        let t = Instant::now();
        cancel.cancel();
        let evs = collect(rx).await;
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(evs.last(), Some(&TokenEvent::Error(LlmError::Cancelled)));
    }

    fn script(dir: &Path, body: &str) -> PathBuf {
        let bin = dir.join("claude");
        std::fs::write(&bin, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    fn big_request() -> LlmRequest {
        let mut r = request();
        // Far larger than a pipe buffer (~64 KB), so writing it blocks if nobody reads.
        r.body["messages"][2]["content"][0]["source"]["data"] = json!("A".repeat(1 << 20));
        r
    }

    #[tokio::test]
    async fn cancel_works_when_cli_never_reads_stdin() {
        let d = tmpdir("nostdin");
        let bin = script(&d, "sleep 30");
        let b = ClaudeCliBackend::new(&test_config(), bin);
        let cancel = CancellationToken::new();
        let rx = b.spawn_stream(big_request(), cancel.clone());
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
        let evs = tokio::time::timeout(Duration::from_secs(2), collect(rx))
            .await
            .expect("cancel must not wait for the stdin write");
        assert_eq!(evs.last(), Some(&TokenEvent::Error(LlmError::Cancelled)));
    }

    #[tokio::test]
    async fn chatty_stderr_does_not_block_the_answer() {
        let d = tmpdir("stderr");
        let result =
            r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","usage":{}}"#;
        // 256 KB on stderr before answering: blocks forever if stderr isn't drained.
        let bin = script(
            &d,
            &format!("cat > /dev/null\nhead -c 262144 /dev/zero | tr '\\0' x >&2\necho '{result}'"),
        );
        let b = ClaudeCliBackend::new(&test_config(), bin);
        let evs = tokio::time::timeout(
            Duration::from_secs(5),
            collect(b.spawn_stream(big_request(), CancellationToken::new())),
        )
        .await
        .expect("answer arrives");
        assert!(
            matches!(evs.last(), Some(TokenEvent::Done { .. })),
            "{evs:?}"
        );
    }

    #[tokio::test]
    async fn missing_binary_is_an_error() {
        let b = ClaudeCliBackend::new(&test_config(), "/nonexistent/claude".into());
        let evs = collect(b.spawn_stream(request(), CancellationToken::new())).await;
        assert!(
            matches!(evs.last(), Some(TokenEvent::Error(LlmError::Other(m))) if m.contains("Couldn't start"))
        );
    }

    #[test]
    fn find_claude_respects_configured_path() {
        assert_eq!(find_claude(Some("/nonexistent/claude")), None);
        let d = tmpdir("find");
        let bin = fake_claude(&d, "", 0);
        assert_eq!(find_claude(Some(bin.to_str().unwrap())), Some(bin));
    }
}
