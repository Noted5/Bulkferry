//! Downloads through a link. What strangers uploaded is never shown, only saved.

use crate::app::{App, S};
use crate::error::{Fail, Result};
use crate::health::Far;
use crate::log::Category;
use crate::s3::S3;
use crate::shares::{File, Share, Status};
use crate::storage::{Data, Spot};
use crate::users::{Anybody, User};
use crate::web::Visitor;
use crate::zip::{self, Piece};
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use serde::Deserialize;
use std::collections::VecDeque;
use std::io::SeekFrom;
use std::sync::Arc;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};
use tokio_util::sync::CancellationToken;

const CHUNK: usize = 256 * 1024;
/// How much comes from the S3 storage with one question
const CLOUD_CHUNK: u64 = 4 << 20;
/// Downloads of one link within this time count as one for its owner.
const ONE_VISIT: i64 = 10 * 60_000;

impl File {
    /// Says why nobody gets this file, if that is so.
    pub fn check_free(&self) -> Result<()> {
        match (&self.quarantine, self.scan.as_deref()) {
            (None, _) => Ok(()),
            (_, Some("waiting")) => Err(being_checked()),
            (_, Some("infected")) => Err(Fail::new(
                StatusCode::FORBIDDEN,
                "virus",
                "A virus was found in this file, so nobody can load it",
            )),
            _ => Err(Fail::forbidden("An admin of this server holds this file back")),
        }
    }

    fn data(&self, app: &App, share: &str) -> Result<Data> {
        Ok(Data {
            id: self.id.clone(),
            spot: app.spot(&self.at, self.object.as_deref(), share, &self.id)?,
        })
    }
}

fn being_checked() -> Fail {
    let message = "The files are being checked for viruses. Try again in a moment";
    Fail::conflict("scanning", message)
}

async fn open(app: &App, slug: &str, user: Option<&User>, headers: &HeaderMap) -> Result<Share> {
    let share = Share::by_slug(app, slug).await?;
    share.check_visit(app, user, headers).await?;
    if share.status != Status::Ready {
        return Err(Fail::conflict(
            "still_uploading",
            "The files are still being uploaded. Try again when it is finished",
        ));
    }
    let in_cloud: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM files WHERE share_id = ? AND object IS NOT NULL)")
            .bind(&share.id)
            .fetch_one(&app.db)
            .await?;
    if in_cloud {
        return Ok(share);
    }
    // After restoring an older backup, a link can be back without its files.
    let mut fail = Fail::new(
        StatusCode::GONE,
        "files_gone",
        "The files of this link are no longer on the server",
    );
    for at in app.folders_of(&share.id).await? {
        match app.folder(&at, &share.id) {
            Ok(folder) if tokio::fs::try_exists(&folder).await? => return Ok(share),
            Ok(_) => {}
            // They may come back together with their disk.
            Err(missing) => fail = missing,
        }
    }
    Err(fail)
}

#[derive(Deserialize)]
pub struct How {
    /// Part of a download that was counted already, or only a look at the file
    #[serde(default)]
    quiet: bool,
}

pub async fn file(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    method: Method,
    Path((slug, id)): Path<(String, String)>,
    Query(how): Query<How>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = open(&app, &slug, user.as_ref(), &headers).await?;
    // The browser of the visitor packs encrypted files.
    if share.as_zip && !share.encrypted {
        return Err(Fail::not_found());
    }
    one(app, user, visitor, method, share, &id, how.quiet, &headers).await
}

/// The same for a file in a shared room
pub async fn room_file(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    method: Method,
    Path((slug, id)): Path<(String, String)>,
    Query(how): Query<How>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = crate::rooms::open(&app, &slug, &id, user.as_ref(), &headers).await?;
    one(app, user, visitor, method, share, &id, how.quiet, &headers).await
}

