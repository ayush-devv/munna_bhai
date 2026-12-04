use serde::{Deserialize, Serialize};

use crate::config::PipelineConfig;
use crate::preprocess::Prepared;
use crate::router::{route, RouteReason, Tier};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistMode {
    #[default]
    Default,
    Mcq,
    Hld,
    Lld,
    Dsa,
}

impl AssistMode {
    pub fn from_label(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "mcq" => Self::Mcq,
            "hld" | "system_design" => Self::Hld,
            "lld" => Self::Lld,
            "dsa" => Self::Dsa,
            _ => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Mcq => "mcq",
            Self::Hld => "hld",
            Self::Lld => "lld",
            Self::Dsa => "dsa",
        }
    }

    pub fn profile<'a>(&self, cfg: &'a PipelineConfig) -> &'a crate::config::ModeProfile {
        match self {
            Self::Default => &cfg.modes.default,
            Self::Mcq => &cfg.modes.mcq,
            Self::Hld => &cfg.modes.hld,
            Self::Lld => &cfg.modes.lld,
            Self::Dsa => &cfg.modes.dsa,
        }
    }
}

pub fn route_with_mode(
    p: &Prepared,
    verify: bool,
    cfg: &PipelineConfig,
    mode: AssistMode,
) -> (Tier, RouteReason) {
    if verify {
        return (Tier::Deep, RouteReason::Verify);
    }
    if let Some(tier) = mode.profile(cfg).tier_parsed() {
        return (tier, RouteReason::Default);
    }
    route(p, false, cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;

    #[test]
    fn mcq_pins_fast_tier() {
        let cfg = test_config();
        use bytes::Bytes;
        let prep = crate::preprocess::Prepared {
            image: Bytes::new(),
            media_type: "image/webp".into(),
            ocr: None,
            hash: 1,
            dims: (10, 10),
        };
        let (t, _) = route_with_mode(&prep, false, &cfg, AssistMode::Mcq);
        assert_eq!(t, Tier::Fast);
    }
}
