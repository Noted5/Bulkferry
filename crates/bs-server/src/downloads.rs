//! Downloads through a link. What strangers uploaded is never shown, only saved.

use crate::app::{App, S};
use crate::error::{Fail, Result};
use crate::log::Category;
use crate::shares::{File, Share, Status};
use crate::web::Visitor;
use crate::zip::{self, Piece};
use axum::body::{Body, Bytes};
use axum::extract::Path;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use std::collections::VecDeque;
use std::io::SeekFrom;
use std::sync::Arc;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};
use tokio_util::sync::CancellationToken;

const CHUNK: usize = 256 * 1024;

async fn open(app: &App, slug: &str, headers: &HeaderMap) -> Result<Share> {
    let share = Share::by_slug(app, slug).await?;
    share.check_unlocked(app, headers)?;
    if share.status != Status::Ready {
        return Err(Fail::conflict(
            "still_uploading",
            "The files are still being uploaded. Try again when it is finished",
        ));
    }
    // After restoring an older backup, a link can be back without its files.
    if !tokio::fs::try_exists(app.folder(&share.id)).await? {
        return Err(Fail::new(
            StatusCode::GONE,
            "files_gone",
            "The files of this link are no longer on the server",
        ));
    }
    Ok(share)
}

pub async fn file(
    app: S,
    visitor: Visitor,
    method: Method,
    Path((slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = open(&app, &slug, &headers).await?;
    if share.as_zip {
        return Err(Fail::not_found());
    }
    let file = share.file(&app, &id).await?;
    if file.quarantine.is_some() {
        return Err(Fail::forbidden("An admin of this server holds this file back"));
    }
    let name = file.path.rsplit('/').next().unwrap_or_default().to_owned();
    let pieces = vec![Piece::File {
        path: app.folder(&share.id).join(&file.id),
        start: 0,
        size: file.size as u64,
    }];
    let answer = Answer {
        app: app.0,
        share,
        visitor,
        method,
        name,
        etag: format!("\"{}\"", file.id),
        pieces,
        file: Some(file.id),
    };
    answer.send(&headers).await
}

pub async fn all(
    app: S,
    visitor: Visitor,
    method: Method,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    let share = open(&app, &slug, &headers).await?;
    let files: Vec<File> = share
        .files(&app)
        .await?
        .into_iter()
        .filter(|file| file.quarantine.is_none())
        .collect();
    if files.is_empty() {
        return Err(Fail::forbidden("An admin of this server holds these files back"));
    }
    // Changes when a file is held back, so that a half download does not go on with another zip.
    let mut version = blake3::Hasher::new();
    files.iter().for_each(|file| _ = version.update(file.id.as_bytes()));
    let pieces = zip::layout(entries(&app, &share, &files));
    let title = bs_core::filename::local_name(if share.title.is_empty() {
        bs_core::PRODUCT_NAME
    } else {
        &share.title
    });
    let etag = format!("\"{}\"", &version.finalize().to_hex()[..32]);
    let answer = Answer {
        app: app.0,
        share,
        visitor,
        method,
        name: format!("{title}.zip"),
        etag,
        pieces,
        file: None,
    };
    answer.send(&headers).await
}

fn entries(app: &App, share: &Share, files: &[File]) -> Vec<zip::Entry> {
    let folder = app.folder(&share.id);
    files
        .iter()
        .map(|file| zip::Entry {
            path: folder.join(&file.id),
            name: file.path.clone(),
            size: file.size as u64,
            crc: file.crc.unwrap_or_default() as u32,
            modified: file.modified.unwrap_or(share.created),
        })
        .collect()
}

/// Known before the download, because nothing is compressed.
pub fn zip_size(app: &App, share: &Share, files: &[File]) -> u64 {
    let files: Vec<File> = files.iter().filter(|file| file.quarantine.is_none()).cloned().collect();
    zip::layout(entries(app, share, &files)).iter().map(Piece::size).sum()
}

struct Answer {
    app: Arc<App>,
    share: Share,
    visitor: Visitor,
    method: Method,
    name: String,
    etag: String,
    pieces: Vec<Piece>,
    file: Option<String>,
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
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_DISPOSITION, attachment(&self.name));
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
        if start == 0 {
            self.count().await?;
        }
        let pieces = zip::cut(self.pieces, start, end).into();
        let cut = self.app.hub.downloading(&self.share.id);
        response
            .body(stream(pieces, cut, self.app.stop.clone()))
            .map_err(Fail::internal)
    }

    async fn count(&self) -> Result<()> {
        sqlx::query("UPDATE shares SET downloads = downloads + 1 WHERE id = ?")
            .bind(&self.share.id)
            .execute(&self.app.db)
            .await?;
        if let Some(file) = &self.file {
            sqlx::query("UPDATE files SET downloads = downloads + 1 WHERE id = ?")
                .bind(file)
                .execute(&self.app.db)
                .await?;
        }
        let what = if self.file.is_some() {
            "Download of one file started"
        } else {
            "Download of everything started"
        };
        self.app
            .log(Category::Download, what)
            .share(&self.share.id)
            .ip(self.visitor.ip)
            .await;
        Ok(())
    }
}

fn stream(pieces: VecDeque<Piece>, cut: Arc<CancellationToken>, stop: CancellationToken) -> Body {
    let open: Option<(tokio::fs::File, u64)> = None;
    Body::from_stream(futures_util::stream::try_unfold(
        (pieces, open),
        move |(mut pieces, mut open)| {
            let (cut, stop) = (cut.clone(), stop.clone());
            async move {
                if cut.is_cancelled() || stop.is_cancelled() {
                    return Err(std::io::Error::other("the link was withdrawn or the server stops"));
                }
                if open.is_none() {
                    match pieces.pop_front() {
                        None => return Ok(None),
                        Some(Piece::Bytes(bytes)) => return Ok(Some((bytes, (pieces, None)))),
                        Some(Piece::File { path, start, size }) => {
                            let mut file = tokio::fs::File::open(path).await?;
                            file.set_max_buf_size(CHUNK);
                            file.seek(SeekFrom::Start(start)).await?;
                            open = Some((file, size));
                        }
                    }
                }
                let Some((mut file, left)) = open else { return Ok(None) };
                let mut buffer = Vec::with_capacity(CHUNK.min(left as usize));
                let read = (&mut file).take(left.min(CHUNK as u64)).read_buf(&mut buffer).await? as u64;
                if read == 0 && left > 0 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                let open = (left > read).then_some((file, left - read));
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
