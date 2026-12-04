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

/// Tokens that rarely appear in prose. OCR (Vision fast level) often misreads brackets —
/// `{` → `I`, `[` → `l` — so brackets alone are an unreliable signal, and Python has none.
const CODE_SIGNALS: &[&str] = &[
    "fn ",
    "def ",
    "function ",
    "class ",
    "import ",
    "#include",
    "public ",
    "private ",
    "static ",
    "const ",
    "let ",
    "var ",
    "return ",
    "=>",
    "+=",
    "-=",
    "==",
    "!=",
    "&&",
    "||",
    "++",
    "->",
    "::",
    "console.",
    "System.out",
    "printf",
    "print(",
    "self.",
    "elif ",
    "async ",
    "await ",
    "SELECT ",
    " FROM ",
    "#!/",
    "</",
    "// ",
];

/// Code if ≥3 distinct signals, or ≥1 signal plus enough braces.
fn looks_like_code(text: &str, r: &RouterConfig) -> bool {
    let hits = CODE_SIGNALS.iter().filter(|s| text.contains(*s)).count();
    let braces = text.matches(['{', '}']).count() as u32;
    hits >= 3 || (hits >= 1 && braces >= r.ocr_code_min_braces)
}

/// Escalates when the model hedges in its actual answer. Only the `ANSWER:` section is checked
/// (when present), so words like "unclear" in READ/WHY/CODE don't trigger a paid re-run.
pub fn should_escalate(answer: &str, cfg: &PipelineConfig) -> bool {
    let lower = answer_section(answer).to_lowercase();
    cfg.router
        .escalate_phrases
        .iter()
        .any(|p| !p.is_empty() && lower.contains(&p.to_lowercase()))
}

/// The text from the `ANSWER:` label up to the next `WHY:`/`CODE:` label (markdown `*`/`#`
/// and list numbering tolerated). Falls back to the whole answer when there is no label.
fn answer_section(answer: &str) -> &str {
    let label = |line: &str| -> Option<&'static str> {
        let l = line
            .trim_start_matches(|c: char| {
                c == '*' || c == '#' || c == '.' || c.is_ascii_digit() || c.is_whitespace()
            })
            .to_ascii_uppercase();
        ["ANSWER", "WHY", "CODE", "READ"]
            .into_iter()
            .find(|k| l.starts_with(k) && l[k.len()..].trim_start_matches('*').starts_with(':'))
    };
    let mut start = None;
    let mut end = answer.len();
    let mut offset = 0;
    for line in answer.split_inclusive('\n') {
        match (label(line), start) {
            (Some("ANSWER"), None) => start = Some(offset),
            (Some(_), Some(_)) => {
                end = offset;
                break;
            }
            _ => {}
        }
        offset += line.len();
    }
    match start {
        Some(s) => &answer[s..end],
        None => answer,
    }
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

    /// Real Vision fast-level OCR output from the golden set (brackets misread).
    #[test]
    fn code_detected_despite_ocr_bracket_errors() {
        let cfg = test_config();
        let js = "sum.js\nfunction surnlarr) I\nlet total\nfor Ilet i\ntotal += arrlil\narr. length; i++) {\nreturn total;\nconsole.log(surn(11, 2, 3, 4, 51));\n// p rints NaN";
        let py = "counl.py\ndef count wordsltext):\ncounts\nfor w in text.splitl):\ncounts Iwl +=\nreturn counts";
        assert_eq!(
            route(&prep(Some(js), (1280, 800)), false, &cfg),
            (Tier::Balanced, RouteReason::Code)
        );
        assert_eq!(
            route(&prep(Some(py), (1280, 800)), false, &cfg),
            (Tier::Balanced, RouteReason::Code)
        );
        let prose = "Visit https://example.com to let us know. We will return your call.";
        assert_eq!(
            route(&prep(Some(prose), (1280, 800)), false, &cfg).0,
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

    #[test]
    fn phrases_only_count_in_the_answer_section() {
        let cfg = test_config();
        let confident =
            "READ: an unclear spec\nANSWER: 42\nWHY: the docs are unclear but the test says 42";
        assert!(!should_escalate(confident, &cfg));
        let hedged = "**READ:** a form\n**ANSWER:** Not sure — the value is cut off\n**WHY:** x";
        assert!(should_escalate(hedged, &cfg));
        let numbered = "1. READ: a page\n2. ANSWER: It is unclear\n3. WHY: blurry";
        assert!(should_escalate(numbered, &cfg));
        // No labels at all: the whole text counts (old behaviour).
        assert!(should_escalate("It is unclear what this shows", &cfg));
    }
}
