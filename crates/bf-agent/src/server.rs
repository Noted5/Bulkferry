//! Accepts the window and the menu entry, one task per connection.

use crate::agent::Input;
use bf_ipc::{MAX_LINE, Push, Reply, Request};
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::tokio::{Listener, Stream};
use std::io;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::{mpsc, oneshot, watch};

/// Where the agent leaves news for one window.
pub struct Window {
    pub process: u32,
    /// The newest state as a finished line. A slow window skips older ones.
    pub state: watch::Sender<Arc<Vec<u8>>>,
    pub push: mpsc::UnboundedSender<Push>,
}

pub async fn listen(listener: Listener, agent: mpsc::UnboundedSender<Input>) {
    let mut id = 0;
    loop {
        id += 1;
        match listener.accept().await {
            Ok(stream) => _ = tokio::spawn(serve(id, stream, agent.clone())),
            // Without a pause, a lasting problem would keep the processor busy.
            Err(_) => tokio::time::sleep(std::time::Duration::from_secs(1)).await,
        }
    }
}

async fn serve(id: u64, stream: Stream, agent: mpsc::UnboundedSender<Input>) -> io::Result<()> {
    let mut lines = BufReader::new(&stream);
    let mut line = Vec::new();
    (&mut lines).take(MAX_LINE).read_until(b'\n', &mut line).await?;
    match serde_json::from_slice(&line)? {
        Request::Do(command) => {
            let (send, receive) = oneshot::channel();
            _ = agent.send(Input::Do(command, send));
            let reply = receive.await.unwrap_or_else(|_| Reply {
                problem: Some("Bulkferry is closing".into()),
                id: None,
            });
            (&stream).write_all(&bf_ipc::line(&reply)?).await
        }
        Request::Watch { process } => {
            let (state, mut states) = watch::channel(Arc::default());
            let (push, mut pushes) = mpsc::unbounded_channel();
            _ = agent.send(Input::Watch(id, Window { process, state, push }));
            let write = async {
                loop {
                    // The state goes first, so the window knows what it has to show.
                    let line = tokio::select! {
                        biased;
                        changed = states.changed() => match changed {
                            Ok(()) => states.borrow_and_update().clone(),
                            Err(_) => return Ok(()),
                        },
                        Some(push) = pushes.recv() => Arc::new(bf_ipc::line(&push)?),
                    };
                    (&stream).write_all(&line).await?;
                }
            };
            // A window says nothing more, so this ends when it closes.
            let closed = async { lines.read_u8().await.map(|_| ()) };
            let result = tokio::select! { result = write => result, result = closed => result };
            _ = agent.send(Input::Gone(id));
            result
        }
    }
}
