//! The built interface (`cd ui && npm run build`), embedded in the binary,
//! and the app's own scripts.

use axum::{
    extract::State,
    http::{header, Uri},
    response::IntoResponse,
};
use include_dir::{include_dir, Dir};

use super::{error::Error, StationState};

static UI: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/ui/dist");

const JAVASCRIPT: &str = "text/javascript; charset=utf-8";

/// What the app's scripts call to register their components and pages.
const REGISTRY: &str = "window.stationmaster = {
  fields: {},
  field(name, component) { this.fields[name] = component; },
  pages: {},
  page(key, page) { this.pages[key] = page; },
};
";

/// The app's scripts, each in its own scope.
pub(super) async fn custom(State(state): State<StationState>) -> impl IntoResponse {
    let scripts: String = state
        .station
        .scripts
        .iter()
        .map(|script| format!(";(() => {{\n{script}\n}})();\n"))
        .collect();
    (
        [(header::CONTENT_TYPE, JAVASCRIPT)],
        format!("{REGISTRY}{scripts}"),
    )
}

pub(super) async fn ui(
    State(state): State<StationState>,
    uri: Uri,
) -> Result<impl IntoResponse, Error> {
    let path = uri
        .path()
        .trim_start_matches("/admin")
        .trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let file = UI.get_file(path).ok_or(Error::NotFound)?;
    let content_type = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => JAVASCRIPT,
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    let mut body = file.contents().to_vec();
    if path == "index.html" && !state.station.scripts.is_empty() {
        // Deferred scripts run in order, so this one goes before the panel's.
        let page = String::from_utf8_lossy(&body).replacen(
            "<head>",
            "<head><script defer src=\"/admin/custom.js\"></script>",
            1,
        );
        body = page.into_bytes();
    }
    let headers = [
        (header::CONTENT_TYPE, content_type),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // No other page may frame the panel and trick someone into clicking.
        (header::X_FRAME_OPTIONS, "DENY"),
    ];
    Ok((headers, body))
}
