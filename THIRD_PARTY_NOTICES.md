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
| hyper, hyper-util | The page for guests with a browser, and the way to a server | MIT |
| rustls-platform-verifier | Asks the system which certificates are valid | MIT or Apache-2.0 |
| qrcodegen | QR code | MIT |
| serde, serde_json | Messages and settings | MIT or Apache-2.0 |
| zip, flate2, zlib-rs | Zip files | MIT, Apache-2.0 and Zlib |
| jiff | Local time | MIT or Unlicense |
| lettre | Emails | MIT |
| clap, tempfile | Command line | MIT or Apache-2.0 |
| interprocess, widestring, base64 | Messages between the parts of the app | 0BSD, MIT or Apache-2.0 |
| unicode-normalization | File names | MIT or Apache-2.0 |
| windows, windows-reactor, windows-registry | Window, notifications and other parts of Windows | MIT or Apache-2.0 |
| tray-icon | Icon next to the clock | MIT or Apache-2.0 |
| tauri, wry, tao, gtk-rs | The window on Linux | MIT or Apache-2.0, and MIT |
| cssparser, selectors, dtoa-short, option-ext | Come with tauri | MPL-2.0, used unchanged. Their sources are at https://github.com/servo and on crates.io |
| ksni | Icon in the panel on Linux | Unlicense |
| zbus | Notifications, keys and more on Linux | MIT |
| rodio, cpal | Sounds on Linux | MIT or Apache-2.0, and Apache-2.0 |
| arboard, rfd | Clipboard and file dialogs on Linux | MIT or Apache-2.0, and MIT |
| objc2 with block2, dispatch2 and the objc2 crates for the parts of macOS | Window, menu bar, notifications and start at login on macOS | MIT, Zlib or Apache-2.0 |
| velopack, ureq | Loading and installing updates | MIT, and MIT or Apache-2.0 |
| webpki-roots | Certificate authorities of Mozilla, for updates | CDLA-Permissive-2.0 |
| axum, tower, futures-util | The server | MIT, and MIT or Apache-2.0 |
| sqlx, SQLite | Database of the server | MIT or Apache-2.0, and public domain |
| argon2 | Hashes of passwords | MIT or Apache-2.0 |
| x509-cert | Reads when a certificate ends | Apache-2.0 or MIT |
| webauthn-rs | Passkeys | MPL-2.0, used unchanged. Its source is at https://github.com/kanidm/webauthn-rs |
| ca-certificates of Alpine, only in the Docker image | Certificate authorities of Mozilla | MPL-2.0 and MIT |
| crc32fast, fs4, ipnet | Checksums, free space and networks | MIT or Apache-2.0 |
| React, Motion, Radix UI, get-nonce | The website of the server and the Linux window | MIT |
| [Arc UI](https://uiarc.dev) v2, free components only | Look and controls of the website. The files are in `web/packages/ui/src/components/arc` | MIT |
| Hugeicons, free icons | Icons of the website | MIT |
| Geist, Inter | Fonts of the website | OFL-1.1 |
| hash-wasm | Checksums in the browser | MIT |
| uqr | QR codes in the browser | MIT |
| winresource | Icon and version in the Windows programs, only while building | MIT |
| windows-sys, rustix, xattr | Files on Windows, Linux and macOS | MIT or Apache-2.0 |

Two fonts lie next to the Windows program, unchanged and with their licence files in `crates/bs-ui-windows/fonts`:

| Font | Licence |
| --- | --- |
| [Geist](https://github.com/vercel/geist-font) | SIL Open Font License 1.1 |
| [Inter](https://github.com/rsms/inter) | SIL Open Font License 1.1 |

On Windows 10 one library from Microsoft lies next to the program, unchanged and with its licence text. It is not in this repository: `packaging/windows/loader.ps1` fetches it.

| Library | Licence |
| --- | --- |
| Microsoft.WindowsAppRuntime.Bootstrap.dll, from [Microsoft.WindowsAppSDK.Foundation](https://www.nuget.org/packages/Microsoft.WindowsAppSDK.Foundation) | Microsoft Software License Terms, may be shipped inside an app |

An AppImage begins with the start program of the AppImage project, unchanged. `packaging/linux/build.sh` fetches it.

| Program | Licence |
| --- | --- |
| [type2-runtime](https://github.com/AppImage/type2-runtime) | MIT. It contains squashfuse (BSD-2-Clause), libfuse (LGPL-2.1), zstd (BSD-3-Clause), zlib (Zlib) and musl (MIT) |

The files in `relay/` download these programs as separate Docker images:

| Program | Licence |
| --- | --- |
| [frp](https://github.com/fatedier/frp) | Apache-2.0 |
| [Caddy](https://github.com/caddyserver/caddy) | Apache-2.0 |
