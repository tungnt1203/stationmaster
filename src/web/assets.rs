//! The built interface (`cd ui && npm run build`), embedded in the binary.

use axum::{
    http::{header, Uri},
    response::IntoResponse,
};
use include_dir::{include_dir, Dir};

use super::error::Error;

static UI: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/ui/dist");

pub(super) async fn ui(uri: Uri) -> Result<impl IntoResponse, Error> {
    let path = uri
        .path()
        .trim_start_matches("/admin")
        .trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let file = UI.get_file(path).ok_or(Error::NotFound)?;
    let content_type = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    Ok(([(header::CONTENT_TYPE, content_type)], file.contents()))
}
