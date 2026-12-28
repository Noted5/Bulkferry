//! Bodies for the page: short texts, and files that are read while they are sent.

use crate::limiter::PIECE;
use crate::node::Inner;
use hyper::body::{Body, Bytes, Frame, Incoming, SizeHint};
use std::io::{Error, ErrorKind, Result, Write};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use tokio::sync::mpsc;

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
pub async fn next(body: &mut Incoming) -> Option<std::result::Result<Bytes, hyper::Error>> {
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
