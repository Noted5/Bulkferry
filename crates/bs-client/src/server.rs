//! One server that this computer is connected to.

use crate::Fail;
use crate::address::{Base, guesses};
use crate::http::{Answer, Http, Line};
use hyper::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Mutex, RwLock};
use std::time::Duration;

const USUAL: Duration = Duration::from_secs(30);
/// Longer than the server lets a computer wait
const NEWS: Duration = Duration::from_secs(80);
/// At home, a server answers at once. Away from home, nobody should have to wait for it.
const KNOCK: Duration = Duration::from_secs(2);

/// Everything needed to reach the server again. The key itself belongs into the safe of the system.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    /// The ID of this computer on the server
    pub device: String,
    /// The address that worked when it was connected
    pub address: String,
    pub lan_url: Option<String>,
    pub public_url: Option<String>,
    /// The name of the server
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct About {
    pub name: String,
    /// Version of the server
    pub app: String,
    /// The account that this computer belongs to
    pub user: String,
    pub public_url: Option<String>,
    pub lan_url: Option<String>,
    /// Whether this account may upload
    pub uploads: bool,
    /// Whether the name of a sender may be hidden
    pub anonymous: bool,
    /// Whether it takes links that it cannot read. Servers before 0.2 do not.
    #[serde(default)]
    pub encrypted: bool,
    /// Milliseconds
    pub default_lifetime: Option<i64>,
    pub max_lifetime: Option<i64>,
    pub max_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OfferedFile {
    pub id: String,
    pub path: String,
    pub size: u64,
    pub modified: Option<i64>,
}

/// Files that somebody sends from the website
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Offer {
    pub id: String,
    pub from: String,
    /// They are in the same network as the server.
    pub near: bool,
    pub files: Vec<OfferedFile>,
    pub accepted: bool,
    /// The server has everything.
    pub ready: bool,
    /// They came through a link that this computer made, so nobody has to be asked.
    #[serde(default)]
    pub expected: bool,
    /// The title of that link
    #[serde(default)]
    pub title: String,
}

/// Somebody has downloaded from a link of this account.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Pickup {
    /// Later ones have higher numbers.
    pub id: i64,
    pub link: String,
    pub title: String,
    /// The first file in it
    pub first: Option<String>,
    pub files: usize,
    /// How often that happened with this link lately
    pub times: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct News {
    pub version: String,
    /// Bytes that can still be uploaded
    pub room: u64,
    /// Both are missing if nothing has changed.
    pub server: Option<About>,
    pub offers: Option<Vec<Offer>>,
    /// The newest first. Servers before 0.2 do not have it.
    #[serde(default)]
    pub downloads: Vec<Pickup>,
}

/// Connects this computer with a code from the website. Returns the key.
pub async fn pair(http: &Http, address: &str, code: &str, name: &str) -> Result<(Access, String), Fail> {
    #[derive(Deserialize)]
    struct Paired {
        id: String,
        token: String,
    }
    let mut problem = None;
    for base in guesses(address)? {
        let mut line = Line::new(http.clone(), base.clone());
        line.patience = Duration::from_secs(5);
        // A code must not go to something that is no BulkShare Server.
        let found = line.ask(Method::GET, "/health", None, None, USUAL).await;
        if let Err(fail) = found.and_then(|answer| answer.json::<serde_json::Value>()) {
            // The first guess is the likely one, so its problem says more.
            problem.get_or_insert(fail);
            continue;
        }
        let body = json!({ "code": code, "name": name, "os": std::env::consts::OS });
        let answer = line.ask(Method::POST, "/device/pair", None, Some(&body), USUAL).await?;
        let paired: Paired = answer.json()?;
        let access = Access {
            device: paired.id,
            address: base.to_string(),
            ..Access::default()
        };
        return Ok((access, paired.token));
    }
    Err(match problem {
        Some(Fail::Lost(_)) | None => {
            Fail::Local("Nobody answers at this address. Check it, and whether the server is running".into())
        }
        Some(fail) => fail,
    })
}

pub struct Server {
    pub(crate) http: Http,
    access: RwLock<Access>,
    pub(crate) token: String,
    /// The address in use, and whether it is the one at home
    way: Mutex<Option<Base>>,
    looking: tokio::sync::Mutex<()>,
}

impl Server {
    pub fn new(http: Http, access: Access, token: String) -> Self {
        Self {
            http,
            access: RwLock::new(access),
            token,
            way: Mutex::new(None),
            looking: tokio::sync::Mutex::new(()),
        }
    }

    pub fn access(&self) -> Access {
        self.access.read().unwrap().clone()
    }

    /// Takes over what the server says about its addresses. `true` if that is new.
    pub fn learn(&self, about: &About) -> bool {
        let mut access = self.access.write().unwrap();
        let next = Access {
            lan_url: about.lan_url.clone(),
            public_url: about.public_url.clone(),
            name: about.name.clone(),
            ..access.clone()
        };
        let new = next != *access;
        *access = next;
        new
    }

    /// The address in use. `None` while there is none.
    pub fn address(&self) -> Option<String> {
        self.way.lock().unwrap().as_ref().map(ToString::to_string)
    }

    /// Whether the way in use stays in the home network, as far as the address tells
    pub fn is_at_home(&self) -> bool {
        let access = self.access();
        self.address()
            .is_some_and(|now| Some(&now) != access.public_url.as_ref())
    }

    /// The way that worked last, or a new one
    pub(crate) async fn way(&self) -> Result<Base, Fail> {
        let known = self.way.lock().unwrap().clone();
        match known {
            Some(base) => Ok(base),
            None => self.find().await,
        }
    }

    /// `failed` did not work any more. Another task may have found a new way already.
    pub(crate) fn forget(&self, failed: &Base) {
        self.way.lock().unwrap().take_if(|way| way == failed);
    }

    /// Looks for the best way. The address at home comes first: it is faster, and nothing goes through a tunnel.
    pub async fn find(&self) -> Result<Base, Fail> {
        let before = self.way.lock().unwrap().clone();
        let _turn = self.looking.lock().await;
        let now = self.way.lock().unwrap().clone();
        // Somebody else was faster.
        if let Some(now) = now.filter(|now| Some(now) != before.as_ref()) {
            return Ok(now);
        }
        let access = self.access();
        let mut tried: Vec<Base> = Vec::new();
        let (mut problem, mut unknown) = (None, None);
        for address in [access.lan_url, Some(access.address), access.public_url]
            .into_iter()
            .flatten()
        {
            let Some(base) = Base::parse(&address).filter(|base| !tried.contains(base)) else {
                continue;
            };
            match self.knock(&base, &access.device).await {
                Ok(()) => {
                    *self.way.lock().unwrap() = Some(base.clone());
                    return Ok(base);
                }
                // In another network, another server can live at this address. So this only counts
                // if no address leads to one that knows us.
                Err(fail) if fail.is_unknown_device() => unknown = Some(fail),
                // The public address is the last one, and its problem says most.
                Err(fail) => problem = Some(fail),
            }
            tried.push(base);
        }
        *self.way.lock().unwrap() = None;
        Err(unknown.or(problem).unwrap_or(Fail::Lost("no address".into())))
    }

    /// Without encryption, anybody can be at an address such as 192.168.1.10 in another network.
    /// So the server first proves that it knows our key, and only then we send it.
    async fn knock(&self, base: &Base, device: &str) -> Result<(), Fail> {
        let mut line = Line::new(self.http.clone(), base.clone());
        if base.https {
            line.ask(Method::GET, "/health", None, None, USUAL).await?;
            return Ok(());
        }
        line.patience = KNOCK;
        let mut nonce = [0; 16];
        rustls::crypto::aws_lc_rs::default_provider()
            .secure_random
            .fill(&mut nonce)
            .map_err(|_| Fail::Local("The system has no random numbers".into()))?;
        let nonce: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        let path = format!("/device/hello?id={device}&nonce={nonce}");
        let answer = line.ask(Method::GET, &path, None, None, 2 * KNOCK).await?;
        let key = blake3::hash(self.token.as_bytes());
        let text = format!("{}\n{}\n{nonce}", bs_core::net::HELLO, base.host);
        let expected = blake3::keyed_hash(key.as_bytes(), text.as_bytes());
        let given = answer.json::<serde_json::Value>()?["proof"]
            .as_str()
            .and_then(|proof| blake3::Hash::from_hex(proof).ok());
        if given == Some(expected) {
            Ok(())
        } else {
            Err(Fail::Local(
                "Something else answers at the address of the server".into(),
            ))
        }
    }

    /// Waits for something new. Whoever drops this stops waiting.
    pub async fn news(
        &self,
        line: &mut Option<Line>,
        seen: Option<&str>,
        name: &str,
        receiving: bool,
    ) -> Result<News, Fail> {
        let body = json!({ "seen": seen, "name": name, "receiving": receiving });
        let answer = self.keep(line, Method::POST, "/device/wait", Some(&body), NEWS).await;
        answer?.json()
    }

    /// Asks on a connection that stays open for the next question, as long as the way stays the same.
    async fn keep(
        &self,
        line: &mut Option<Line>,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
        wait: Duration,
    ) -> Result<Answer, Fail> {
        let base = self.way().await?;
        line.take_if(|line| line.base != base);
        let line = line.get_or_insert_with(|| Line::new(self.http.clone(), base.clone()));
        let answer = line.ask(method, path, Some(&self.token), body, wait).await;
        if matches!(answer, Err(Fail::Lost(_))) {
            self.forget(&base);
        }
        answer
    }

    pub(crate) async fn ask(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<Answer, Fail> {
        self.keep(&mut None, method, path, body.as_ref(), 4 * USUAL).await
    }

    /// Removes this computer from the server.
    pub async fn leave(&self) -> Result<(), Fail> {
        self.ask(Method::DELETE, "/device", None).await.map(|_| ())
    }

    /// `files`: only these, by their IDs
    pub async fn accept(&self, offer: &str, files: Option<&[String]>) -> Result<(), Fail> {
        let body = json!({ "answer": "accept", "files": files });
        let path = format!("/device/offers/{offer}");
        self.ask(Method::POST, &path, Some(body)).await.map(|_| ())
    }

    /// `why`: `decline`, `expire` or `fail`
    pub async fn refuse(&self, offer: &str, why: &str) -> Result<(), Fail> {
        let path = format!("/device/offers/{offer}");
        self.ask(Method::POST, &path, Some(json!({ "answer": why })))
            .await
            .map(|_| ())
    }

    pub async fn taken(&self, offer: &str) -> Result<(), Fail> {
        let path = format!("/device/offers/{offer}/taken");
        self.ask(Method::POST, &path, Some(json!({}))).await.map(|_| ())
    }

    /// Bytes in one piece of an offered file
    pub const PIECE: u64 = 8 << 20;

    /// Loads one piece and checks it.
    pub async fn piece(&self, line: &mut Option<Line>, offer: &str, file: &str, n: u64) -> Result<Vec<u8>, Fail> {
        let path = format!("/device/offers/{offer}/files/{file}/pieces/{n}");
        // With 8 MiB, this still allows 70 KB per second.
        let answer = self.keep(line, Method::GET, &path, None, 4 * USUAL).await;
        let answer = answer?;
        if answer.hash.as_deref() != Some(blake3::hash(&answer.body).to_hex().as_str()) {
            return Err(Fail::Lost("a damaged piece".into()));
        }
        Ok(answer.body)
    }
}
