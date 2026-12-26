//! The website. Its files are part of the program, see `build.rs`.

use crate::app::{App, S};
use crate::error::{Fail, Result};
use crate::shares::Share;
use crate::users::Admin;
use crate::web::Visitor;
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::Path;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::Response;
use serde_json::{Value, json};
use std::path::PathBuf;

struct Page {
    path: &'static str,
    kind: &'static str,
    plain: &'static [u8],
    /// Compressed with Brotli, if that is smaller
    small: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/pages.rs"));

const NOT_BUILT: &str = "BulkShare Server is running, but this build has no website. To add it, run `npm ci` and `npm run build` in the folder `web`, then build the server again.";

fn page(name: &str, status: StatusCode, headers: &HeaderMap) -> Response {
    let Some(page) = PAGES.iter().find(|page| page.path == name) else {
        let mut response = Response::new(Body::from(NOT_BUILT));
        *response.status_mut() = status;
        return response;
    };
    if name.ends_with(".html") {
        return document(page, status);
    }
    // Browsers offer Brotli only over HTTPS.
    let brotli = headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .any(|v| v.to_str().is_ok_and(|v| v.contains("br")));
    let (body, encoding) = match page.small {
        Some(small) if brotli => (small, Some("br")),
        _ => (page.plain, None),
    };
    // The names in this folder change with the content.
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, page.kind)
        .header(header::CACHE_CONTROL, cache)
        .header(header::VARY, "accept-encoding");
    if let Some(encoding) = encoding {
        response = response.header(header::CONTENT_ENCODING, encoding);
    }
    response.body(Body::from(body)).expect("fixed headers")
}

/// The animations of the website need a style element of their own. Only one with this random number is allowed,
/// so nothing that a stranger might smuggle into a page counts.
fn document(page: &Page, status: StatusCode) -> Response {
    let nonce = crate::crypt::id();
    let html = String::from_utf8_lossy(page.plain).replace("__NONCE__", &nonce);
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, page.kind)
        .header(header::CACHE_CONTROL, "no-store")
        .header(
            header::CONTENT_SECURITY_POLICY,
            format!("{}; style-src 'self' 'nonce-{nonce}'", crate::web::PROTECTION),
        )
        .body(Body::from(html))
        .expect("fixed headers")
}

/// The page for visitors. It loads what is in the link by itself.
pub async fn share(app: S, Path(slug): Path<String>, headers: HeaderMap) -> Response {
    let status = Share::by_slug(&app, &slug)
        .await
        .map_or_else(|fail| fail.status, |_| StatusCode::OK);
    page("share.html", status, &headers)
}

/// Files of the website, its other addresses, and everything unknown.
pub async fn other(method: Method, uri: Uri, headers: HeaderMap) -> Result<Response> {
    let path = uri.path().trim_matches('/');
    let first = path.split('/').next().unwrap_or_default();
    if first == "api" || first == "s" || !matches!(method, Method::GET | Method::HEAD) {
        return Err(Fail::new(
            StatusCode::NOT_FOUND,
            "no_such_page",
            "There is no page at this address",
        ));
    }
    if !path.ends_with(".html") && PAGES.iter().any(|page| page.path == path) {
        return Ok(page(path, StatusCode::OK, &headers));
    }
    let known = matches!(
        first,
        "" | "links" | "account" | "settings" | "users" | "storage" | "logs" | "invite"
    );
    Ok(page(
        "index.html",
        if known { StatusCode::OK } else { StatusCode::NOT_FOUND },
        &headers,
    ))
}

const LARGEST_PICTURE: usize = 5 << 20;

fn picture_file(app: &App, which: &str) -> Result<PathBuf> {
    match which {
        "logo" | "background" => Ok(app.config.data.join(which)),
        _ => Err(Fail::not_found()),
    }
}

/// Changes with the picture. `None`: the one of BulkShare
pub fn picture_version(app: &App, which: &str) -> Option<i64> {
    let changed = std::fs::metadata(picture_file(app, which).ok()?)
        .ok()?
        .modified()
        .ok()?;
    Some(bs_core::to_ms(changed))
}

/// No SVG, because it can contain scripts.
fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

pub async fn picture(app: S, Path(which): Path<String>) -> Result<Response> {
    let bytes = tokio::fs::read(picture_file(&app, &which)?)
        .await
        .map_err(|_| Fail::not_found())?;
    Response::builder()
        .header(
            header::CONTENT_TYPE,
            picture_kind(&bytes).unwrap_or("application/octet-stream"),
        )
        // The website adds the version to the address.
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .body(Body::from(bytes))
        .map_err(Fail::internal)
}

pub async fn set_picture(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(which): Path<String>,
    body: Bytes,
) -> Result<Json<Value>> {
    let file = picture_file(&app, &which)?;
    if picture_kind(&body).is_none() || body.len() > LARGEST_PICTURE {
        return Err(Fail::invalid("Choose a PNG, JPEG or WebP picture of at most 5 MB"));
    }
    crate::crypt::write_private(&file, &body)?;
    app.audit(&admin, &visitor, "look.change", &which, "").await?;
    Ok(Json(json!({ "version": picture_version(&app, &which) })))
}

pub async fn remove_picture(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(which): Path<String>,
) -> Result<Json<Value>> {
    match std::fs::remove_file(picture_file(&app, &which)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    app.audit(&admin, &visitor, "look.remove", &which, "").await?;
    Ok(Json(json!({ "ok": true })))
}
