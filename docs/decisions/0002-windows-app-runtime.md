# 0002: Windows App Runtime is installed, not bundled

**Status:** decided by the owner on 25 December 2026, installed during setup

The window needs Microsoft's Windows App Runtime 2.6.4 or newer.

| | Installed during setup | Bundled with Bulkferry |
| --- | --- | --- |
| Download | Small app, runtime comes from Microsoft once | About 16 MB more in every installer |
| On disk | Shared with other apps | 63 MB |
| Works offline | Only if the runtime is already there | Yes |
| SignPath | Fits the rule | Forbidden by the spec until SignPath agrees |
| Time to visible window | 458 to 501 ms | 488 ms |

**Decision:** install it during setup. Microsoft documents a quiet installer that falls back to the current user without admin rights. Velopack cannot do this by itself, so Bulkferry does it.

## How it works

1. Before the agent opens a window, it looks for version 2.6.4 or newer. The first start right after the setup opens the window, so the question belongs to the setup.
2. If it is missing, Bulkferry asks. After a yes it downloads version 2.7.2 from the address in [Microsoft's list](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads).
3. The file runs only if Windows confirms an unchanged, valid signature of "Microsoft Corporation".
4. If anything fails, Bulkferry says why and offers Microsoft's download page.

The agent itself does not need the runtime. But Bulkferry stays offline until somebody has seen the welcome screen, so on a new computer nothing works before the runtime is there.

## Windows 10

Bulkferry supports Windows 10 from version 2004 on, as the specification says. Microsoft's runtime supports it too, but `windows-reactor` loads the runtime with two functions that exist only since Windows 11.

So the window links these two with a delay and brings its own versions for a Windows that lacks them (`crates/bf-ui-windows/src/older.rs`). They use Microsoft's documented way for older versions, the small library `Microsoft.WindowsAppRuntime.Bootstrap.dll`. Windows 11 does not need this library. This way no changed copy of `windows-reactor` is needed.

**Changed on 28 December 2026, before the first release:** the library is not in the installer. Its licence would ask everybody who installs Bulkferry to agree to terms that protect Microsoft, and SignPath wants no parts under such terms. So Bulkferry fetches it, only on Windows 10, in the same step and after the same question as the runtime: from Microsoft's package Microsoft.WindowsAppSDK.Foundation, with a fixed version and checksum. It lies with its licence in the data folder of Bulkferry, in `loader`.

## Tested

On a fresh Windows 10 22H2 without the runtime, on 25 December 2026: the question, the download, the check of the signature, the installation without administrator rights, and the window afterwards. It took about 25 seconds. Microsoft's installer also brings the packages that Windows 10 needs for the loader. See [the results](../m2-results.md#windows-10).

On 28 December 2026 again, with the installer of a release and the loader that Bulkferry fetches itself. The window opened within 45 seconds after "Yes".

Not tested: a download that fails half way, an account that is not in the group of administrators, and Windows on ARM.
