# Experiment 4: Arc UI v2 inside a Rust server image

**Result: proceed.** The JavaScript budget is tight.

A Vite and React page with `file-dropzone`, `progress`, `copy-button`, `segmented-control` and `switch`, embedded in an axum binary, in an empty (`scratch`) image.

| Measured | Result | Target |
| --- | --- | --- |
| Image, compressed | 1.1 MB, for amd64 and arm64 | 40 MB |
| Memory, idle | 2.4 MB | 50 MB |
| JavaScript, compressed | 123 KB with Brotli, about 148 KB with gzip | 200 KB |
| Stopping | 0.67 s, exit code 0 | No target |

The real server will be larger, because it adds SQLite, passwords and TLS.

- Ran with a read-only file system, no extra rights and a normal user. The health check passed.
- Live events (SSE) worked.
- A strict content policy (`default-src 'self'`) caused no errors.
- No sideways scrolling at 390 px. Light and dark themes were fine.
- Arc does not need Tailwind. See [decision 0005](../decisions/0005-no-tailwind.md).

## Found on the way

On a plain `http://` address in the local network, browsers switch off passkeys, service workers, notifications and `crypto.subtle`. Cookies marked `Secure` do not work there either. The copy button still works. See [decision 0006](../decisions/0006-plain-http-on-the-lan.md).

Five components already use 123 KB, so the public page has to load its parts separately from the admin pages.

## Not tested

- The arm64 image was built, but not run.
- Building SQLite for arm64.
- Real phones.