#[allow(clippy::too_many_arguments)]
async fn one(
    app: S,
    user: Option<User>,
    visitor: Visitor,
    method: Method,
    share: Share,
    id: &str,
    quiet: bool,
    headers: &HeaderMap,
) -> Result<Response> {
    let file = share.file(&app, id).await?;
    file.check_free()?;
    let name = file.path.rsplit('/').next().unwrap_or_default().to_owned();
    let pieces = vec![Piece::File {
        data: file.data(&app, &share.id)?,
        start: 0,
        size: file.size as u64,
    }];
    let answer = Answer {
        app: app.0,
        own: user.is_some_and(|user| share.owner == Some(user.id)),
        live: share.id.clone(),
        share: Some(share),
        visitor,
        method,
        name,
        etag: format!("\"{}\"", file.id),
        pieces,
        file: Some(file.id),
        quiet,
        view: None,
    };
    answer.send(headers).await
}

/// Everything in a shared room as one zip
pub async fn room_all(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    method: Method,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    let (room, files) = crate::rooms::open_all(&app, &slug, user.as_ref(), &headers).await?;
    if files.iter().any(|one| one.file.scanning) {
        return Err(being_checked());
    }
    let free = files.iter().filter(|one| one.file.quarantine.is_none());
    let entries = free.map(|one| entry(&app, &one.share_id, &one.file, one.brought));
    let entries: Vec<zip::Entry> = entries.collect::<Result<_>>()?;
    if entries.is_empty() {
        return Err(Fail::conflict("empty", "There is nothing in this room yet"));
    }
    let mut version = blake3::Hasher::new();
    entries
        .iter()
        .for_each(|one| _ = version.update(one.data.id.as_bytes()));
    let answer = Answer {
        app: app.0,
        own: user.is_some_and(|user| room.owner == user.id),
        live: room.id,
        share: None,
        visitor,
        method,
        name: format!("{}.zip", bf_core::filename::local_name(&room.title)),
        etag: format!("\"{}\"", &version.finalize().to_hex()[..32]),
        pieces: zip::layout(entries),
        file: None,
        quiet: false,
        view: None,
    };
    answer.send(&headers).await
}

pub async fn all(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    method: Method,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = open(&app, &slug, user.as_ref(), &headers).await?;
    share.check_readable()?;
    let files = share.files(&app).await?;
    // Without them, the zip would look complete.
    if files.iter().any(|file| file.scanning) {
        return Err(being_checked());
    }
    let files: Vec<File> = files.into_iter().filter(|file| file.quarantine.is_none()).collect();
    if files.is_empty() {
        return Err(Fail::forbidden("An admin of this server holds these files back"));
    }
    // Changes when a file is held back, so that a half download does not go on with another zip.
    let mut version = blake3::Hasher::new();
    files.iter().for_each(|file| _ = version.update(file.id.as_bytes()));
    let pieces = zip::layout(entries(&app, &share, &files)?);
    let title = bf_core::filename::local_name(if share.title.is_empty() {
        bf_core::PRODUCT_NAME
    } else {
        &share.title
    });
    let etag = format!("\"{}\"", &version.finalize().to_hex()[..32]);
    let answer = Answer {
        app: app.0,
        own: user.is_some_and(|user| share.owner == Some(user.id)),
        live: share.id.clone(),
        share: Some(share),
        visitor,
        method,
        name: format!("{title}.zip"),
        etag,
        pieces,
        file: None,
        quiet: false,
        view: None,
    };
    answer.send(&headers).await
}

fn entry(app: &App, share: &str, file: &File, created: i64) -> Result<zip::Entry> {
    Ok(zip::Entry {
        data: file.data(app, share)?,
        name: file.path.clone(),
        size: file.size as u64,
        crc: file.crc.unwrap_or_default() as u32,
        modified: file.modified.unwrap_or(created),
    })
}

fn entries(app: &App, share: &Share, files: &[File]) -> Result<Vec<zip::Entry>> {
    let entry = |file| entry(app, &share.id, file, share.created);
    files.iter().map(entry).collect()
}

