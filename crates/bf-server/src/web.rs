//! What every request goes through: who is asking, from where, and is that allowed.

use crate::app::{App, S};
use crate::error::{Fail, Result};
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use bf_core::net::is_near;
use futures_util::StreamExt as _;
use hyper::body::{Frame, SizeHint};
use ipnet::IpNet;
use serde::de::DeserializeOwned;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Visitor {
    pub ip: IpAddr,
    pub https: bool,
    pub host: String,
    /// Such as "Firefox on Windows". Empty if it does not say
    pub browser: String,
}

/// Rough, but enough to tell the own phone from the own laptop
fn browser(agent: &str) -> String {
    let find = |known: &[(&str, &'static str)]| {
        known
            .iter()
            .find(|(sign, _)| agent.contains(sign))
            .map(|(_, name)| *name)
    };
    // Most browsers also claim to be others, so the order matters.
    let program = find(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]);
    let system = find(&[
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("Mac OS X", "Mac"),
        ("CrOS", "ChromeOS"),
        ("Linux", "Linux"),
    ]);
    match (program, system) {
        (Some(program), Some(system)) => format!("{program} on {system}"),
        (one, other) => one.or(other).unwrap_or_default().into(),
    }
}

impl Visitor {
    fn new(peer: IpAddr, headers: &HeaderMap, proxies: &[IpNet]) -> Self {
        let trusted = |ip: &IpAddr| proxies.iter().any(|net| net.contains(ip));
        let mut ip = peer.to_canonical();
        let mut https = false;
        // Anyone can send these headers. Only a proxy of our own is believed, and only what it added at the end.
        if trusted(&ip) {
            let last = |name: &str| list(headers, name).last().cloned();
            https = last("x-forwarded-proto").is_some_and(|proto| proto.eq_ignore_ascii_case("https"));
            for hop in list(headers, "x-forwarded-for").iter().rev() {
                let Ok(before) = hop.parse::<IpAddr>() else { break };
                ip = before.to_canonical();
                if !trusted(&ip) {
                    break;
                }
            }
        }
        let host = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("localhost");
        Self {
            ip,
            https,
            host: host.to_ascii_lowercase(),
            browser: headers
                .get(header::USER_AGENT)
                .and_then(|agent| agent.to_str().ok())
                .map(browser)
                .unwrap_or_default(),
        }
    }

    pub fn origin(&self) -> String {
        format!("{}://{}", if self.https { "https" } else { "http" }, self.host)
    }

    /// Whether passwords would cross the internet in the clear.
    pub fn needs_https(&self) -> Result<()> {
        if self.https || is_near(self.ip) {
            return Ok(());
        }
        Err(Fail::new(
            StatusCode::FORBIDDEN,
            "https_needed",
            "From the internet, sign in through the https:// address of this server. Without it, others can read your password",
        ))
    }

    pub fn warning(&self) -> Option<&'static str> {
        (!self.https).then_some(
            "This page is not encrypted. Passwords cross your network in the clear, so use it only at home. Passkeys and notifications need an https:// address",
        )
    }
}

