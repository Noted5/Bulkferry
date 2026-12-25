# 0002: Windows App Runtime is installed, not bundled

**Status:** proposed, the owner decides before M2

The window needs Microsoft's Windows App Runtime 2.6.4 or newer.

| | Installed during setup | Bundled with BulkShare |
| --- | --- | --- |
| Download | Small app, runtime comes from Microsoft once | About 16 MB more in every installer |
| On disk | Shared with other apps | 63 MB |
| Works offline | Only if the runtime is already there | Yes |
| SignPath | Fits the rule | Forbidden by the spec until SignPath agrees |
| Time to visible window | 458 to 501 ms | 488 ms |

**Proposal:** install it during setup. Microsoft documents a quiet installer that falls back to the current user without admin rights. Velopack cannot do this by itself, so our own install step has to.

**Check first in M2:** a clean Windows without the runtime. This is not tested yet.
