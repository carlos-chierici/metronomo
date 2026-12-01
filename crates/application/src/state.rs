//! Estado da sessão persistido em `state.json`.

use domain::lenient::{lenient, lenient_option};
use domain::{ItemRef, Preset, Versioned};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    #[serde(deserialize_with = "lenient")]
    pub current: Preset,
    #[serde(deserialize_with = "lenient_option")]
    pub loaded: Option<ItemRef>,
    #[serde(deserialize_with = "lenient")]
    pub screen: String,
}

impl Versioned for AppState {
    const CURRENT_VERSION: u32 = 1;
}
