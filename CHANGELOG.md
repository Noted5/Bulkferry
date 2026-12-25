# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Repository skeleton with the first three Rust crates, checks for every push, and project documents.
- Local transfers over TLS 1.3 with certificates on both sides: offer, accept all or some files, decline, cancel, and resume after a lost connection or a restart.
- Up to 8 connections per transfer, automatic choice of the fastest network path, and a speed limit.
- Trusted and blocked devices, a warning when a new device uses a known name, text messages, several receivers and a history.
- Folders as one zip that is created while sending.
- Discovery with mDNS that does not reveal the name of the device.
- `bs-cli` with `receive`, `send`, `text`, `nearby`, `history`, `bench` and more.
- Fuzzers for messages, block headers and file names, and checks of all dependencies for security problems and licences.
- Results of the seven M0 experiments, seven decision notes and the plan.
