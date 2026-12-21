use serde::{Deserialize, Serialize};

use crate::pace::PaceLevel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SemanticColor {
    Accent,
    Ok,
    Amber,
    Red,
    Unknown,
    LabelPrimary,
    LabelSecondary,
    BannerSuccess,
    BannerError,
}

impl PaceLevel {
    pub fn semantic_color(&self) -> SemanticColor {
        match self {
            PaceLevel::Ok => SemanticColor::Ok,
            PaceLevel::Amber => SemanticColor::Amber,
            PaceLevel::Red => SemanticColor::Red,
            PaceLevel::Unknown => SemanticColor::Unknown,
        }
    }
}
