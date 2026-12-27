//! A storage that speaks the language of Amazon S3, such as Backblaze B2, Cloudflare R2, Garage or Amazon itself.

use crate::app::App;
use crate::channels::allowed_near;
use crate::error::{Fail, Result};
use crate::health::note;
use aws_lc_rs::{digest, hmac};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use bs_client::{Base, Call, Http, Kept, Method, Reply};
use bs_core::net::is_near;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The place of files that lie there
pub const PLACE: &str = "s3";
pub const NOTE: &str = "s3";
/// One request answers in this time, or it is tried again. Long enough for one part over a slow connection.
const WAIT: Duration = Duration::from_secs(300);
const TRIES: u32 = 4;
/// Parts of a large file. The rules of S3 allow 5 MiB to 5 GiB, and at most 10,000 of them.
const PART: u64 = 16 << 20;
const MOST_PARTS: u64 = 9_000;
const IDLE: usize = 4;
const FRESH: Duration = Duration::from_secs(600);

/// As it is stored
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// Such as https://s3.eu-central-1.amazonaws.com
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    /// In front of all names, for a bucket that has other things in it. Empty for none
    pub folder: String,
    pub key_id: String,
    /// Encrypted with the key of the server
    pub secret: String,
}

pub struct S3 {
    pub account: Account,
    secret: String,
    base: Base,
    http: Http,
    open: Mutex<Vec<Kept>>,
    /// When it last answered, so that the health check does not ask all the time
    seen: Mutex<Option<Instant>>,
}

/// What went wrong, in words for an admin
#[derive(Debug)]
pub struct Trouble {
    pub text: String,
    /// It can work later without anybody changing something.
    passes: bool,
}

impl From<Trouble> for Fail {
    fn from(trouble: Trouble) -> Self {
        Self::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "storage_away",
            "The storage with these files does not answer right now. Try again later",
        )
        .because(&trouble.text)
    }
}

fn sha256(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data).as_ref())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// As S3 wants it: everything but these letters, and `/` only between folders
fn encode(text: &str, slashes: bool) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            b'/' if slashes => "/".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

struct Signer<'a> {
    region: &'a str,
    key_id: &'a str,
    secret: &'a str,
    /// Such as 20130524T000000Z
    time: &'a str,
}

impl Signer<'_> {
    /// AWS Signature Version 4. `path` and `query` are encoded, `headers` have small letters.
    fn sign(&self, method: &str, path: &str, query: &str, headers: &[(&str, &str)], body: &str) -> String {
        let mut headers = headers.to_vec();
        headers.sort_unstable();
        let lines: String = headers
            .iter()
            .map(|(name, value)| format!("{name}:{value}\n"))
            .collect();
        let names = headers.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(";");
        let request = format!("{method}\n{path}\n{query}\n{lines}\n{names}\n{body}");
        let day = &self.time[..8];
        let scope = format!("{day}/{}/s3/aws4_request", self.region);
        let text = format!(
            "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
            self.time,
            sha256(request.as_bytes())
        );
        let step = |key: &[u8], data: &str| {
            hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data.as_bytes())
                .as_ref()
                .to_vec()
        };
        let key = [day, self.region, "s3", "aws4_request"]
            .iter()
            .fold(format!("AWS4{}", self.secret).into_bytes(), |key, part| {
                step(&key, part)
            });
        let signature = hex(&step(&key, &text));
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope},SignedHeaders={names},Signature={signature}",
            self.key_id
        )
    }
}

/// The text between two tags. The answers are short and simple, so a whole XML reader would be too much.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let rest = xml.split_once(&format!("<{name}>"))?.1;
    Some(rest.split_once(&format!("</{name}>"))?.0)
}

