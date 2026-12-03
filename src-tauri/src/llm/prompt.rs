use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

use crate::config::PipelineConfig;
use crate::preprocess::{OcrText, Prepared};
use crate::store::session::Turn;

/// Build Anthropic Messages API body (non-streaming fields included for tests).
pub fn build_messages_body(
    cfg: &PipelineConfig,
    prepared: &Prepared,
    history: &[Turn],
    user_note: &str,
    model: &str,
    stream: bool,
) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    for t in history {
        messages.push(json!({
            "role": "user",
            "content": format!(
                "Prior READ: {}\nOCR: {}\nAssistant answer: {}",
                t.read_line, t.ocr_text, t.answer
            )
        }));
    }

    let ocr_hint = prepared
        .ocr
        .as_ref()
        .map(|OcrText(s)| s.as_str())
        .unwrap_or("");
    let b64 = STANDARD.encode(&prepared.webp);
    let user_content = vec![
        json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": "image/webp",
                "data": b64,
            }
        }),
        json!({
            "type": "text",
            "text": format!(
                "OCR hint:\n<ocr>{ocr_hint}</ocr>\nUser note: {user_note}"
            )
        }),
    ];
    messages.push(json!({ "role": "user", "content": user_content }));

    json!({
        "model": model,
        "max_tokens": 1024,
        "stream": stream,
        "system": [{
            "type": "text",
            "text": cfg.prompt.system,
            "cache_control": { "type": "ephemeral" }
        }],
        "messages": messages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use crate::config::{
        AnthropicConfig, CacheConfig, DbConfig, PipelineConfig, PreprocessConfig, PromptConfig,
        RouterConfig, TierConfig, TierModel, TimeoutConfig,
    };
    use crate::preprocess::Prepared;

    fn cfg() -> PipelineConfig {
        PipelineConfig {
            anthropic: AnthropicConfig {
                base_url: "https://api.anthropic.com".into(),
            },
            tier: TierConfig {
                fast: TierModel {
                    model: "claude-haiku".into(),
                },
                balanced: TierModel {
                    model: "sonnet".into(),
                },
                deep: TierModel {
                    model: "opus".into(),
                },
            },
            preprocess: PreprocessConfig {
                max_edge_px: 1568,
                webp_quality: 85.0,
                ocr_timeout_ms: 80,
            },
            router: RouterConfig {
                ocr_code_min_braces: 1,
                word_count_balanced: 400,
                escalate_phrases: vec![],
            },
            timeouts: TimeoutConfig {
                request_total_ms: 20000,
                llm_retry_max: 3,
            },
            prompt: PromptConfig {
                system: "You are a screen assistant.".into(),
            },
            cache: CacheConfig { ttl_secs: 1800 },
            db: DbConfig { purge_days: 7 },
        }
    }

    #[test]
    fn snapshot_shape() {
        let p = Prepared {
            webp: Bytes::from_static(b"webp"),
            ocr: None,
            hash: 1,
            dims: (10, 10),
        };
        let body = build_messages_body(&cfg(), &p, &[], "", "claude-haiku", true);
        assert_eq!(body["stream"], true);
        assert!(body["messages"].is_array());
    }
}