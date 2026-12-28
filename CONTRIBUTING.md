# Contributing

Thank you for helping. BulkShare is small on purpose, so please open an issue before you build something new.

## Build it

You need [Rust](https://rustup.rs). The right version is installed by itself.

**Windows,** installed for your user. With `-Remove`, the script removes it again. This copy does not update itself.

```
cargo build --release --workspace
powershell -ExecutionPolicy Bypass -File packaging\windows\install.ps1
```

**Linux,** a `.deb` and an AppImage in `target/linux`. This needs only Docker, on any system:

```
docker build -f packaging/linux/Dockerfile --output target/linux .
```

**macOS,** the app and a disk image in `target/macos`. This needs a Mac with Xcode:

```
bash packaging/macos/build.sh
```

**The server,** with the website:

```
cd docker
docker compose up -d --build
```

## Before you send a pull request

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
bash scripts/check-private.sh
```

- Use [conventional commits](https://www.conventionalcommits.org/), such as `fix: keep the file name when a transfer resumes`.
- A new dependency needs one line in the commit message that says why.
- Add a test for every bug you fix.
- Use `share.example.com` and `203.0.113.10` in examples, never a real address.
- Do not copy code, artwork or text from other projects.

Larger technical choices are written down in [`docs/decisions/`](docs/decisions/).