fn refused(reply: &Reply) -> Trouble {
    let xml = String::from_utf8_lossy(&reply.body);
    let code = tag(&xml, "Code").unwrap_or_default();
    let text = match (code, reply.status) {
        ("InvalidAccessKeyId", _) => "The storage does not know this access key".into(),
        ("SignatureDoesNotMatch", _) => "The secret key does not belong to this access key".into(),
        ("NoSuchBucket", _) => "There is no bucket with this name".into(),
        ("RequestTimeTooSkewed", _) => "The clock of this server is wrong, so the storage refuses it".into(),
        ("QuotaExceeded" | "StorageFull" | "InsufficientStorage", _) => "The storage is full".into(),
        ("AccessDenied", _) | (_, 401 | 403) => "This access key may not do that in this bucket".into(),
        ("PermanentRedirect" | "AuthorizationHeaderMalformed" | "IllegalLocationConstraintException", _)
        | (_, 301 | 307) => "The address or the region does not belong to this bucket".into(),
        ("NoSuchKey", _) => "The file is not in the storage any more".into(),
        ("", status) => format!("The storage answers with the error {status}"),
        (code, _) => format!("The storage refuses: {code}"),
    };
    Trouble {
        text,
        passes: reply.status >= 500 || matches!(reply.status, 408 | 429) || code == "SlowDown",
    }
}

impl S3 {
    pub fn new(app: &App, account: Account) -> Result<Self> {
        let secret = URL_SAFE_NO_PAD
            .decode(&account.secret)
            .ok()
            .and_then(|sealed| app.key.open("s3", &sealed))
            .and_then(|secret| String::from_utf8(secret).ok())
            .ok_or_else(|| Fail::invalid("Enter the secret key again. It was saved by another server"))?;
        let base = Base::parse(&account.endpoint)
            .ok_or_else(|| Fail::invalid("Write the address like https://s3.example.com"))?;
        let http = app.http().map_err(|e| Fail::internal(e.to_string()))?;
        Ok(Self {
            account,
            secret,
            base,
            http,
            open: Mutex::default(),
            seen: Mutex::default(),
        })
    }

    /// The name of a file there. It says nothing about what is in the file.
    pub fn object(&self, folder: &str, file: &str) -> String {
        [self.account.folder.as_str(), folder, file]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/")
    }

    async fn once(
        &self,
        method: &Method,
        object: &str,
        query: &[(&str, &str)],
        more: &[(&str, &str)],
        body: &[u8],
        most: usize,
    ) -> Result<Reply, Trouble> {
        let path = format!("/{}/{}", encode(&self.account.bucket, false), encode(object, true));
        let mut query: Vec<String> = query
            .iter()
            .map(|(name, value)| format!("{}={}", encode(name, false), encode(value, false)))
            .collect();
        query.sort_unstable();
        let query = query.join("&");
        let time = Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string();
        let sum = sha256(body);
        let mut signed = vec![
            ("host", self.base.host.as_str()),
            ("x-amz-content-sha256", &sum),
            ("x-amz-date", &time),
        ];
        signed.extend_from_slice(more);
        let signer = Signer {
            region: &self.account.region,
            key_id: &self.account.key_id,
            secret: &self.secret,
            time: &time,
        };
        let signature = signer.sign(method.as_str(), &path, &query, &signed, &sum);
        // The connection sends this one itself.
        signed.retain(|(name, _)| *name != "host");
        signed.push(("authorization", &signature));
        let path = if query.is_empty() {
            path
        } else {
            format!("{path}?{query}")
        };
        // Without encryption only at home, because the files themselves would be readable on the way.
        let allowed: fn(IpAddr) -> bool = if self.base.https {
            allowed_near
        } else {
            |ip| is_near(ip) && allowed_near(ip)
        };
        let mut kept = self.open.lock().unwrap().pop();
        let used = kept.is_some();
        let result = loop {
            let call = Call {
                method: method.clone(),
                base: &self.base,
                path: &path,
                headers: &signed,
                body: body.to_vec(),
                to: None,
                allowed,
            };
            let first = used && kept.is_some();
            match self.http.call_on(&mut kept, call, most, WAIT).await {
                // The other side closes connections that nobody uses. That says nothing about the storage.
                Err(bs_client::Fail::Lost(_)) if first => {}
                result => break result,
            }
        };
        if let Some(kept) = kept {
            let mut open = self.open.lock().unwrap();
            if open.len() < IDLE {
                open.push(kept);
            }
        }
        match result {
            Ok(reply) if (200..300).contains(&reply.status) => {
                *self.seen.lock().unwrap() = Some(Instant::now());
                Ok(reply)
            }
            Ok(reply) => Err(refused(&reply)),
            Err(fail @ bs_client::Fail::Lost(_)) => Err(Trouble {
                text: format!("{} does not answer", self.base.name),
                passes: fail.may_pass(),
            }),
            Err(fail) => Err(Trouble {
                text: fail.to_string(),
                passes: false,
            }),
        }
    }

