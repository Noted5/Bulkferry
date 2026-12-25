# 0001: One menu DLL for both Windows entries

**Status:** accepted after experiment 2

The classic registry entry and the Windows 11 entry use the same `IExplorerCommand` DLL. The classic entry points to it with `ExplorerCommandHandler`.

**Why:** one code path, no limit on the number of files, and no admin rights. A normal command-line entry would start one process per file or hit the length limit.

**Consequences**
- The DLL is built with unwinding panics and catches them at the COM boundary.
- The identity package names the Windows App Runtime as a dependency, otherwise the window fails when it is started from the Windows 11 menu.
