//! A control connection. Two tasks read and write, so pings keep going whatever happens above.

use crate::Error;
use crate::message::{Message, SMALL};
use crate::tls::Stream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _, ReadHalf, WriteHalf};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;

const PING_EVERY: Duration = Duration::from_secs(5);
const SILENCE: Duration = Duration::from_secs(20);
/// Lists with thousands of files. Many of them at once would fill the memory, and strangers can send them too.
pub(crate) static LONG: Semaphore = Semaphore::const_new(3);

pub struct Control {
    outbox: Option<mpsc::Sender<Message>>,
    inbox: mpsc::Receiver<Result<Message, Error>>,
    limit: Arc<AtomicUsize>,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
}

impl Control {
    /// `limit` counts from the second message on. The first one is always small.
    /// It has to be known now, because the second message can arrive at any moment.
    pub fn new(stream: Stream, limit: usize) -> Self {
        let (read, write) = tokio::io::split(stream);
        let (outbox, to_write) = mpsc::channel(16);
        let (to_inbox, inbox) = mpsc::channel(16);
        let limit = Arc::new(AtomicUsize::new(limit));
        let reader = tokio::spawn(read_all(read, to_inbox, limit.clone()));
        let writer = tokio::spawn(write_all(write, to_write));
        Self {
            outbox: Some(outbox),
            inbox,
            limit,
            reader,
            writer,
        }
    }

    /// Largest message that may arrive now.
    pub fn allow(&self, bytes: usize) {
        self.limit.store(bytes, Ordering::Relaxed);
    }

    pub async fn send(&self, message: Message) -> Result<(), Error> {
        let outbox = self.outbox.as_ref().expect("not closed");
        outbox
            .send(message)
            .await
            .map_err(|_| Error::lost("the other device is gone"))
    }

    /// The next message. Can be used in `select!` without losing anything.
    pub async fn receive(&mut self) -> Result<Message, Error> {
        self.inbox
            .recv()
            .await
            .unwrap_or_else(|| Err(Error::lost("the other device closed the connection")))
    }

    /// Sends what is still waiting and then closes.
    pub async fn close(mut self) {
        self.outbox = None;
        _ = timeout(Duration::from_secs(5), &mut self.writer).await;
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.reader.abort();
        self.writer.abort();
    }
}

async fn read_all(mut stream: ReadHalf<Stream>, inbox: mpsc::Sender<Result<Message, Error>>, limit: Arc<AtomicUsize>) {
    let mut first = true;
    loop {
        let limit = || if first { SMALL } else { limit.load(Ordering::Relaxed) };
        let result = match timeout(SILENCE, read_message(&mut stream, limit)).await {
            Ok(result) => result,
            Err(_) => Err(Error::lost("no sign of life for 20 seconds")),
        };
        first = false;
        if matches!(result, Ok(Message::Ping)) {
            continue;
        }
        let failed = result.is_err();
        if inbox.send(result).await.is_err() || failed {
            return;
        }
    }
}

async fn write_all(mut stream: WriteHalf<Stream>, mut outbox: mpsc::Receiver<Message>) {
    loop {
        let message = match timeout(PING_EVERY, outbox.recv()).await {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(_) => Message::Ping,
        };
        let write = async {
            stream.write_all(&message.encode()).await?;
            stream.flush().await
        };
        if !matches!(timeout(SILENCE, write).await, Ok(Ok(()))) {
            return;
        }
    }
    _ = timeout(Duration::from_secs(1), stream.shutdown()).await;
}

async fn read_message(stream: &mut (impl AsyncRead + Unpin), limit: impl Fn() -> usize) -> Result<Message, Error> {
    let length = stream.read_u32().await.map_err(Error::lost)? as usize;
    if length > limit() {
        return Err(Error::protocol(format!("a message of {length} bytes is too long")));
    }
    let _turn = if length > SMALL {
        Some(LONG.acquire().await.map_err(Error::lost)?)
    } else {
        None
    };
    // The buffer grows with what really arrives, so a false length costs nothing.
    let mut body = Vec::new();
    let read = stream
        .take(length as u64)
        .read_to_end(&mut body)
        .await
        .map_err(Error::lost)?;
    if read < length {
        return Err(Error::lost("the message was cut off"));
    }
    Message::decode(&body)
}
