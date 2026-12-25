# 0002: Windows App Runtime is installed, not bundled

**Status:** decided by the owner on 25 December 2026, installed during setup

The window needs Microsoft's Windows App Runtime 2.6.4 or newer.

| | Installed during setup | Bundled with BulkShare |
| --- | --- | --- |
| Download | Small app, runtime comes from Microsoft once | About 16 MB more in every installer |
| On disk | Shared with other apps | 63 MB |
| Works offline | Only if the runtime is already there | Yes |
| SignPath | Fits the rule | Forbidden by the spec until SignPath agrees |
| Time to visible window | 458 to 501 ms | 488 ms |

**Decision:** install it during setup. Microsoft documents a quiet installer that falls back to the current user without admin rights. Velopack cannot do this by itself, so BulkShare does it.

## How it works

1. `bulkshare-agent --install`, and the agent before it opens a window, look for version 2.6.4 or newer.
2. If it is missing, BulkShare asks once. After a yes it downloads version 2.7.2 from the address in [Microsoft's list](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads).
3. The file runs only if Windows confirms an unchanged, valid signature of "Microsoft Corporation".
4. If anything fails, BulkShare says why and offers Microsoft's download page.

Files can be received without the runtime, because the agent does not need it. Offers can then be answered in the notification.

## Windows 10

BulkShare supports Windows 10 from version 2004 on, as the specification says. Microsoft's runtime supports it too, but `windows-reactor` loads the runtime with two functions that exist only since Windows 11.

So the window links these two with a delay and brings its own versions for a Windows that lacks them (`crates/bs-ui-windows/src/older.rs`). They use Microsoft's documented way for older versions, the small library `Microsoft.WindowsAppRuntime.Bootstrap.dll` next to the program. Windows 11 does not need this library. This way no changed copy of `windows-reactor` is needed.

## Not tested

A computer without the runtime. Windows Sandbox is not available on the test PC. The version check and the signature check have automatic tests, also with a changed file. The download and the installer did not run. No part of BulkShare has run on a real Windows 10.