/// Known before the download, because nothing is compressed.
pub fn zip_size(app: &App, share: &Share, files: &[File]) -> Option<u64> {
    let files: Vec<File> = files.iter().filter(|file| file.quarantine.is_none()).cloned().collect();
    let entries = entries(app, share, &files).ok()?;
    Some(zip::layout(entries).iter().map(Piece::size).sum())
}

/// What a browser can show without running anything, and the type that forces it to do just that
pub fn viewer(path: &str) -> Option<(&'static str, &'static str)> {
    let ending = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ending.as_str() {
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "png" => ("image", "image/png"),
        "gif" => ("image", "image/gif"),
        "webp" => ("image", "image/webp"),
        "avif" => ("image", "image/avif"),
        "bmp" => ("image", "image/bmp"),
        // Only Safari shows these.
        "heic" | "heif" => ("heic", "image/heic"),
        // The page takes the finished picture out of them. Nobody here opens them.
        "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" | "rwl" | "pef" | "srw" | "dng" => {
            ("raw", "application/octet-stream")
        }
        "psd" | "psb" => ("psd", "application/octet-stream"),
        // Almost all of them are a PDF inside.
        "ai" => ("ai", "application/pdf"),
        "mp4" | "m4v" | "mov" => ("video", "video/mp4"),
        "webm" => ("video", "video/webm"),
        "mp3" => ("audio", "audio/mpeg"),
        "m4a" => ("audio", "audio/mp4"),
        "aac" => ("audio", "audio/aac"),
        "ogg" | "oga" | "opus" => ("audio", "audio/ogg"),
        "wav" => ("audio", "audio/wav"),
        "flac" => ("audio", "audio/flac"),
        "pdf" => ("pdf", "application/pdf"),
        // Also HTML and SVG: as text they are harmless.
        "txt" | "md" | "log" | "csv" | "json" | "xml" | "yml" | "yaml" | "toml" | "ini" | "conf" | "srt" | "html"
        | "htm" | "svg" | "css" | "js" | "ts" | "py" | "rs" | "c" | "h" | "cpp" | "cs" | "java" | "go" | "php"
        | "rb" | "sh" | "sql" => ("text", "text/plain; charset=utf-8"),
        _ => return None,
    })
}

/// A file inside the page instead of a download. It may not load or run anything.
pub async fn view(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    method: Method,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = open(&app, &slug, user.as_ref(), &headers).await?;
    look(app, user, visitor, method, share, &id, &headers).await
}

pub async fn room_view(
    app: S,
    Anybody(user): Anybody,
    visitor: Visitor,
    method: Method,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = crate::rooms::open(&app, &slug, &id, user.as_ref(), &headers).await?;
    look(app, user, visitor, method, share, &id, &headers).await
}

async fn look(
    app: S,
    user: Option<User>,
    visitor: Visitor,
    method: Method,
    share: Share,
    id: &str,
    headers: &HeaderMap,
) -> Result<Response> {
    let file = share.file(&app, id).await?;
    let Some((_, kind)) = viewer(&file.path).filter(|_| !share.as_zip && file.quarantine.is_none()) else {
        return Err(Fail::not_found());
    };
    let pieces = vec![Piece::File {
        data: file.data(&app, &share.id)?,
        start: 0,
        size: file.size as u64,
    }];
    let etag = format!("\"{}\"", file.id);
    let answer = Answer {
        app: app.0,
        own: user.is_some_and(|user| share.owner == Some(user.id)),
        live: share.id.clone(),
        share: Some(share),
        visitor,
        method,
        name: String::new(),
        etag,
        pieces,
        file: None,
        quiet: false,
        view: Some(kind),
    };
    answer.send(headers).await
}

/// The small picture that the sender made
pub async fn thumb(
    app: S,
    Anybody(user): Anybody,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = Share::by_slug(&app, &slug).await?;
    share.check_visit(&app, user.as_ref(), &headers).await?;
    small(&app, &share, &id).await
}

pub async fn room_thumb(
    app: S,
    Anybody(user): Anybody,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = crate::rooms::open(&app, &slug, &id, user.as_ref(), &headers).await?;
    small(&app, &share, &id).await
}