fn list(headers: &HeaderMap, name: &str) -> Vec<String> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|part| part.trim().to_owned())
        .collect()
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// `age` in seconds. Zero deletes the cookie.
pub fn set_cookie(visitor: &Visitor, name: &str, value: &str, age: i64) -> [(HeaderName, String); 1] {
    // Browsers drop a Secure cookie on a plain address, so signing in at home would fail with it.
    let secure = if visitor.https { "; Secure" } else { "" };
    [(
        header::SET_COOKIE,
        format!("{name}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Lax{secure}"),
    )]
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

pub fn changes_something(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// What pages may load. The pages of the website add to it, see `pages.rs`.
pub const PROTECTION: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; img-src 'self' data: blob:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

pub async fn guard(app: S, ConnectInfo(peer): ConnectInfo<SocketAddr>, mut request: Request, next: Next) -> Response {
    let visitor = Visitor::new(peer.ip(), request.headers(), &app.config.proxies);
    // The health check comes from inside the container and has to work always.
    if app.is_blocked(visitor.ip) {
        return Fail::forbidden("Your address is blocked on this server").into_response();
    }
    // What a phone shares can come without a sender, and this address changes nothing, see `pages::shared`.
    let harmless = request.uri().path() == "/shared";
    if changes_something(request.method()) && !harmless && !own_page(request.headers(), &visitor) {
        return Fail::forbidden("Another website sent this request").into_response();
    }
    let place = match app.crowd.enter(crate::limit::who(visitor.ip)) {
        Ok(place) => place,
        Err(fail) => return fail.into_response(),
    };
    let api = request.uri().path().starts_with("/api/");
    let https = visitor.https;
    request.extensions_mut().insert(visitor);
    let request = request.map(|body| {
        if body.is_end_stream() {
            body
        } else {
            patient(body, SILENCE)
        }
    });
    let mut response = next
        .run(request)
        .await
        .map(|body| Body::new(Held { body, _place: place }));
    let headers = response.headers_mut();
    let mut add = |name: HeaderName, value: &'static str| {
        headers.entry(name).or_insert(HeaderValue::from_static(value));
    };
    add(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    add(header::REFERRER_POLICY, "no-referrer");
    add(header::X_FRAME_OPTIONS, "DENY");
    add(header::CONTENT_SECURITY_POLICY, PROTECTION);
    if api {
        add(header::CACHE_CONTROL, "no-store");
    }
    if https {
        add(header::STRICT_TRANSPORT_SECURITY, "max-age=31536000");
        // A page that opened this one in a new window gets no hold of it.
        add(
            header::HeaderName::from_static("cross-origin-opener-policy"),
            "same-origin",
        );
    }
    response
}

/// A connection that sends nothing for this long is dead.
pub const SILENCE: Duration = Duration::from_secs(60);

/// A body that ends with an error when nothing more arrives. Otherwise, a phone that lost its connection, or somebody
/// who does it on purpose, would keep a place of the server for ever.
fn patient(body: Body, silence: Duration) -> Body {
    let start = Some(body.into_data_stream());
    Body::from_stream(futures_util::stream::unfold(start, move |stream| async move {
        let mut stream = stream?;
        match tokio::time::timeout(silence, stream.next()).await {
            Ok(chunk) => Some((chunk?, Some(stream))),
            Err(_) => Some((Err(axum::Error::new("nothing arrives any more")), None)),
        }
    }))
}

/// An answer that counts as running until its last byte is sent
struct Held {
    body: Body,
    _place: crate::limit::Place,
}

impl HttpBody for Held {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<std::result::Result<Frame<Bytes>, axum::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// Browsers say which page a changing request comes from. Programs do not, and they carry no cookies either.
fn own_page(headers: &HeaderMap, visitor: &Visitor) -> bool {
    match headers
        .get(header::ORIGIN)
        .map(|origin| origin.to_str().unwrap_or_default())
    {
        None => true,
        Some(origin) => origin
            .split_once("://")
            .is_some_and(|(_, host)| host.eq_ignore_ascii_case(&visitor.host)),
    }
}

impl<T: Send + Sync> FromRequestParts<T> for Visitor {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, _: &T) -> Result<Self> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| Fail::internal("a route without the guard"))
    }
}

/// JSON with our own way to say what is wrong.
pub struct In<T>(pub T);

impl<T: DeserializeOwned> FromRequest<Arc<App>> for In<T> {
    type Rejection = Fail;

    async fn from_request(request: Request, app: &Arc<App>) -> Result<Self> {
        let json = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|t| t.to_str().ok())
            .is_some_and(|t| t.starts_with("application/json"));
        if !json {
            return Err(Fail::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "invalid",
                "Send JSON with the content type application/json",
            ));
        }
        let body = Bytes::from_request(request, app)
            .await
            .map_err(|e| Fail::new(e.status(), "invalid", "The request is too large or was cut off"))?;
        serde_json::from_slice(&body)
            .map(Self)
            .map_err(|e| Fail::invalid(format!("The request cannot be read: {e}")))
    }
}

