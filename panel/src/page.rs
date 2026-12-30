//! The page. It is one document that shows what its address asks for.

use std::sync::Arc;

use axum::Router;
use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::Panel;
use crate::secret::is_code;

const POLICY: &str = "default-src 'none'; script-src 'self'; connect-src 'self'; \
    style-src 'self' https://fonts.googleapis.com; font-src https://fonts.gstatic.com; \
    img-src 'self' data: blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub fn router() -> Router<Arc<Panel>> {
    Router::new()
        .route("/", get(|| async { document() }))
        .route("/{name}", get(file))
}

fn document() -> Response {
    send(
        "text/html; charset=utf-8",
        include_bytes!("../page/index.html"),
    )
}

fn send(content_type: &'static str, bytes: &'static [u8]) -> Response {
    let headers = [
        (header::CONTENT_TYPE, content_type),
        (header::CONTENT_SECURITY_POLICY, POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // The address of the page may have the code of a link.
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-cache"),
    ];
    (headers, bytes).into_response()
}

async fn file(Path(name): Path<String>) -> Response {
    const SCRIPT: &str = "text/javascript; charset=utf-8";
    match name.as_str() {
        "app.js" => send(SCRIPT, include_bytes!("../page/app.js")),
        "i18n.js" => send(SCRIPT, include_bytes!("../page/i18n.js")),
        "kit.js" => send(SCRIPT, include_bytes!("../page/kit.js")),
        "card.js" => send(SCRIPT, include_bytes!("../page/card.js")),
        "add.js" => send(SCRIPT, include_bytes!("../page/add.js")),
        "add" => document(),
        "styles.css" => send(
            "text/css; charset=utf-8",
            include_bytes!("../page/styles.css"),
        ),
        "logo.png" => send("image/png", include_bytes!("../../site/assets/logo.png")),
        "favicon.png" => send("image/png", include_bytes!("../../site/favicon.png")),
        // The link that a server or an owner gave.
        code if is_code(code) => document(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