async fn small(app: &App, share: &Share, id: &str) -> Result<Response> {
    let file = share.file(app, id).await?;
    if !file.thumb || share.as_zip || file.quarantine.is_some() {
        return Err(Fail::not_found());
    }
    let path = app.thumb(&file.at, &share.id, id)?;
    let bytes = tokio::fs::read(path).await.map_err(|_| Fail::not_found())?;
    Response::builder()
        .header(
            header::CONTENT_TYPE,
            crate::pages::picture_kind(&bytes).unwrap_or("application/octet-stream"),
        )
        .header(header::CACHE_CONTROL, "private, max-age=86400")
        .body(Body::from(bytes))
        .map_err(Fail::internal)
}

struct Answer {
    app: Arc<App>,
    /// Ends the download when this ends
    live: String,
    /// Missing: a whole room
    share: Option<Share>,
    visitor: Visitor,
    method: Method,
    name: String,
    etag: String,
    pieces: Vec<Piece>,
    file: Option<String>,
    /// The owner looks at their own files.
    own: bool,
    quiet: bool,
    /// Shown in the page, with this type
    view: Option<&'static str>,
}

impl Answer {
    async fn send(self, headers: &HeaderMap) -> Result<Response> {
        let total: u64 = self.pieces.iter().map(Piece::size).sum();
        // A download goes on only if the content is still the same.
        let same = headers
            .get(header::IF_RANGE)
            .is_none_or(|v| v.as_bytes() == self.etag.as_bytes());
        let range = headers
            .get(header::RANGE)
            .filter(|_| same)
            .and_then(|v| v.to_str().ok())
            .map(|v| range(v, total));
        let mut response = Response::builder()
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, &self.etag)
            .header(header::CACHE_CONTROL, "private, no-cache")
            .header(header::CONTENT_TYPE, self.view.unwrap_or("application/octet-stream"));
        response = if self.view.is_some() {
            response
                .header(header::CONTENT_DISPOSITION, "inline")
                .header(
                    header::CONTENT_SECURITY_POLICY,
                    "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'self'",
                )
                .header(header::X_FRAME_OPTIONS, "SAMEORIGIN")
                .header("cross-origin-resource-policy", "same-origin")
        } else {
            response.header(header::CONTENT_DISPOSITION, attachment(&self.name))
        };
        let (start, end) = match range {
            None | Some(Range::Ignore) => (0, total),
            Some(Range::Part(start, end)) => {
                response = response
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_RANGE, format!("bytes {start}-{}/{total}", end - 1));
                (start, end)
            }
            Some(Range::Outside) => {
                return response
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                    .body(Body::empty())
                    .map_err(Fail::internal);
            }
        };
        response = response.header(header::CONTENT_LENGTH, end - start);
        if self.method == Method::HEAD {
            return response.body(Body::empty()).map_err(Fail::internal);
        }
        // Going on with a download is not another one.
        if start == 0 && self.view.is_none() && !self.quiet {
            self.count().await?;
        }
        let pieces = zip::cut(self.pieces, start, end).into();
        let cut = self.app.hub.downloading(&self.live);
        let far = (!bf_core::net::is_near(self.visitor.ip)).then(|| Arc::new(Far::new(&self.app)));
        response
            .body(stream(self.app, pieces, cut, far))
            .map_err(Fail::internal)
    }

    async fn count(&self) -> Result<()> {
        let id = self.share.as_ref().map(|share| &share.id);
        sqlx::query("UPDATE shares SET downloads = downloads + 1 WHERE id = ?")
            .bind(id)
            .execute(&self.app.db)
            .await?;
        if let Some(file) = &self.file {
            sqlx::query("UPDATE files SET downloads = downloads + 1 WHERE id = ?")
                .bind(file)
                .execute(&self.app.db)
                .await?;
        }
        // In a room, everybody loads everything all the time. That is no news.
        if let Some(share) = self.share.as_ref().filter(|share| !self.own && share.room_id.is_none()) {
            tell_owner(&self.app, share).await?;
        }
        crate::stats::count(&self.app, "downloads", 1).await?;
        let what = if self.file.is_some() {
            "Download of one file started"
        } else {
            "Download of everything started"
        };
        let entry = self.app.log(Category::Download, what).ip(self.visitor.ip);
        match id {
            Some(id) => entry.share(id).await,
            None => entry.await,
        }
        Ok(())
    }
}