/// Tells `null` ("none") from a missing value ("as before").
pub fn given<'de, D: serde::Deserializer<'de>, T: serde::Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    serde::Deserialize::deserialize(d).map(Some)
}

/// One line of text from a stranger.
pub fn line(text: &str, most: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(most)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visitor(peer: &str, headers: &[(&'static str, &str)]) -> Visitor {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.append(*name, value.parse().unwrap());
        }
        Visitor::new(peer.parse().unwrap(), &map, &["172.30.50.0/24".parse().unwrap()])
    }

    #[test]
    fn strangers_cannot_fake_their_address() {
        let forged = [("x-forwarded-for", "10.0.0.1"), ("x-forwarded-proto", "https")];
        let direct = visitor("203.0.113.9", &forged);
        assert_eq!((direct.ip.to_string().as_str(), direct.https), ("203.0.113.9", false));

        // The visitor wrote 10.0.0.1, our proxy added the real one.
        let behind = visitor(
            "172.30.50.3",
            &[
                ("x-forwarded-for", "10.0.0.1, 203.0.113.9"),
                ("x-forwarded-proto", "https"),
            ],
        );
        assert_eq!((behind.ip.to_string().as_str(), behind.https), ("203.0.113.9", true));
        let twice = visitor(
            "::ffff:172.30.50.3",
            &[
                ("x-forwarded-for", "10.0.0.1"),
                ("x-forwarded-for", "203.0.113.9, 172.30.50.4"),
            ],
        );
        assert_eq!(twice.ip.to_string(), "203.0.113.9");
        assert_eq!(
            visitor("172.30.50.3", &[("x-forwarded-for", "nonsense")])
                .ip
                .to_string(),
            "172.30.50.3"
        );
    }

    #[test]
    fn browsers() {
        let windows = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
        assert_eq!(browser(windows), "Chrome on Windows");
        assert_eq!(browser(&format!("{windows} Edg/143.0.0.0")), "Edge on Windows");
        let phone = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1";
        assert_eq!(browser(phone), "Safari on iPhone");
        assert_eq!(browser("curl/8"), "");
    }

    #[tokio::test]
    async fn a_body_that_stops_ends_with_an_error() {
        let chunk = || Ok::<_, std::convert::Infallible>(Bytes::from_static(b"abc"));
        let short = Duration::from_millis(50);
        let whole = Body::from_stream(futures_util::stream::iter([chunk(), chunk()]));
        assert_eq!(
            axum::body::to_bytes(patient(whole, short), 100).await.unwrap(),
            "abcabc"
        );
        let stuck = futures_util::stream::iter([chunk()]).chain(futures_util::stream::pending());
        assert!(
            axum::body::to_bytes(patient(Body::from_stream(stuck), short), 100)
                .await
                .is_err()
        );
    }

    #[test]
    fn passwords_from_the_internet_need_https() {
        for near in ["192.168.1.20", "127.0.0.1", "100.100.1.1", "fd00::1", "fe80::1"] {
            assert!(visitor(near, &[]).needs_https().is_ok(), "{near}");
        }
        assert!(visitor("203.0.113.9", &[]).needs_https().is_err());
        assert!(
            visitor("172.30.50.3", &[("x-forwarded-for", "203.0.113.9")])
                .needs_https()
                .is_err()
        );
        assert!(
            visitor(
                "172.30.50.3",
                &[("x-forwarded-for", "203.0.113.9"), ("x-forwarded-proto", "https")]
            )
            .needs_https()
            .is_ok()
        );
    }

    #[test]
    fn cookies_are_secure_only_where_that_works() {
        assert!(
            !set_cookie(&visitor("192.168.1.20", &[]), "a", "b", 1)[0]
                .1
                .contains("Secure")
        );
        assert!(
            set_cookie(&visitor("172.30.50.3", &[("x-forwarded-proto", "https")]), "a", "b", 1)[0]
                .1
                .contains("; Secure")
        );
    }
}
