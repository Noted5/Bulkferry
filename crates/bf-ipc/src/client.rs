//! The side of the window and the menu entry. It blocks, so call it from a background thread.

use crate::{Command, MAX_LINE, Push, Reply, Request, name};
use interprocess::local_socket::{ConnectOptions, Stream};
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;

#[derive(Debug)]
pub enum Problem {
    /// No agent answers.
    NotRunning(io::Error),
    /// The agent says why it cannot do this.
    Refused(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRunning(_) => f.write_str("Bulkferry is not running. Start it again"),
            Self::Refused(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Problem {}

fn open(data_dir: &Path, request: &Request) -> io::Result<BufReader<Stream>> {
    let mut stream = ConnectOptions::new().name(name(data_dir)?).connect_sync()?;
    #[cfg(windows)]
    {
        // The name can be guessed, and whoever is first has it. Another account of this computer must not get
        // paths and passwords. On other systems, the socket lies in a folder that only the owner can open.
        let Stream::NamedPipe(pipe) = &stream;
        if !crate::owner::is_own(std::os::windows::io::AsHandle::as_handle(pipe.inner()))? {
            return Err(io::Error::other("another account answers instead of the agent"));
        }
    }
    stream.write_all(&crate::line(request)?)?;
    Ok(BufReader::new(stream))
}

fn read<T: serde::de::DeserializeOwned>(stream: &mut BufReader<Stream>) -> io::Result<T> {
    let mut line = Vec::new();
    stream.by_ref().take(MAX_LINE).read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(serde_json::from_slice(&line)?)
}

/// Asks the agent to do something and waits for its answer.
pub fn send(data_dir: &Path, command: Command) -> Result<Reply, Problem> {
    let reply: Reply = open(data_dir, &Request::Do(command))
        .and_then(|mut stream| read(&mut stream))
        .map_err(Problem::NotRunning)?;
    match reply.problem {
        Some(why) => Err(Problem::Refused(why)),
        None => Ok(reply),
    }
}

/// Everything the window has to show, until the agent ends.
pub struct Watch(BufReader<Stream>);

pub fn watch(data_dir: &Path) -> io::Result<Watch> {
    let request = Request::Watch {
        process: std::process::id(),
    };
    open(data_dir, &request).map(Watch)
}

impl Iterator for Watch {
    type Item = Push;
    fn next(&mut self) -> Option<Push> {
        read(&mut self.0).ok()
    }
}
