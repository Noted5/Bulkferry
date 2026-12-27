//! The website. Its files are part of the program, see `build.rs`.

use crate::app::{App, S};
use crate::error::{Fail, Result};
use crate::shares::{Share, Status, bytes, count};
use crate::users::Admin;
use crate::web::{In, Visitor};
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::Path;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::Response;
use qrcodegen::{QrCode, QrCodeEcc};
use serde::Deserialize;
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

fn page(app: &App, name: &str, status: StatusCode, headers: &HeaderMap, card: &str) -> Response {
    let Some(page) = PAGES.iter().find(|page| page.path == name) else {
        let mut response = Response::new(Body::from(NOT_BUILT));
        *response.status_mut() = status;
        return response;
    };
    if name.ends_with(".html") {
        return document(app, page, status, card);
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

/// The drop-down lists of Radix hide their scroll bar with a style element that takes no number, so it is known by its hash.
const LIST_STYLE: &str = "sha256-441zG27rExd4/il+NvIqyL8zFx5XmyNQtE381kSkUJk=";

/// The animations of the website need a style element of their own. Only one with this random number is allowed,
/// so nothing that a stranger might smuggle into a page counts.
fn document(app: &App, page: &Page, status: StatusCode, card: &str) -> Response {
    let nonce = crate::crypt::id();
    let settings = app.settings();
    let name = |value: serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    // The look is there from the first moment, so nothing changes its colour while loading.
    let html = String::from_utf8_lossy(page.plain)
        .replace("__NONCE__", &nonce)
        .replace("__THEME__", &name(json!(settings.theme)))
        .replace("__SIDE__", &name(json!(settings.side)))
        .replace("__ACCENT__", &name(json!(settings.accent)))
        // Only hex digits, see `Settings::checked`.
        .replace("__COLOR__", &settings.accent_color)
        .replace("<!--card-->", card);
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, page.kind)
        .header(header::CACHE_CONTROL, "no-store")
        .header(
            header::CONTENT_SECURITY_POLICY,
            format!(
                "{}; style-src 'self' 'nonce-{nonce}' '{LIST_STYLE}'",
                crate::web::PROTECTION
            ),
        )
        .body(Body::from(html))
        .expect("fixed headers")
}

/// Title, text and picture that chats show for a link. Everything in it comes from strangers.
fn card(app: &App, visitor: &Visitor, title: &str, text: &str, picture: Option<&str>) -> String {
    let safe = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;")
    };
    let base = app.base(visitor);
    let size = if picture.is_some() {
        "summary_large_image"
    } else {
        "summary"
    };
    let picture = format!("{base}{}", picture.unwrap_or("/icon-512.png"));
    [
        ("og:site_name", app.settings().name.as_str()),
        ("og:type", "website"),
        ("og:title", title),
        ("og:description", text),
        ("og:image", &picture),
        ("twitter:card", size),
    ]
    .iter()
    .map(|(name, value)| format!("<meta property=\"{name}\" content=\"{}\" />\n    ", safe(value)))
    .collect()
}

async fn share_card(app: &App, visitor: &Visitor, share: &Share) -> Result<String> {
    if share.password.is_some() {
        return Ok(card(app, visitor, "Shared files", "This link needs a password", None));
    }
    if !share.card {
        return Ok(card(app, visitor, "Shared files", "Open the link to see them", None));
    }
    let files = share.files(app).await?;
    let size = files.iter().map(|file| file.size).sum();
    let what = format!("{}, {}", count(files.len(), "file"), bytes(size));
    let title = if share.title.is_empty() {
        format!("{} sent you files", share.sender)
    } else {
        share.title.clone()
    };
    let text = if share.status == Status::Uploading {
        format!("{what}. Still uploading")
    } else {
        what
    };
    let picture = files
        .iter()
        .find(|file| file.thumb && file.quarantine.is_none() && !share.as_zip)
        .map(|file| format!("/s/{}/thumb/{}", share.slug, file.id));
    Ok(card(app, visitor, &title, &text, picture.as_deref()))
}

/// The page for visitors. It loads what is in the link by itself.
pub async fn share(app: S, visitor: Visitor, Path(slug): Path<String>, headers: HeaderMap) -> Response {
    let (status, card) = match Share::by_slug(&app, &slug).await {
        Ok(share) => (
            StatusCode::OK,
            share_card(&app, &visitor, &share).await.unwrap_or_default(),
        ),
        Err(fail) => (fail.status, String::new()),
    };
    page(&app, "share.html", status, &headers, &card)
}

/// The page where others send files
pub async fn request(app: S, visitor: Visitor, Path(slug): Path<String>, headers: HeaderMap) -> Response {
    let (status, card) = match crate::requests::card(&app, &slug).await {
        Ok(Some((owner, title))) => (
            StatusCode::OK,
            card(&app, &visitor, &title, &format!("{owner} asks you for files"), None),
        ),
        Ok(None) => (
            StatusCode::OK,
            card(&app, &visitor, "Send files", "This link needs a password", None),
        ),
        Err(fail) => (fail.status, String::new()),
    };
    page(&app, "index.html", status, &headers, &card)
}

