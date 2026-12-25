# Contributing

Thank you for helping. BulkShare is small on purpose, so please open an issue before you build something new.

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
