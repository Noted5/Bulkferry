# Experiment 1: WinUI window from a tray agent

**Result: proceed.** One target is borderline: the time to a visible window.

Setup: Windows 11, Ryzen 5 5600, Rust 1.101, `windows-reactor` 0.101, Windows App Runtime 2.6.4, release builds. The agent had a tray icon, a named pipe and a tokio listener. It had no discovery and no TLS yet.

| Measured | Result | Target |
| --- | --- | --- |
| Agent private memory | 1.9 MB | 15 MB |
| Agent CPU over 10 minutes idle | 0.0 ms (0.0000 %) | 0.1 % of one core |
| Window process after closing | Gone, after 85 to 200 ms | Not running |
| Window process while open | About 85 MB private | No target |
| Request to visible window, with Mica | Median 501 ms (430 to 702) | Under 500 ms |
| Same, without Mica | Median 458 ms (425 to 625) | Under 500 ms |
| Same, runtime bundled with the app | Median 488 ms (459 to 606) | Under 500 ms |

About 380 ms of this is WinUI drawing its first frame. Our own code is ready after about 70 ms, so there is little left to gain in our code.

## Found on the way

- The new window did not always come to the front. The agent has to hand over the foreground explicitly.
- Nothing built in opens a window without activating it, which incoming offers need. The window handle is available, so this goes through the Windows API.
- Drag and drop, always on top and the start position work in the crate's API. They were read, not tried.
- The runtime question is in [decision 0002](../decisions/0002-windows-app-runtime.md).

## Not tested

- A PC without the Windows App Runtime.
- Windows 10.
- The 500 ms from a real right-click. The time was measured from the request to the agent.

## For M2

Leave Mica off, hand over the foreground explicitly, and measure again with the real Send screen.
