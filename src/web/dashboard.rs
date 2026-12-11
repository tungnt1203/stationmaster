//! The numbers and charts on the front page.

use axum::{extract::State, Json};
use serde_json::{json, Value};

use super::{auth::Admin, StationState};

/// Every card this user may see, loaded. One that fails doesn't take the
/// others down.
pub(super) async fn show(admin: Admin, State(state): State<StationState>) -> Json<Value> {
    let messages = &admin.lang.messages;
    let mut cards = Vec::new();
    for card in &state.station.cards {
        if !card.visible_to(&state.ctx, &admin.pid).await {
            continue;
        }
        let label = messages.card_label(&card.key, &card.label);
        cards.push(match card.load(state.ctx.clone()).await {
            Ok(data) => json!({ "key": card.key, "label": label, "data": data }),
            Err(error) => {
                // The details may name tables or hosts: log, don't show.
                tracing::error!(target: "loco_rs::stationmaster", card = %card.key, %error, "admin panel card failed");
                let message = messages.t("errors.card_failed", &[]);
                json!({ "key": card.key, "label": label, "error": message })
            }
        });
    }
    Json(json!({ "cards": cards }))
}
