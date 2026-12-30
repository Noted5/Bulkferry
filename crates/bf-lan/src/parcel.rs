//! Files that come through a server instead of the network. The person is asked in the same way, and the files are
//! saved by the same code.

use crate::blocks::{self, BLOCK};
use crate::data::Header;
use crate::incoming::Incoming;
use crate::journal;
use crate::message::{File, Hex, Offer, Reason, TransferId};
use crate::node::{Event, Inner, Node, Peer};
use crate::{BoxFuture, Error};
use bf_core::devices::{DeviceId, Standing, Trust};
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Somebody on the website of a server, and what they want to send
#[derive(Debug, Clone)]
pub struct Outside {
    /// Any text that stays the same for this offer
    pub id: String,
    pub from: String,
    /// Whether they are in the network of the server
    pub near: bool,
    /// Path, size and time of change
    pub files: Vec<(String, u64, Option<i64>)>,
    /// Somebody here made a link for them. Nobody is asked, and they go into this folder.
    pub expected: Option<PathBuf>,
}

impl Outside {
    pub fn transfer(&self) -> TransferId {
        Hex(*blake3::hash(self.id.as_bytes())
            .as_bytes()
            .first_chunk()
            .expect("32 bytes"))
    }

    fn offer(&self) -> Offer {
        let files = self.files.iter().map(|(path, size, modified)| File {
            path: path.clone(),
            size: Some(*size),
            modified: *modified,
            ..File::default()
        });
        Offer {
            transfer: self.transfer(),
            files: files.collect(),
        }
    }

    /// Nobody can trust or remember this one. The next offer has another ID.
    fn peer(&self) -> Peer {
        Peer {
            id: DeviceId(*blake3::hash(self.id.as_bytes()).as_bytes()),
            name: bf_core::filename::local_name(&self.from),
            os: String::new(),
            standing: Standing {
                known: false,
                trust: if self.expected.is_some() {
                    Trust::Trusted
                } else {
                    Trust::Ask
                },
                name_taken: false,
            },
            picture: None,
            guest: true,
            server: Some(self.near),
            localsend: false,
            nameless: true,
            addresses: Vec::new(),
            wake: Vec::new(),
            folder: self.expected.clone(),
        }
    }
}

/// Accepted files that have to be brought here
#[derive(Clone)]
pub struct Parcel {
    node: Arc<Inner>,
    incoming: Arc<Incoming>,
}

impl Node {
    /// Asks the person. `left` ends when the offer is gone. `Err(Ok(..))` is an answer that is not yes.
    pub fn ask_about(
        &self,
        from: Outside,
        left: CancellationToken,
    ) -> BoxFuture<Result<Parcel, Result<Reason, Error>>> {
        let node = self.shared();
        Box::pin(async move {
            let peer = from.peer();
            let gone = async {
                left.cancelled().await;
                Error::Cancelled { by_other: true }
            };
            match node.ask(&peer, from.offer(), gone).await {
                Ok(Ok(incoming)) => Ok(Parcel::start(node, incoming, peer)),
                Ok(Err(reason)) => Err(Ok(reason)),
                Err(error) => Err(Err(error)),
            }
        })
    }

    /// Goes on with files that were accepted before a restart. `None` if nothing is known about them.
    pub fn continue_with(&self, from: Outside) -> BoxFuture<Option<Parcel>> {
        let node = self.shared();
        Box::pin(async move {
            let (transfer, notes) = (from.transfer(), node.notes().to_owned());
            let restored = tokio::task::spawn_blocking(move || {
                let mut plans = journal::plans(&notes).into_iter();
                let plan = plans.find(|plan| plan.offer.as_ref().is_some_and(|offer| offer.transfer == transfer))?;
                Incoming::restore(plan, &notes)
            });
            let incoming = Arc::new(restored.await.ok()??);
            node.keep(incoming.clone());
            Some(Parcel::start(node, incoming, from.peer()))
        })
    }
}

impl Parcel {
    fn start(node: Arc<Inner>, incoming: Arc<Incoming>, peer: Peer) -> Self {
        node.emit(Event::Started {
            transfer: incoming.transfer(),
            peer,
            total: incoming.total,
            files: incoming.shown_files(),
            current: incoming.current.clone(),
            received: incoming.received.subscribe(),
            cancel: incoming.cancel.clone(),
        });
        Self { node, incoming }
    }

    /// The accepted files, by their place in the offer
    pub fn wanted(&self) -> Vec<u32> {
        self.incoming.accepted_ids()
    }

    /// Ranges of bytes that are not here yet: file, start and end. They start and end at whole MiB,
    /// or at the end of the file.
    pub fn missing(&self) -> Vec<(u32, u64, u64)> {
        let have: std::collections::HashMap<_, _> = self.incoming.have().into_iter().collect();
        let mut missing = Vec::new();
        for id in self.wanted() {
            let size = self.incoming.offer.files[id as usize].size.unwrap_or(0);
            let total = blocks::count(size).unwrap_or(0);
            let have = have.get(&id).map_or(&[][..], Vec::as_slice);
            for (from, to) in blocks::missing(total, have) {
                let at = |block: u32| (u64::from(block) * BLOCK as u64).min(size);
                missing.push((id, at(from), at(to)));
            }
        }
        missing
    }

    /// Saves bytes that start at a whole MiB. Blocks its thread.
    pub fn store(&self, file: u32, start: u64, data: &[u8]) -> Result<(), Error> {
        for (index, block) in data.chunks(BLOCK).enumerate() {
            let header = Header {
                file,
                offset: start + (index * BLOCK) as u64,
                length: block.len() as u32,
                hash: blake3::hash(block).into(),
            };
            self.incoming.store(&header, block)?;
        }
        self.incoming.flush_notes();
        Ok(())
    }

    /// Ends when nothing more can be saved: the person cancelled, or the disk is full.
    pub async fn stopped(&self) -> Error {
        tokio::select! {
            () = self.incoming.cancel.cancelled() => Error::Cancelled { by_other: false },
            () = self.incoming.broke.cancelled() => {
                Error::Local(self.incoming.broken.get().expect("set before").to_string())
            }
        }
    }

    pub fn pause(&self) {
        self.incoming.flush_notes();
        self.node.emit(Event::Paused {
            transfer: self.incoming.transfer(),
        });
    }

    /// `false` if something is still missing.
    pub fn finish(&self) -> bool {
        let Some(failed) = self.incoming.result() else {
            return false;
        };
        let bytes = *self.incoming.received.borrow();
        self.node.finished(&self.incoming, &failed, bytes);
        true
    }

    pub async fn give_up(&self, error: &Error) {
        self.node.gave_up(&self.incoming, error).await;
    }
}
