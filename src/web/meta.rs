//! What the interface needs to draw itself.

use axum::{extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};

use super::{auth::Admin, locale::Lang, StationState};

/// The panel's text. Public: the sign-in page needs it.
pub(super) async fn locale(State(state): State<StationState>, headers: HeaderMap) -> Json<Value> {
    let lang = Lang::of(&state, &headers);
    let offered: Vec<_> = state
        .station
        .locales
        .iter()
        .map(|code| {
            let name = state.station.translations[code].t("language.name", &[]);
            json!({ "code": code, "name": name })
        })
        .collect();
    Json(json!({
        "title": state.station.title,
        "locale": lang.code,
        "locales": offered,
        "messages": lang.messages.0,
    }))
}

/// The resources and their fields.
pub(super) async fn meta(Admin(lang): Admin, State(state): State<StationState>) -> Json<Value> {
    let resources: Vec<_> = state
        .station
        .resources
        .iter()
        .map(|r| {
            let fields: Vec<_> = r.fields.iter().map(|f| lang.messages.field(r, f)).collect();
            json!({
                "name": r.name,
                "label": lang.messages.resource_label(r),
                "fields": fields,
                "has_many": r.has_many,
            })
        })
        .collect();
    Json(json!({ "title": state.station.title, "resources": resources }))
}
