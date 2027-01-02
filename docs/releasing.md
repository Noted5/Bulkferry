# Make a release

GitHub builds every file of a release from the public source code. A person allows the signature and publishes the result. Nothing goes out by itself.

## Once

1. **Make the key** with `packaging/new-update-key.ps1`. The public half, `assets/update-key.txt`, belongs into the repository. Keep a copy of the secret half offline.
2. **Protect the key.** On GitHub, open **Settings, Environments**, create `release`, and add
   - yourself under **Required reviewers**,
   - the pattern `v*` as the only allowed tag under **Deployment branches and tags**,
   - the whole content of `docs/private/update-key.pem` as the secret `UPDATE_KEY`.

Without these reviewers, every run for a tag could use the key without a question.

## Every time

1. Look at all components: `cargo update`, `npm update` in `web`, and the images in `docker/` and `relay/`. Take what is at least two weeks old, so that others notice a bad version first. Security fixes do not wait. Then run all tests.
2. Raise the version in `Cargo.toml`, below `[workspace.package]`, and run `cargo update --workspace`.
3. Run `python scripts/licenses.py`, so the licence texts fit the libraries.
4. In `CHANGELOG.md`, give the new changes the heading of the version, such as `## [1.0.1] - 2027-01-15`. This text becomes the notes of the release.
5. Commit, push, and wait until all checks are green.
6. Tag it: `git tag v1.0.1`, then `git push origin v1.0.1`.
7. When everything is built, GitHub asks for your permission to use the key. Look at the run, then allow it.
8. Under **Releases** there is a draft. Load the file for your own system, install it and try it.
9. Publish the draft. From now on, installed copies find it, and `latest` of the Docker image follows by itself.

After the very first release, open the package `bulkferry-server` on GitHub and set its visibility to **public**. New packages are private.

## What is in it

| File | For |
| --- | --- |
| `Bulkferry-win-Setup.exe` | New installations on Windows |
| `Bulkferry-…-full.nupkg`, `releases.win.json` and its `.sig` | Updates on Windows |
| `bulkferry_…_amd64.deb`, `…_arm64.deb` | Ubuntu, Debian and their relatives |
| `Bulkferry-…-x86_64.AppImage`, `…-aarch64.AppImage` | Other Linux systems |
| `Bulkferry-….dmg` | macOS, for Apple and Intel processors |
| `compose.yml`, `env.example` | The server, without the source code |
| `SHA256SUMS` and its `.sig` | Checksums of all files, signed. Updates on Linux and macOS |

The image of the server is `ghcr.io/noted5/bulkferry-server`, for amd64 and arm64.

## If something is wrong

- **Before publishing:** delete the draft and the tag, repair it, and tag again.
- **After publishing:** make a new version. Never replace the files of a published one, because installed copies compare checksums. An older version is never installed over a newer one.
- **The key was stolen:** delete it from GitHub at once and publish nothing more with it. Everybody has to install a version with a new key by hand.
