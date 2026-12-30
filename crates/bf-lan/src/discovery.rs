//! Finding devices with mDNS. Only the short ID and the system are announced, never a name.

use crate::{Error, PROTOCOL_VERSION, SERVICE_TYPE, Target};
use bf_core::devices::DeviceId;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::net::SocketAddr;

pub struct Discovery {
    daemon: ServiceDaemon,
    own: String,
}

#[derive(Debug, Clone)]
pub enum Change {
    Found { id: String, os: String, target: Target },
    Lost { id: String },
}

/// Devices that come and go. Searching stops when it is dropped.
pub struct Search {
    daemon: ServiceDaemon,
    events: mdns_sd::Receiver<ServiceEvent>,
    own: String,
}

impl Discovery {
    pub fn new(own: DeviceId) -> Result<Self, Error> {
        let daemon = ServiceDaemon::new().map_err(problem)?;
        // Looks for new network addresses. The usual 5 seconds would keep an idle computer awake.
        daemon.set_ip_check_interval(60).map_err(problem)?;
        Ok(Self {
            daemon,
            own: own.short(),
        })
    }

    pub fn announce(&self, port: u16) -> Result<(), Error> {
        let version = PROTOCOL_VERSION.to_string();
        let text = [("v", version.as_str()), ("id", &self.own), ("os", std::env::consts::OS)];
        // The computer's own host name can contain a person's name, so it is not used.
        let host = format!("bulkferry-{}.local.", self.own);
        let service = ServiceInfo::new(SERVICE_TYPE, &self.own, &host, "", port, &text[..]).map_err(problem)?;
        self.daemon.register(service.enable_addr_auto()).map_err(problem)
    }

    /// Takes the announcement back.
    pub fn silence(&self) {
        _ = self.daemon.unregister(&format!("{}.{SERVICE_TYPE}", self.own));
    }

    pub fn search(&self) -> Result<Search, Error> {
        let events = self.daemon.browse(SERVICE_TYPE).map_err(problem)?;
        Ok(Search {
            daemon: self.daemon.clone(),
            events,
            own: self.own.clone(),
        })
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        // Says goodbye, so other lists update at once.
        if let Ok(done) = self.daemon.unregister(&format!("{}.{SERVICE_TYPE}", self.own)) {
            _ = done.recv_timeout(std::time::Duration::from_millis(300));
        }
        _ = self.daemon.shutdown();
    }
}

impl Search {
    pub async fn next(&self) -> Option<Change> {
        loop {
            match self.events.recv_async().await.ok()? {
                ServiceEvent::ServiceResolved(service) => {
                    let text = |key| service.get_property_val_str(key).unwrap_or_default().to_owned();
                    let id = text("id");
                    let valid = id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
                    if !valid || id == self.own || text("v") != PROTOCOL_VERSION.to_string() {
                        continue;
                    }
                    let addresses = service.get_addresses().iter().map(|ip| ip.to_ip_addr());
                    let port = service.get_port();
                    // Link-local IPv6 addresses only work together with an interface, and IPv4 is there anyway.
                    let addresses: Vec<SocketAddr> = addresses
                        .filter(|ip| !matches!(ip, std::net::IpAddr::V6(v6) if v6.is_unicast_link_local()))
                        .map(|ip| SocketAddr::new(ip, port))
                        .collect();
                    if addresses.is_empty() {
                        continue;
                    }
                    let os = bf_core::filename::local_name(&text("os")).chars().take(16).collect();
                    return Some(Change::Found {
                        target: Target {
                            addresses,
                            id: Some(id.clone()),
                            localsend: false,
                        },
                        id,
                        os,
                    });
                }
                ServiceEvent::ServiceRemoved(_, name) => {
                    if let Some(id) = name.strip_suffix(SERVICE_TYPE).and_then(|name| name.strip_suffix('.')) {
                        return Some(Change::Lost { id: id.to_owned() });
                    }
                }
                _ => {}
            }
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        _ = self.daemon.stop_browse(SERVICE_TYPE);
    }
}

fn problem(error: mdns_sd::Error) -> Error {
    Error::Local(format!(
        "Devices nearby cannot be found automatically ({error}). Enter an IP address instead"
    ))
}
