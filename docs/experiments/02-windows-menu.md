# Experiment 2: Windows right-click entry

**Result: proceed with both entries.** Whether the item is visible in the main Windows 11 menu still has to be checked by eye.

One Rust DLL (`IExplorerCommand`) serves both entries.

| | Classic entry | Windows 11 entry |
| --- | --- | --- |
| Registered through | `HKCU\Software\Classes`, no admin rights | Identity package, registered in Developer Mode |
| Works unsigned | Yes | No. Windows refuses the unsigned package (0x80073CF0) |
| Files reach the agent | Yes | Yes, and the agent starts by itself if needed |
| Selection tested | 1,502 items in one call, with a folder and a Unicode name | A few files |
| Speed | DLL reads 1,502 items in 4 ms, 24 ms in total | Menu entry ready in 66 to 103 ms the first time, then 2 to 3.5 ms |

Both were called from test programs, not by clicking in Explorer.

## Found on the way

- Windows 11 runs the DLL in a separate `DllHost.exe`, not inside Explorer.
- An agent started from that menu inherits the package identity. The window then failed with "Class not registered", because `windows-reactor` skips its own runtime setup in that case. Naming the Windows App Runtime as a dependency in the package manifest fixed it.
- The DLL must be built with unwinding panics and catch them at the COM boundary.
- The DLL must not contact the agent just to see if it is running. That opened a second window.
- A package wins over the registry if both have the same class. The package of this experiment stayed registered on the test computer, so later every entry opened the program of the experiment, also the real one. Remove it with `Get-AppxPackage BulkShare.Spike | Remove-AppxPackage`.

## Not tested

- How the item looks in the real menu, with its icon.
- The route with a self-signed certificate. It needs a certificate in Trusted People, which is a security setting, so the owner decides.
- Windows 10.

## For M2

Build one DLL, use the classic entry by default, and switch to the package once it is signed. See [decision 0001](../decisions/0001-one-menu-dll.md).