    async fn ask(
        &self,
        method: Method,
        object: &str,
        query: &[(&str, &str)],
        more: &[(&str, &str)],
        body: &[u8],
        most: usize,
    ) -> Result<Reply, Trouble> {
        let mut pause = Duration::from_millis(500);
        for _ in 1..TRIES {
            match self.once(&method, object, query, more, body, most).await {
                Err(trouble) if trouble.passes => tokio::time::sleep(pause).await,
                result => return result,
            }
            pause *= 3;
        }
        self.once(&method, object, query, more, body, most).await
    }

    /// The storage compares the checksum in the signature with what arrived, so a success means that it is intact.
    pub async fn put(&self, object: &str, data: &[u8]) -> Result<(), Trouble> {
        self.ask(Method::PUT, object, &[], &[], data, 1 << 20).await.map(|_| ())
    }

    pub async fn get(&self, object: &str, start: u64, size: u64) -> Result<Vec<u8>, Trouble> {
        let range = format!("bytes={start}-{}", start + size - 1);
        let reply = self
            .ask(Method::GET, object, &[], &[("range", &range)], &[], size as usize + 1)
            .await?;
        if reply.body.len() as u64 != size {
            return Err(Trouble {
                text: "The storage sent another part of the file than it was asked for".into(),
                passes: true,
            });
        }
        Ok(reply.body)
    }

    /// Something that is not there counts as deleted.
    pub async fn delete(&self, object: &str) -> Result<(), Trouble> {
        self.ask(Method::DELETE, object, &[], &[], &[], 1 << 20)
            .await
            .map(|_| ())
    }

    /// Starts a large file. The answer is needed for everything else about it.
    pub async fn begin(&self, object: &str) -> Result<String, Trouble> {
        let reply = self
            .ask(Method::POST, object, &[("uploads", "")], &[], &[], 1 << 20)
            .await?;
        let xml = String::from_utf8_lossy(&reply.body);
        tag(&xml, "UploadId").map(plain).ok_or_else(|| strange("begin"))
    }

    /// Returns the name that the storage gives to this part. Parts count from 1.
    pub async fn part(&self, object: &str, upload: &str, n: u64, data: &[u8]) -> Result<String, Trouble> {
        let query = [("partNumber", &*n.to_string()), ("uploadId", upload)];
        let reply = self.ask(Method::PUT, object, &query, &[], data, 1 << 20).await?;
        let name = reply.headers.get("etag").and_then(|name| name.to_str().ok());
        name.map(str::to_owned).ok_or_else(|| strange("part"))
    }

    pub async fn finish(&self, object: &str, upload: &str, parts: &[String]) -> Result<(), Trouble> {
        let parts: String = (1..)
            .zip(parts)
            .map(|(n, name)| {
                let name = name.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
                format!("<Part><PartNumber>{n}</PartNumber><ETag>{name}</ETag></Part>")
            })
            .collect();
        let body = format!("<CompleteMultipartUpload>{parts}</CompleteMultipartUpload>");
        let query = [("uploadId", upload)];
        let reply = self
            .ask(Method::POST, object, &query, &[], body.as_bytes(), 1 << 20)
            .await?;
        // This one answer can say "fine" and still hold an error, because putting the parts together takes time.
        if String::from_utf8_lossy(&reply.body).contains("<Error>") {
            return Err(refused(&reply));
        }
        Ok(())
    }

