//! One request to any server, for everything that is not the API of BulkShare.

use crate::address::Base;
use crate::http::{Body, Http, read, resolve};
use crate::{Fail, Method};
use hyper::Request;
use hyper::client::conn::http1::SendRequest;
use hyper::header::{HOST, HeaderMap, USER_AGENT};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::time::timeout;

pub struct Call<'a> {
    pub method: Method,
    pub base: &'a Base,
    /// With the part after `?`
    pub path: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: Vec<u8>,
    /// Goes to this address instead of asking for the one that belongs to the name.
    pub to: Option<IpAddr>,
    /// Which addresses may be asked. The name is looked up only once, so it cannot change its mind in between.
    pub allowed: fn(IpAddr) -> bool,
}

pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    /// In DER, if the way was encrypted
    pub certificate: Option<Vec<u8>>,
}

/// A connection that stays open for the next call to the same server
pub struct Kept(SendRequest<Body>);

impl Http {
    /// Never follows a redirect, because that could lead to an address that is not allowed.
    /// `most` is the longest answer in bytes, `wait` the time for everything.
    pub async fn call(&self, call: Call<'_>, most: usize, wait: Duration) -> Result<Reply, Fail> {
        self.call_on(&mut None, call, most, wait).await
    }

    /// Uses the connection if there is one, and leaves it there for the next call. One that the other side has closed
    /// meanwhile answers with `Lost`, like any other that breaks.
    pub async fn call_on(
        &self,
        kept: &mut Option<Kept>,
        call: Call<'_>,
        most: usize,
        wait: Duration,
    ) -> Result<Reply, Fail> {
        let open = kept.take();
        let (reply, still) = timeout(wait, self.try_call(open, call, most, wait))
            .await
            .unwrap_or_else(|_| Err(Fail::Lost("no answer in time".into())))?;
        *kept = Some(still);
        Ok(reply)
    }

    async fn try_call(
        &self,
        open: Option<Kept>,
        call: Call<'_>,
        most: usize,
        wait: Duration,
    ) -> Result<(Reply, Kept), Fail> {
        let Call {
            method,
            base,
            path,
            headers,
            body,
            to,
            allowed,
        } = call;
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, &base.host)
            .header(USER_AGENT, "BulkShare");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request
            .body(Body::Whole(body.into()))
            .map_err(|e| Fail::Local(e.to_string()))?;
        let (mut sender, certificate) = match open.filter(|Kept(sender)| !sender.is_closed()) {
            Some(Kept(sender)) => (sender, None),
            None => {
                let mut addresses = match to {
                    Some(ip) => vec![SocketAddr::new(ip, base.port)],
                    None => resolve(base, wait).await?,
                };
                addresses.retain(|address| allowed(address.ip().to_canonical()));
                if addresses.is_empty() {
                    return Err(Fail::Local(format!(
                        "{} leads to an address that is not allowed",
                        base.name
                    )));
                }
                self.open(base, addresses, wait).await?
            }
        };
        sender.ready().await.map_err(Fail::lost)?;
        let answer = sender.send_request(request).await.map_err(Fail::lost)?;
        let (head, body) = read(answer, most).await?;
        let reply = Reply {
            status: head.status.as_u16(),
            headers: head.headers,
            body,
            certificate: certificate.map(|der| der.to_vec()),
        };
        Ok((reply, Kept(sender)))
    }
}
