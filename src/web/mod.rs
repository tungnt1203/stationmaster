//! Everything HTTP. Handlers read the request, call into `resource`, and
//! shape the response.

mod actions;
mod assets;
mod auth;
mod bulk;
mod dashboard;
mod error;
mod export;
mod files;
mod history;
mod locale;
mod meta;
mod pages;
mod records;
mod search;

use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, FromRef},
    middleware,
    routing::{get, post},
    Router,
};
use loco_rs::app::AppContext;

use crate::Station;

#[derive(Clone)]
struct StationState {
    ctx: AppContext,
    station: Arc<Station>,
}

// Lets Loco's `JWT` extractor read its config from our state.
impl FromRef<StationState> for AppContext {
    fn from_ref(state: &StationState) -> Self {
        state.ctx.clone()
    }
}

pub(crate) fn router(ctx: AppContext, station: Station) -> Router {
    let state = StationState {
        ctx,
        station: Arc::new(station),
    };
    let api = Router::new()
        .route("/meta", get(meta::meta))
        .route("/locale", get(meta::locale))
        .route("/dashboard", get(dashboard::show))
        .route("/search", get(search::search))
        .route("/pages/{key}", get(pages::show))
        .route(
            "/resources/{name}",
            get(records::list).post(records::create),
        )
        .route("/resources/{name}/options/{field}", get(records::options))
        .route("/resources/{name}/export", get(export::csv))
        .route("/resources/{name}/actions/{key}", post(actions::run))
        .route("/resources/{name}/bulk", post(bulk::edit))
        .route(
            "/resources/{name}/uploads/{field}",
            post(files::upload).layer(DefaultBodyLimit::max(files::MAX_BYTES)),
        )
        .route("/resources/{name}/{id}/files/{field}", get(files::download))
        .route("/resources/{name}/{id}/history", get(history::show))
        .route("/resources/{name}/{id}/restore", post(records::restore))
        .route(
            "/resources/{name}/{id}/has_many/{child}/{key}",
            get(records::related),
        )
        .route(
            "/resources/{name}/{id}",
            get(records::show)
                .put(records::replace)
                .patch(records::modify)
                .delete(records::remove),
        );
    Router::new()
        .nest("/admin/api", api)
        .route("/admin", get(assets::ui))
        .route("/admin/", get(assets::ui))
        .route("/admin/static/{*path}", get(assets::ui))
        .route("/admin/custom.js", get(assets::custom))
        .route("/admin/pictures/{*path}", get(files::picture))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            error::translate,
        ))
        .with_state(state)
}
