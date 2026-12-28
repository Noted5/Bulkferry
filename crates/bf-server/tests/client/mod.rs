//! A very small HTTP client, so that tests can also misbehave: stop in the middle, or forge headers.
#![allow(dead_code)]

use bf_server::{Config, Server};
use serde_json::Value;
use std::net::SocketAddr;
use std::path::Path;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

pub const MIB: usize = 1 << 20;
pub const PASSWORD: &str = "correct horse battery";

pub struct Answer {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| panic!("no JSON: {} {}", self.status, String::from_utf8_lossy(&self.body)))
    }

    pub fn code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap_or_default().to_owned()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            line.split_once(": ")
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value)
        })
    }

    /// The value of the cookie that this answer sets
    pub fn cookie(&self) -> String {
        self.header("set-cookie")
            .expect("a cookie")
            .split(';')
            .next()
            .unwrap()
            .to_owned()
    }

    #[track_caller]
    pub fn ok(self) -> Value {
        assert!(
            self.status < 300,
            "{} {}",
            self.status,
            String::from_utf8_lossy(&self.body)
        );
        self.json()
    }
}

#[derive(Clone)]
pub struct Client {
    pub address: SocketAddr,
    pub headers: Vec<(String, String)>,
}

impl Client {
    pub fn new(address: SocketAddr) -> Self {
        Self {
            address,
            headers: Vec::new(),
        }
    }

    pub fn with(&self, name: &str, value: &str) -> Self {
        let mut next = self.clone();
        next.headers.push((name.into(), value.into()));
        next
    }

    /// Like a browser that is signed in
    pub fn signed_in(&self, answer: &Answer) -> Self {
        assert!(
            answer.status < 300,
            "{} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        self.with("Cookie", &answer.cookie())
            .with("Origin", &format!("http://{}", self.address))
    }

    pub fn token(&self, token: &Value) -> Self {
        self.with("Authorization", &format!("Bearer {}", token.as_str().unwrap()))
    }

    pub async fn open(&self, method: &str, path: &str, length: Option<usize>) -> TcpStream {
        self.try_open(method, path, length).await.unwrap()
    }

    pub async fn try_open(&self, method: &str, path: &str, length: Option<usize>) -> std::io::Result<TcpStream> {
        let mut head = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        if !self.headers.iter().any(|(name, _)| name == "Host") {
            head += &format!("Host: {}\r\n", self.address);
        }
        for (name, value) in &self.headers {
            head += &format!("{name}: {value}\r\n");
        }
        if let Some(length) = length {
            head += &format!("Content-Length: {length}\r\n");
        }
        let mut stream = TcpStream::connect(self.address).await?;
        stream.write_all((head + "\r\n").as_bytes()).await?;
        Ok(stream)
    }

    pub async fn send(&self, method: &str, path: &str, body: &[u8]) -> Answer {
        let mut stream = self.open(method, path, Some(body.len())).await;
        // The server may answer and close before it has read everything.
        _ = stream.write_all(body).await;
        read(stream).await
    }

    pub async fn get(&self, path: &str) -> Answer {
        read(self.open("GET", path, None).await).await
    }

    pub async fn json(&self, method: &str, path: &str, body: Value) -> Answer {
        self.with("Content-Type", "application/json")
            .send(method, path, body.to_string().as_bytes())
            .await
    }

    pub async fn post(&self, path: &str, body: Value) -> Answer {
        self.json("POST", path, body).await
    }

    pub async fn part(&self, file: &str, n: usize, data: &[u8]) -> Answer {
        let hash = blake3::hash(data).to_hex();
        self.with("Part-Hash", &hash)
            .send("PUT", &format!("/api/v1/uploads/{file}/parts/{n}"), data)
            .await
    }
}

pub async fn read(mut stream: TcpStream) -> Answer {
    let mut all = Vec::new();
    // A connection that is cut still leaves what came before.
    _ = stream.read_to_end(&mut all).await;
    let end = all
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("no answer: {}", String::from_utf8_lossy(&all)));
    let head = String::from_utf8(all[..end].to_vec()).unwrap();
    let mut body = all.split_off(end + 4);
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let mut answer = Answer {
        status,
        head,
        body: Vec::new(),
    };
    if answer.header("transfer-encoding") == Some("chunked") {
        let mut whole = Vec::new();
        while let Some(line) = body.windows(2).position(|w| w == b"\r\n") {
            let size = usize::from_str_radix(std::str::from_utf8(&body[..line]).unwrap(), 16).unwrap();
            if size == 0 || body.len() < line + 2 + size {
                break;
            }
            whole.extend(&body[line + 2..line + 2 + size]);
            body.drain(..line + 4 + size);
        }
        body = whole;
    }
    answer.body = body;
    answer
}

pub fn config(folder: &Path) -> Config {
    let folder = folder.to_string_lossy().into_owned();
    Config::read(|name| match name {
        "BULKFERRY_LISTEN" => Some("127.0.0.1:0".into()),
        "BULKFERRY_DATA" => Some(format!("{folder}/data")),
        "BULKFERRY_FILES" => Some(format!("{folder}/files")),
        _ => None,
    })
    .unwrap()
}

/// A server that is set up, a stranger, and the admin.
pub async fn ready(config: Config) -> (Server, Client, Client) {
    let server = Server::start(config).await.unwrap();
    let stranger = Client::new(server.address);
    let code = server.app.setup_code.lock().unwrap().clone().unwrap();
    let body = serde_json::json!({ "code": code, "name": "Alex", "password": PASSWORD });
    let admin = stranger.signed_in(&stranger.post("/api/v1/setup", body).await);
    use_all_room(&server).await;
    (server, stranger, admin)
}

/// The disk of this computer may be almost full, and a server keeps some of it free.
pub async fn use_all_room(server: &Server) {
    let mut settings = (*server.app.settings()).clone();
    settings.free_percent = 0;
    assert!(server.app.save_settings(settings).await.is_ok());
}

pub async fn stop(server: Server) {
    server.stop();
    server.wait().await;
}

/// Bytes that differ everywhere
pub fn noise(size: usize, seed: u8) -> Vec<u8> {
    let mut out = vec![0; size];
    blake3::Hasher::new_derive_key("test")
        .update(&[seed])
        .finalize_xof()
        .fill(&mut out);
    out
}
