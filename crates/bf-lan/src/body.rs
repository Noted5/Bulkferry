//! Bodies of HTTP: short texts, and files that are read while they are sent, or written while they arrive.

use crate::blocks::BLOCK;
use crate::data::Header;
use crate::incoming::Incoming as Files;
use crate::limiter::PIECE;
use crate::node::Inner;
use hyper::StatusCode;
use hyper::body::{Body, Bytes, Frame, Incoming, SizeHint};
use std::io::{Error, ErrorKind, Result, Write};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

/// A phone that goes to sleep stops sending.
pub const SILENCE: Duration = Duration::from_secs(120);

pub enum Out {
    Text(Option<Bytes>),
    File {
        parts: mpsc::Receiver<Result<Bytes>>,
        size: Option<u64>,
    },
}

impl From<&'static str> for Out {
    fn from(text: &'static str) -> Self {
        Self::Text(Some(text.into()))
    }
}

impl From<Vec<u8>> for Out {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Text(Some(bytes.into()))
    }
}

/// Where another thread writes a file for the browser.
pub struct Writer {
    parts: mpsc::Sender<Result<Bytes>>,
    buffer: Vec<u8>,
}

impl Writer {
    pub fn finish(mut self) -> Result<()> {
        self.flush()
    }
}

impl Write for Writer {
    fn write(&mut self, data: &[u8]) -> Result<usize> {
        self.buffer.extend_from_slice(data);
        if self.buffer.len() >= PIECE {
            self.flush()?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let part = Bytes::from(std::mem::take(&mut self.buffer));
        // The browser is gone, so nothing has to be read any more.
        self.parts
            .blocking_send(Ok(part))
            .map_err(|_| ErrorKind::BrokenPipe.into())
    }
}

impl Out {
    /// `work` runs on its own thread and waits whenever the browser is slower. An error cuts the download off,
    /// so the browser does not take half a file for a whole one.
    pub fn produce(size: Option<u64>, work: impl FnOnce(Writer) -> Result<()> + Send + 'static) -> Self {
        let (send, parts) = mpsc::channel(8);
        tokio::task::spawn_blocking(move || {
            let writer = Writer {
                parts: send.clone(),
                buffer: Vec::with_capacity(PIECE),
            };
            if let Err(error) = work(writer) {
                _ = send.blocking_send(Err(Error::other(error)));
            }
        });
        Self::File { parts, size }
    }

    /// The speed limit counts for guests too.
    pub fn limited(self, node: Arc<Inner>) -> Self {
        let Self::File { mut parts, size } = self else {
            return self;
        };
        if !node.limiter.is_on() {
            return Self::File { parts, size };
        }
        let (send, limited) = mpsc::channel(1);
        tokio::spawn(async move {
            while let Some(part) = parts.recv().await {
                node.limiter.take(part.as_ref().map_or(0, Bytes::len)).await;
                if send.send(part).await.is_err() {
                    return;
                }
            }
        });
        Self::File { parts: limited, size }
    }

    /// Every piece waits for the speed limit and as long as the person pauses. `count` hears how much has left.
    pub fn paced(
        self,
        node: Arc<Inner>,
        mut held: watch::Receiver<bool>,
        count: impl Fn(usize) + Send + 'static,
    ) -> Self {
        let Self::File { mut parts, size } = self else {
            return self;
        };
        let (send, paced) = mpsc::channel(1);
        tokio::spawn(async move {
            while let Some(part) = parts.recv().await {
                let length = part.as_ref().map_or(0, Bytes::len);
                // Without a sender, nobody can pause any more.
                _ = held.wait_for(|held| !held).await;
                node.limiter.take(length).await;
                count(length);
                if send.send(part).await.is_err() {
                    return;
                }
            }
        });
        Self::File { parts: paced, size }
    }
}

impl Body for Out {
    type Data = Bytes;
    type Error = Error;

    fn poll_frame(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>>>> {
        let part = match &mut *self {
            Self::Text(text) => text.take().filter(|text| !text.is_empty()).map(Ok),
            Self::File { parts, .. } => ready!(parts.poll_recv(context)),
        };
        Poll::Ready(part.map(|part| part.map(Frame::data)))
    }

    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Text(text) => SizeHint::with_exact(text.as_ref().map_or(0, |text| text.len() as u64)),
            Self::File { size: Some(size), .. } => SizeHint::with_exact(*size),
            Self::File { size: None, .. } => SizeHint::default(),
        }
    }
}

/// The next piece of what a browser sends.
async fn next(body: &mut Incoming) -> Option<std::result::Result<Bytes, hyper::Error>> {
    loop {
        let frame = std::future::poll_fn(|context| Pin::new(&mut *body).poll_frame(context)).await?;
        match frame {
            Ok(frame) => {
                if let Ok(data) = frame.into_data() {
                    return Some(Ok(data));
                }
            }
            Err(error) => return Some(Err(error)),
        }
    }
}

/// Many programs miss an answer that comes before they have sent everything, so the rest is read first. Not for long.
pub async fn drain(body: &mut Incoming) {
    let rest = async { while let Some(Ok(_)) = next(body).await {} };
    _ = timeout(Duration::from_secs(2), rest).await;
}

/// Everything that somebody sends, up to a limit. `None` if it is more, or if it does not come.
pub async fn collect(body: &mut Incoming, limit: usize) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    while let Some(part) = timeout(SILENCE, next(body)).await.ok()? {
        all.extend_from_slice(&part.ok()?);
        if all.len() > limit {
            return None;
        }
    }
    Some(all)
}

/// Writes a body into an accepted file, block by block. The other side can send the same file again after a mistake.
/// `sha256` is what the whole file should have.
pub async fn store(
    files: &Arc<Files>,
    file: u32,
    size: u64,
    body: &mut Incoming,
    sha256: Option<&[u8; 32]>,
) -> std::result::Result<(), StatusCode> {
    let mut hash = crate::identity::sha256();
    let (mut block, mut offset, mut open) = (Vec::with_capacity(BLOCK), 0_u64, true);
    while open {
        let mut part = match timeout(SILENCE, next(body)).await {
            Ok(Some(Ok(part))) => part,
            Ok(None) => {
                open = false;
                Bytes::new()
            }
            _ => return Err(StatusCode::BAD_REQUEST),
        };
        if offset + (block.len() + part.len()) as u64 > size {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        while !part.is_empty() || (!open && !block.is_empty()) {
            block.extend_from_slice(&part.split_to(part.len().min(BLOCK - block.len())));
            if open && block.len() < BLOCK {
                break;
            }
            let data = std::mem::replace(&mut block, Vec::with_capacity(BLOCK));
            let header = Header {
                file,
                offset,
                length: data.len() as u32,
                hash: blake3::hash(&data).into(),
            };
            offset += data.len() as u64;
            if let Some(expected) = sha256 {
                hash.update(&data);
                // Before the last block is written, because that one completes the file.
                if offset == size && hash.fork_finish().as_ref() != expected {
                    files.fail(file, "It arrived damaged");
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
            }
            let to = files.clone();
            let stored = tokio::task::spawn_blocking(move || to.store(&header, &data)).await;
            if !matches!(stored, Ok(Ok(()))) {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
    }
    if offset == size {
        Ok(())
    } else {
        Err(StatusCode::BAD_REQUEST)
    }
}
