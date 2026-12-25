# Experiment 5: Velopack install and update

**Result: proceed on Windows, with our own signature check added. macOS is still open.**

Tested with Velopack 1.2.161 and an unsigned Rust app on Windows 11.

| Step | Result |
| --- | --- |
| Silent install | 3.1 s, no admin rights, own install step ran |
| Update from 1.0.0 to 1.0.1 | Worked, even while another process held the menu DLL |
| Damaged package | Refused: "Checksum did not match" |
| No update available | Handled |
| **Replaced feed with a foreign package** | **Installed without any warning** |
| Uninstall | Own uninstall step ran, folder and Windows apps entry were gone |
| Small update | 2.8 KB download for a tiny change |

## What this means

Velopack compares a package with the checksum in the update feed. Both come from the same place, so whoever can replace the feed can install anything. The spec asks for signed updates, so BulkShare has to check its own signature before it hands a package to Velopack. See [decision 0003](../decisions/0003-sign-updates-ourselves.md).

Velopack can install .NET, Visual C++ and WebView2 during setup, but its list does not contain the Windows App Runtime.

## Not tested

- macOS, with an ad-hoc signed app. The test is ready in `experiments/mac`. If it fails, the macOS app only announces new versions and opens the release page, as the spec says.
- Updating from GitHub Releases. A local web server was used.