    pub async fn give_up(&self, object: &str, upload: &str) -> Result<(), Trouble> {
        match self
            .ask(Method::DELETE, object, &[("uploadId", upload)], &[], &[], 1 << 20)
            .await
        {
            // It was finished or given up before.
            Err(trouble) if trouble.text.contains("NoSuchUpload") => Ok(()),
            result => result.map(|_| ()),
        }
    }

    /// Whether everything that is needed later works now
    pub async fn check(&self) -> Result<(), Trouble> {
        let object = self.object("", "bulkshare-probe");
        self.put(&object, b"hello").await?;
        let middle = self.get(&object, 1, 3).await?;
        self.delete(&object).await?;
        if middle != b"ell" {
            return Err(strange("range"));
        }
        Ok(())
    }

    /// Only whether it answers. Reading a file that is not there costs next to nothing, but it is not free everywhere.
    pub async fn is_there(&self) -> Result<(), Trouble> {
        if self.seen.lock().unwrap().is_some_and(|seen| seen.elapsed() < FRESH) {
            return Ok(());
        }
        match self
            .once(
                &Method::GET,
                &self.object("", "bulkshare-probe"),
                &[],
                &[],
                &[],
                1 << 20,
            )
            .await
        {
            Err(trouble) if trouble.text.starts_with("The file is not in") => {
                *self.seen.lock().unwrap() = Some(Instant::now());
                Ok(())
            }
            result => result.map(|_| ()),
        }
    }
}

/// How large the parts of a file have to be so that there are not too many
pub fn part_size(size: u64) -> u64 {
    PART.max(size.div_ceil(MOST_PARTS).next_multiple_of(1 << 20))
}

fn strange(what: &str) -> Trouble {
    Trouble {
        text: format!("The storage answers in a way that BulkShare does not understand ({what})"),
        passes: false,
    }
}

fn plain(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

pub async fn load(app: &App) -> Result<Option<S3>> {
    match note::<Account>(app, NOTE).await? {
        Some(account) => S3::new(app, account).map(Some),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples from the documentation of Amazon, "Signature Calculations for the Authorization Header"
    #[test]
    fn signatures_are_those_of_amazon() {
        let signer = Signer {
            region: "us-east-1",
            key_id: "AKIAIOSFODNN7EXAMPLE",
            secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            time: "20130524T000000Z",
        };
        let empty = sha256(b"");
        let common = [
            ("host", "examplebucket.s3.amazonaws.com"),
            ("x-amz-content-sha256", empty.as_str()),
            ("x-amz-date", "20130524T000000Z"),
        ];
        let part = [&common[..], &[("range", "bytes=0-9")]].concat();
        let signed = signer.sign("GET", "/test.txt", "", &part, &empty);
        assert!(
            signed.ends_with("f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"),
            "{signed}"
        );
        assert!(signed.contains("SignedHeaders=host;range;x-amz-content-sha256;x-amz-date,"));
        let list = signer.sign("GET", "/", "max-keys=2&prefix=J", &common, &empty);
        assert!(
            list.ends_with("34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"),
            "{list}"
        );
    }

    #[test]
    fn names_and_parts() {
        assert_eq!(encode("Größe/a b+c.txt", true), "Gr%C3%B6%C3%9Fe/a%20b%2Bc.txt");
        assert_eq!(encode("a/b", false), "a%2Fb");
        assert_eq!(part_size(5), PART);
        for size in [1 << 30, 200 << 30, 5 << 40] {
            let part = part_size(size);
            assert!(size.div_ceil(part) <= 10_000 && part <= 5 << 30, "{size}");
        }
        let xml = "<R><UploadId>a&amp;b</UploadId></R>";
        assert_eq!(tag(xml, "UploadId").map(plain).as_deref(), Some("a&b"));
    }
}
