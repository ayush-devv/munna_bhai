use serde::Serialize;

use crate::config::{PipelineConfig, RouterConfig};
use crate::preprocess::Prepared;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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

    /// Next tier up, or `None` when already at the top.
    pub fn escalate(self) -> Option<Self> {
        match self {
            Tier::Fast => Some(Tier::Balanced),
            Tier::Balanced => Some(Tier::Deep),
            Tier::Deep => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteReason {
    Verify,
    Code,
    Words,
    Dense,
    Default,
}

pub fn route(p: &Prepared, verify: bool, cfg: &PipelineConfig) -> (Tier, RouteReason) {
    if verify {
        return (Tier::Deep, RouteReason::Verify);
    }
    let Some(text) = p
        .ocr
        .as_ref()
        .map(|o| o.0.as_str())
        .filter(|t| !t.trim().is_empty())
    else {
        // No OCR signal: don't guess from pixel count alone.
        return (Tier::Fast, RouteReason::Default);
    };
    let r = &cfg.router;
    let words = text.split_whitespace().count() as u32;
    if looks_like_code(text, r) {
        return (Tier::Balanced, RouteReason::Code);
    }
    if words >= r.word_count_balanced {
        return (Tier::Balanced, RouteReason::Words);
    }
    let pixels = p.dims.0 as u64 * p.dims.1 as u64;
    if words < r.dense_max_words && pixels >= r.dense_min_pixels {
        return (Tier::Balanced, RouteReason::Dense);
    }
    (Tier::Fast, RouteReason::Default)
}

const CODE_KEYWORDS: &[&str] = &[
    "fn ",
    "def ",
    "function ",
    "class ",
    "return ",
    "import ",
    "#include",
    "public ",
    "const ",
    "let ",
    "=>",
    "SELECT ",
];

fn looks_like_code(text: &str, r: &RouterConfig) -> bool {
    let braces = text.matches(['{', '}']).count() as u32;
    braces >= r.ocr_code_min_braces && CODE_KEYWORDS.iter().any(|k| text.contains(k))
}

pub fn should_escalate(answer: &str, cfg: &PipelineConfig) -> bool {
    let lower = answer.to_lowercase();
    cfg.router
        .escalate_phrases
        .iter()
        .any(|p| !p.is_empty() && lower.contains(&p.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use crate::preprocess::OcrText;
    use bytes::Bytes;

    fn prep(ocr: Option<&str>, dims: (u32, u32)) -> Prepared {
        Prepared {
            image: Bytes::new(),
            media_type: "image/webp",
            ocr: ocr.map(|s| OcrText(s.into())),
            hash: 0,
            dims,
        }
    }

    #[test]
    fn verify_forces_deep() {
        assert_eq!(
            route(&prep(None, (10, 10)), true, &test_config()).0,
            Tier::Deep
        );
    }

    #[test]
    fn no_ocr_on_4k_is_fast() {
        assert_eq!(
            route(&prep(None, (3840, 2160)), false, &test_config()),
            (Tier::Fast, RouteReason::Default)
        );
    }

    #[test]
    fn code_needs_braces_and_keyword() {
        let cfg = test_config();
        assert_eq!(
            route(
                &prep(Some("fn main() { println!() }"), (800, 600)),
                false,
                &cfg
            )
            .0,
            Tier::Balanced
        );
        assert_eq!(
            route(
                &prep(Some("Use {braces} in prose"), (800, 600)),
                false,
                &cfg
            )
            .0,
            Tier::Fast
        );
        assert_eq!(
            route(
                &prep(Some("a single { here, return home"), (800, 600)),
                false,
                &cfg
            )
            .0,
            Tier::Fast
        );
    }

    #[test]
    fn many_words_is_balanced() {
        let text = "word ".repeat(450);
        assert_eq!(
            route(&prep(Some(&text), (800, 600)), false, &test_config()),
            (Tier::Balanced, RouteReason::Words)
        );
    }

    #[test]
    fn dense_only_with_ocr() {
        let cfg = test_config();
        assert_eq!(
            route(&prep(Some("chart"), (2000, 1000)), false, &cfg).1,
            RouteReason::Dense
        );
    }

    #[test]
    fn escalation_ladder_and_phrases() {
        assert_eq!(Tier::Fast.escalate(), Some(Tier::Balanced));
        assert_eq!(Tier::Deep.escalate(), None);
        let cfg = test_config();
        assert!(should_escalate("The value is UNCLEAR from the image", &cfg));
        assert!(!should_escalate("The text is cut off at the bottom", &cfg));
    }
}