/// Somebody who loads fifty files one by one is one piece of news.
async fn tell_owner(app: &App, share: &Share) -> Result<()> {
    let Some(owner) = &share.owner else { return Ok(()) };
    let now = bf_core::now_ms();
    let done = sqlx::query(
        "INSERT INTO pickups (share_id, user_id, time) SELECT ?1, ?2, ?3
         WHERE EXISTS (SELECT 1 FROM devices WHERE user_id = ?2)
           AND NOT EXISTS (SELECT 1 FROM pickups WHERE share_id = ?1 AND time > ?3 - ?4)",
    )
    .bind(&share.id)
    .bind(owner)
    .bind(now)
    .bind(ONE_VISIT)
    .execute(&app.db)
    .await?;
    if done.rows_affected() > 0 {
        app.devices.tell_user(app, owner).await?;
    }
    Ok(())
}

/// What is being read right now
enum Reader {
    Disk(tokio::fs::File),
    /// The next bytes are fetched while the last ones are still on their way to the visitor.
    Cloud(Cloud),
}

struct Cloud {
    storage: Arc<S3>,
    object: String,
    /// What was asked for already ends here.
    asked: u64,
    end: u64,
    next: Option<tokio::task::JoinHandle<std::io::Result<Vec<u8>>>>,
}

impl Cloud {
    fn ask(&mut self) {
        let (storage, object, start) = (self.storage.clone(), self.object.clone(), self.asked);
        let size = CLOUD_CHUNK.min(self.end - start);
        self.asked += size;
        self.next = (size > 0).then(|| {
            tokio::spawn(async move {
                let answer = storage.get(&object, start, size).await;
                answer.map_err(|trouble| std::io::Error::other(trouble.text))
            })
        });
    }

    async fn read(&mut self) -> std::io::Result<Vec<u8>> {
        let Some(next) = self.next.take() else {
            return Ok(Vec::new());
        };
        let data = next.await.map_err(std::io::Error::other)??;
        self.ask();
        Ok(data)
    }
}

impl Drop for Cloud {
    fn drop(&mut self) {
        if let Some(next) = &self.next {
            next.abort();
        }
    }
}

impl Reader {
    async fn open(app: &App, data: Data, start: u64, size: u64) -> std::io::Result<Self> {
        let mut spot = data.spot;
        let mut again = true;
        loop {
            match spot {
                Spot::Disk(path) => match tokio::fs::File::open(&path).await {
                    Ok(mut file) => {
                        file.set_max_buf_size(CHUNK);
                        file.seek(SeekFrom::Start(start)).await?;
                        return Ok(Self::Disk(file));
                    }
                    // It was moved since the download began.
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound && again => {
                        again = false;
                        spot = app.locate(&data.id).await.map_err(|_| e)?;
                    }
                    Err(e) => return Err(e),
                },
                Spot::Cloud(object) => {
                    let storage = app
                        .s3()
                        .ok_or_else(|| std::io::Error::other("the S3 storage is not set up"))?;
                    let mut cloud = Cloud {
                        storage,
                        object,
                        asked: start,
                        end: start + size,
                        next: None,
                    };
                    cloud.ask();
                    return Ok(Self::Cloud(cloud));
                }
            }
        }
    }

    async fn read(&mut self, left: u64) -> std::io::Result<Vec<u8>> {
        match self {
            Self::Disk(file) => {
                let mut buffer = Vec::with_capacity(CHUNK.min(left as usize));
                file.take(left.min(CHUNK as u64)).read_buf(&mut buffer).await?;
                Ok(buffer)
            }
            Self::Cloud(cloud) => cloud.read().await,
        }
    }
}

