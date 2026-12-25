//! Local network protocol "BS-LAN v1". It is described in `docs/protocol-lan.md`, which is
//! written first in milestone 1.

/// mDNS service that BulkShare devices announce.
pub const SERVICE_TYPE: &str = "_bulkshare._tcp.local.";

/// TLS application protocol name. A device that speaks another version refuses the connection.
pub const ALPN: &[u8] = b"bulkshare/1";
