use axum::{extract::FromRequestParts, http::request::Parts};
use loco_rs::controller::extractor::auth::JWT;

use super::{error::Error, locale::Lang, StationState};

/// Proof that the request comes from a signed-in user the app allows in,
/// carrying the language to answer in.
pub(super) struct Admin(pub Lang);

impl FromRequestParts<StationState> for Admin {
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &StationState,
    ) -> Result<Self, Self::Rejection> {
        let jwt = JWT::from_request_parts(parts, state)
            .await
            .map_err(|_| Error::Unauthorized)?;
        if (state.station.authorize)(state.ctx.clone(), jwt.claims.pid).await {
            Ok(Self(Lang::of(state, &parts.headers)))
        } else {
            Err(Error::Forbidden)
        }
    }
}