/// Files of the website, its other addresses, and everything unknown.
pub async fn other(app: S, method: Method, uri: Uri, headers: HeaderMap) -> Result<Response> {
    let path = uri.path().trim_matches('/');
    let first = path.split('/').next().unwrap_or_default();
    if first == "api" || matches!(first, "s" | "r") || !matches!(method, Method::GET | Method::HEAD) {
        return Err(Fail::new(
            StatusCode::NOT_FOUND,
            "no_such_page",
            "There is no page at this address",
        ));
    }
    if !path.ends_with(".html") && PAGES.iter().any(|page| page.path == path) {
        return Ok(page(&app, path, StatusCode::OK, &headers, ""));
    }
    let known = matches!(
        first,
        "" | "links" | "account" | "settings" | "setup" | "invite" | "reset" | "legal"
    );
    Ok(page(
        &app,
        "index.html",
        if known { StatusCode::OK } else { StatusCode::NOT_FOUND },
        &headers,
        "",
    ))
}

const LARGEST_PICTURE: usize = 5 << 20;
const MOST_BACKGROUNDS: usize = 20;

/// Changes with the picture. `None`: the one of BulkShare
pub fn logo_version(app: &App) -> Option<i64> {
    let changed = std::fs::metadata(app.config.data.join("logo")).ok()?.modified().ok()?;
    Some(bs_core::to_ms(changed))
}

/// The names of the background pictures, in the order they came
pub fn backgrounds(app: &App) -> Vec<String> {
    let mut found: Vec<_> = std::fs::read_dir(app.config.data.join("backgrounds"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            Some((
                entry.metadata().ok()?.modified().ok()?,
                entry.file_name().into_string().ok()?,
            ))
        })
        .filter(|(_, name)| is_name(name))
        .collect();
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
}

fn is_name(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Before there could be several, the only one lay next to the database.
pub fn move_old_background(data: &std::path::Path) -> std::io::Result<()> {
    let old = data.join("background");
    if old.is_file() {
        std::fs::create_dir_all(data.join("backgrounds"))?;
        std::fs::rename(old, data.join("backgrounds").join(crate::crypt::id()))?;
    }
    Ok(())
}

/// No SVG, because it can contain scripts.
pub fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

async fn picture(file: PathBuf) -> Result<Response> {
    let bytes = tokio::fs::read(file).await.map_err(|_| Fail::not_found())?;
    Response::builder()
        .header(
            header::CONTENT_TYPE,
            picture_kind(&bytes).unwrap_or("application/octet-stream"),
        )
        // The address changes with the picture.
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .body(Body::from(bytes))
        .map_err(Fail::internal)
}

fn check_picture(bytes: &[u8]) -> Result<()> {
    if picture_kind(bytes).is_none() || bytes.len() > LARGEST_PICTURE {
        return Err(Fail::invalid("Choose a PNG, JPEG or WebP picture of at most 5 MB"));
    }
    Ok(())
}

pub async fn logo(app: S) -> Result<Response> {
    picture(app.config.data.join("logo")).await
}

pub async fn set_logo(app: S, Admin(admin): Admin, visitor: Visitor, body: Bytes) -> Result<Json<Value>> {
    check_picture(&body)?;
    crate::crypt::write_private(&app.config.data.join("logo"), &body)?;
    app.audit(&admin, &visitor, "look.change", "logo", "").await?;
    Ok(Json(json!({ "version": logo_version(&app) })))
}

fn remove(file: PathBuf) -> Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub async fn remove_logo(app: S, Admin(admin): Admin, visitor: Visitor) -> Result<Json<Value>> {
    remove(app.config.data.join("logo"))?;
    app.audit(&admin, &visitor, "look.remove", "logo", "").await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn background(app: S, Path(name): Path<String>) -> Result<Response> {
    if !is_name(&name) {
        return Err(Fail::not_found());
    }
    picture(app.config.data.join("backgrounds").join(name)).await
}

pub async fn add_background(app: S, Admin(admin): Admin, visitor: Visitor, body: Bytes) -> Result<Json<Value>> {
    check_picture(&body)?;
    if backgrounds(&app).len() >= MOST_BACKGROUNDS {
        return Err(Fail::invalid(format!(
            "There can be at most {MOST_BACKGROUNDS} pictures"
        )));
    }
    let name = crate::crypt::id();
    std::fs::create_dir_all(app.config.data.join("backgrounds"))?;
    crate::crypt::write_private(&app.config.data.join("backgrounds").join(&name), &body)?;
    app.audit(&admin, &visitor, "look.change", "background", "").await?;
    Ok(Json(json!({ "id": name })))
}

pub async fn remove_background(
    app: S,
    Admin(admin): Admin,
    visitor: Visitor,
    Path(name): Path<String>,
) -> Result<Json<Value>> {
    if !is_name(&name) {
        return Err(Fail::not_found());
    }
    remove(app.config.data.join("backgrounds").join(name))?;
    app.audit(&admin, &visitor, "look.remove", "background", "").await?;
    Ok(Json(json!({ "ok": true })))
}

/// Texts that the admin wrote, for everybody
pub async fn legal(app: S) -> Json<Value> {
    let settings = app.settings();
    Json(json!({ "imprint": settings.imprint, "privacy": settings.privacy }))
}

/// The dark squares as the path of an SVG, one unit per square
pub fn qr(text: &str) -> Value {
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) else {
        return Value::Null;
    };
    let dark = (0..code.size())
        .flat_map(|y| (0..code.size()).map(move |x| (x, y)))
        .filter(|(x, y)| code.get_module(*x, *y));
    let path: String = dark.map(|(x, y)| format!("M{x} {y}h1v1h-1z")).collect();
    json!({ "size": code.size(), "path": path })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    text: String,
}

/// Not in the address of the call, because proxies write that down.
pub async fn draw_qr(In(Text { text }): In<Text>) -> Result<Json<Value>> {
    if text.len() > 500 {
        return Err(Fail::invalid("This is too long for a QR code"));
    }
    Ok(Json(qr(&text)))
}