fn stream(app: Arc<App>, pieces: VecDeque<Piece>, cut: Arc<CancellationToken>, far: Option<Arc<Far>>) -> Body {
    let open: Option<(Reader, u64)> = None;
    Body::from_stream(futures_util::stream::try_unfold(
        (pieces, open),
        move |(mut pieces, mut open)| {
            let (cut, app, far) = (cut.clone(), app.clone(), far.clone());
            async move {
                if cut.is_cancelled() || app.stop.is_cancelled() {
                    return Err(std::io::Error::other("the link was withdrawn or the server stops"));
                }
                if open.is_none() {
                    match pieces.pop_front() {
                        None => return Ok(None),
                        Some(Piece::Bytes(bytes)) => return Ok(Some((bytes, (pieces, None)))),
                        Some(Piece::File { data, start, size }) => {
                            open = Some((Reader::open(&app, data, start, size).await?, size));
                        }
                    }
                }
                let Some((mut reader, left)) = open else {
                    return Ok(None);
                };
                let buffer = reader.read(left).await?;
                let read = buffer.len() as u64;
                if read == 0 && left > 0 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                far.iter().for_each(|far| far.sent(buffer.len()));
                let open = (left > read).then_some((reader, left - read));
                Ok(Some((Bytes::from(buffer), (pieces, open))))
            }
        },
    ))
}

#[derive(Debug, PartialEq)]
enum Range {
    /// End not included
    Part(u64, u64),
    Outside,
    /// Several ranges or nonsense. Then the whole file is a correct answer.
    Ignore,
}

fn range(text: &str, total: u64) -> Range {
    let Some((first, last)) = text.strip_prefix("bytes=").and_then(|r| r.split_once('-')) else {
        return Range::Ignore;
    };
    let (start, end) = match (first.trim().parse::<u64>(), last.trim()) {
        (Ok(start), "") => (start, total),
        (Ok(start), last) => match last.parse::<u64>() {
            Ok(last) if last >= start => (start, total.min(last.saturating_add(1))),
            _ => return Range::Ignore,
        },
        (Err(_), last) if first.trim().is_empty() => match last.parse::<u64>() {
            Ok(0) => return Range::Outside,
            Ok(count) => (total.saturating_sub(count), total),
            Err(_) => return Range::Ignore,
        },
        _ => return Range::Ignore,
    };
    if start < end {
        Range::Part(start, end)
    } else {
        Range::Outside
    }
}

/// Always "save as", with the name for old and new browsers.
fn attachment(name: &str) -> HeaderValue {
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | '%') || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let exact: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    HeaderValue::from_str(&format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{exact}"))
        .unwrap_or(HeaderValue::from_static("attachment"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(range("bytes=0-", 10), Range::Part(0, 10));
        assert_eq!(range("bytes=4-6", 10), Range::Part(4, 7));
        assert_eq!(range("bytes=4-600", 10), Range::Part(4, 10));
        assert_eq!(range("bytes=-3", 10), Range::Part(7, 10));
        assert_eq!(range("bytes=-30", 10), Range::Part(0, 10));
        assert_eq!(range("bytes=10-", 10), Range::Outside);
        assert_eq!(range("bytes=0-", 0), Range::Outside);
        for nonsense in [
            "bytes=6-4",
            "bytes=0-1,3-4",
            "lines=1-2",
            "bytes=",
            "bytes=a-b",
            "bytes=18446744073709551616-",
        ] {
            assert_eq!(range(nonsense, 10), Range::Ignore, "{nonsense}");
        }
        assert_eq!(range("bytes=0-18446744073709551615", 10), Range::Part(0, 10));
    }

    #[test]
    fn hostile_names_stay_inside_the_header() {
        let value = attachment("a\"; x=\"\r\nSet-Cookie: ü.html");
        assert_eq!(
            value.to_str().unwrap(),
            "attachment; filename=\"a_; x=___Set-Cookie: _.html\"; filename*=UTF-8''a%22%3B%20x%3D%22%0D%0ASet-Cookie%3A%20%C3%BC.html"
        );
    }
}
