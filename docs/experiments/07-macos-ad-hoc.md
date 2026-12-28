# Experiment 7: ad-hoc signed macOS app

**Result: proceed.** Tried on 27 December 2026 on a MacBook Pro (M1 Pro, macOS 27.3.1), without an Apple Developer account.

| Question | Result |
| --- | --- |
| Start at login | Works. macOS registers the app at once |
| Local network | Works. The app and a Windows PC found each other |
| Entry for the Finder | Works. macOS lists it, and a call brings the files to the app, also when it was not running |
| Notifications | macOS accepts them and asks the person. How they look is on the [test list](../m7-results.md#test-list-for-the-owner) |
| Keychain | A new signature with every version would make macOS ask for the password after each update. BulkShare uses a tool of macOS for it, see [decision 0023](../decisions/0023-macos-app.md) |
| Memory of a program with only an icon | 12 MB. A window with Liquid Glass that was closed again leaves about 8 MB behind |

## Not tested

- A copy that was downloaded, and "Open Anyway". The specification asks for pictures of it in the README, which needs a release.
- Updates with Velopack on macOS. That belongs to M8.
