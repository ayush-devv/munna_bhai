use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

use crate::assist_mode::AssistMode;
use crate::config::PipelineConfig;
use crate::store::session::PromptContext;

pub const DEFAULT_QUESTION: &str = "Answer the most prominent question or task on screen.";

/// Builds a Messages API body.
///
/// Layout (stable prefix first, so follow-ups on the same capture hit the prompt cache):
///   system
///   [earlier captures as user/assistant text pairs]
///   user: [image (cache_control), OCR hint + first question]
///   assistant / user … follow-up exchanges on this capture
///   user: current question (only when it isn't the first exchange)
pub fn build_messages_body(
    cfg: &PipelineConfig,
    ctx: &PromptContext,
    model: &str,
    mode: AssistMode,
) -> Value {
    let mut messages: Vec<Value> = Vec::new();

    for p in &ctx.prior {
        messages.push(json!({
            "role": "user",
            "content": format!("[Earlier capture] {}", if p.read_line.is_empty() { "(screen)" } else { &p.read_line }),
        }));
        messages.push(json!({ "role": "assistant", "content": p.answer }));
    }

    let first_question = ctx
        .exchanges
        .first()
        .map(|e| e.question.as_str())
        .unwrap_or(ctx.question.as_str());
    let first_question = mode
        .profile(cfg)
        .question
        .as_deref()
        .filter(|q| !q.trim().is_empty())
        .unwrap_or(first_question);

    let mut capture_text = String::new();
    if let Some(ocr) = ctx.prepared.ocr.as_ref().filter(|o| !o.0.trim().is_empty()) {
        capture_text.push_str("OCR hint (may contain errors):\n<ocr>\n");
        capture_text.push_str(&ocr.0);
        capture_text.push_str("\n</ocr>\n");
    }
    capture_text.push_str(&question_text(first_question));

    messages.push(json!({
        "role": "user",
        "content": [
            {
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": ctx.prepared.media_type,
                    "data": STANDARD.encode(&ctx.prepared.image),
                },
                "cache_control": { "type": "ephemeral" }
            },
            { "type": "text", "text": capture_text }
        ]
    }));

    for (i, ex) in ctx.exchanges.iter().enumerate() {
        messages.push(json!({ "role": "assistant", "content": ex.answer }));
        // The question after exchange i is exchange i+1's question, or the current one.
        let next_q = ctx
            .exchanges
            .get(i + 1)
            .map(|e| e.question.as_str())
            .unwrap_or(ctx.question.as_str());
        messages.push(json!({ "role": "user", "content": question_text(next_q) }));
    }

    json!({
        "model": model,
        "max_tokens": cfg.anthropic.max_tokens,
        "stream": true,
        "system": mode.profile(cfg).system,
        "messages": messages,
    })
}

fn question_text(q: &str) -> String {
    let q = q.trim();
    if q.is_empty() {
        DEFAULT_QUESTION.to_string()
    } else {
        format!("User question: {q}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use crate::preprocess::{OcrText, Prepared};
    use crate::store::session::{Exchange, PriorSummary};
    use bytes::Bytes;

    fn ctx(exchanges: Vec<Exchange>, question: &str) -> PromptContext {
        PromptContext {
            prior: vec![PriorSummary {
                read_line: "a terminal".into(),
                answer: "old answer".into(),
            }],
            prepared: Prepared {
                image: Bytes::from_static(b"img"),
                media_type: "image/webp",
                ocr: Some(OcrText("x = 1".into())),
                hash: 7,
                dims: (10, 10),
            },
            exchanges,
            question: question.into(),
        }
    }

    fn roles(body: &Value) -> Vec<String> {
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["role"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn first_question_shape() {
        let body = build_messages_body(&test_config(), &ctx(vec![], ""), "m", AssistMode::Default);
        assert_eq!(roles(&body), ["user", "assistant", "user"]);
        let cap = &body["messages"][2]["content"];
        assert_eq!(cap[0]["type"], "image");
        assert_eq!(cap[0]["source"]["media_type"], "image/webp");
        assert_eq!(cap[0]["cache_control"]["type"], "ephemeral");
        let text = cap[1]["text"].as_str().unwrap();
        assert!(text.contains("<ocr>\nx = 1\n</ocr>"));
        assert!(text.ends_with(DEFAULT_QUESTION));
        assert_eq!(body["stream"], true);
        assert_eq!(body["model"], "m");
    }

    #[test]
    fn followups_alternate_and_end_with_user() {
        let ex = vec![
            Exchange {
                question: "".into(),
                answer: "A1".into(),
            },
            Exchange {
                question: "why?".into(),
                answer: "A2".into(),
            },
        ];
        let body = build_messages_body(&test_config(), &ctx(ex, "and then?"), "m", AssistMode::Default);
        assert_eq!(
            roles(&body),
            [
                "user",
                "assistant",
                "user",
                "assistant",
                "user",
                "assistant",
                "user"
            ]
        );
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(msgs[4]["content"], "User question: why?");
        assert_eq!(msgs[6]["content"], "User question: and then?");
        // The image turn is identical to the first-question request → cacheable prefix.
        let first = build_messages_body(&test_config(), &ctx(vec![], ""), "m", AssistMode::Default);
        assert_eq!(msgs[2], first["messages"][2]);
    }
}
