use crate::config::{PipelineConfig, RouterConfig};
use crate::preprocess::{OcrText, Prepared};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Fast,
    Balanced,
    Deep,
}

impl Tier {
    pub fn model<'a>(&self, cfg: &'a PipelineConfig) -> &'a str {
        match self {
            Tier::Fast => &cfg.tier.fast.model,
            Tier::Balanced => &cfg.tier.balanced.model,
            Tier::Deep => &cfg.tier.deep.model,
        }
    }

    pub fn escalate(self) -> Self {
        match self {
            Tier::Fast => Tier::Balanced,
            Tier::Balanced => Tier::Deep,
            Tier::Deep => Tier::Deep,
        }
    }
}

pub fn route(p: &Prepared, verify: bool, cfg: &PipelineConfig) -> Tier {
    if verify {
        return Tier::Deep;
    }
    if looks_like_code(p.ocr.as_ref(), &cfg.router) {
        return Tier::Balanced;
    }
    if word_count(p.ocr.as_ref()) >= cfg.router.word_count_balanced {
        return Tier::Balanced;
    }
    if is_dense_image(p) {
        return Tier::Balanced;
    }
    Tier::Fast
}

fn looks_like_code(ocr: Option<&OcrText>, router: &RouterConfig) -> bool {
    let Some(OcrText(text)) = ocr else {
        return false;
    };
    let braces = text.matches('{').count() + text.matches('}').count();
    braces >= router.ocr_code_min_braces as usize
        || text.contains("fn ")
        || text.contains("function ")
        || text.contains("class ")
}

fn word_count(ocr: Option<&OcrText>) -> u32 {
    ocr.map(|OcrText(t)| t.split_whitespace().count() as u32)
        .unwrap_or(0)
}

fn is_dense_image(p: &Prepared) -> bool {
    let (w, h) = p.dims;
    let pixels = w.saturating_mul(h);
    let few_words = word_count(p.ocr.as_ref()) < 30;
    few_words && pixels > 1_500_000
}

pub fn should_escalate(answer: &str, cfg: &PipelineConfig) -> bool {
    cfg.router
        .escalate_phrases
        .iter()
        .any(|p| answer.to_lowercase().contains(&p.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use crate::config::{
        AnthropicConfig, CacheConfig, DbConfig, PipelineConfig, PreprocessConfig, PromptConfig,
        RouterConfig, TierConfig, TierModel, TimeoutConfig,
    };

    fn test_cfg() -> PipelineConfig {
        PipelineConfig {
            anthropic: AnthropicConfig {
                base_url: "https://api.anthropic.com".into(),
            },
            tier: TierConfig {
                fast: TierModel {
                    model: "haiku".into(),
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
                escalate_phrases: vec!["unclear".into()],
            },
            timeouts: TimeoutConfig {
                request_total_ms: 20000,
                llm_retry_max: 3,
            },
            prompt: PromptConfig {
                system: "sys".into(),
            },
            cache: CacheConfig { ttl_secs: 1800 },
            db: DbConfig { purge_days: 7 },
        }
    }

    #[test]
    fn verify_forces_deep() {
        let cfg = test_cfg();
        let p = Prepared {
            webp: Bytes::new(),
            ocr: None,
            hash: 0,
            dims: (100, 100),
        };
        assert_eq!(route(&p, true, &cfg), Tier::Deep);
    }

    #[test]
    fn code_heuristic() {
        let cfg = test_cfg();
        let p = Prepared {
            webp: Bytes::new(),
            ocr: Some(OcrText("fn main() {}".into())),
            hash: 1,
            dims: (100, 100),
        };
        assert_eq!(route(&p, false, &cfg), Tier::Balanced);
    }
}