use std::sync::Arc;

use axum::http::HeaderMap;

use super::StationState;
use crate::i18n::{self, Messages};

/// The language of one request.
pub(super) struct Lang {
    pub code: String,
    pub messages: Arc<Messages>,
}

impl Lang {
    pub fn of(state: &StationState, headers: &HeaderMap) -> Self {
        let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        let code = i18n::pick(
            &state.station.locales,
            text("x-locale"),
            text("accept-language"),
        );
        Self {
            code: code.to_string(),
            messages: state.station.translations[code].clone(),
        }
    }
}
