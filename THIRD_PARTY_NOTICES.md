# Third-party notices

Nothing is released yet. A release will contain a full list with all licence texts. `cargo deny list` shows every Rust library that is compiled in, and `deny.toml` holds the licences that are allowed.

The libraries that BulkShare uses directly:

| Library | Used for | Licence |
| --- | --- | --- |
| tokio, tokio-util, socket2 | Network and tasks | MIT |
| rustls, tokio-rustls, aws-lc-rs, rcgen | Encryption and certificates | Apache-2.0, ISC or MIT |
| blake3 | Checksums | CC0-1.0 or Apache-2.0 |
| mdns-sd | Finding devices | Apache-2.0 or MIT |
| if-addrs | Addresses of this device | MIT or BSD-3-Clause |
| serde, serde_json | Messages and settings | MIT or Apache-2.0 |
| zip, flate2, zlib-rs | Zip files | MIT, Apache-2.0 and Zlib |
| jiff | Local time | MIT or Unlicense |
| clap, tempfile | Command line | MIT or Apache-2.0 |
| windows-sys, rustix, xattr | Files on Windows, Linux and macOS | MIT or Apache-2.0 |

The files in `relay/` download these programs as separate Docker images:

| Program | Licence |
| --- | --- |
| [frp](https://github.com/fatedier/frp) | Apache-2.0 |
| [Caddy](https://github.com/caddyserver/caddy) | Apache-2.0 |
