# Installs the BulkShare that was built here, for this user only. No administrator needed.
#   cargo build --release --workspace
#   powershell -ExecutionPolicy Bypass -File packaging\windows\install.ps1            install or update
#   powershell -ExecutionPolicy Bypass -File packaging\windows\install.ps1 -Remove    remove again
# The real installer comes with version 1.0. Settings and received files always stay.
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$built = Join-Path $PSScriptRoot '..\..\target\release'
$target = Join-Path $env:LOCALAPPDATA 'Programs\BulkShare'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'BulkShare.lnk'
$agent = Join-Path $target 'bulkshare-agent.exe'
$files = 'bulkshare-agent.exe', 'bulkshare-ui.exe', 'bulkshare_menu.dll'
# Microsoft's loader for the Windows App Runtime. Only Windows 10 needs it. It comes from Microsoft's package
# Microsoft.WindowsAppSDK.Foundation and lies next to this script.
$loader = 'Microsoft.WindowsAppRuntime.Bootstrap.dll'

if (-not $Remove -and [Environment]::OSVersion.Version.Build -lt 22000 -and -not (Test-Path "$PSScriptRoot\$loader")) { throw "Windows 10 needs $loader next to this script." }
if (-not $Remove) { foreach ($file in $files) { if (-not (Test-Path "$built\$file")) { throw "$file is missing. Run: cargo build --release --workspace" } } }

# Stops the running BulkShare and takes everything out of the registry.
if (Test-Path $agent) { Start-Process $agent '--uninstall' -Wait }

# The Explorer keeps the menu library open. It can be renamed, but not always deleted.
foreach ($file in $files + $loader) {
  $path = Join-Path $target $file
  if (Test-Path $path) { Rename-Item $path "$file.$([Guid]::NewGuid().ToString('N')).old" }
}
if (Test-Path $target) { Get-ChildItem $target -Filter '*.old' | Remove-Item -ErrorAction SilentlyContinue }

if ($Remove) {
  if (Test-Path $link) { Remove-Item $link }
  if (Test-Path "$target\fonts") { Remove-Item "$target\fonts" -Recurse }
  if (Test-Path $target) {
    if (Get-ChildItem $target) { "BulkShare is removed. One file is still open in the Explorer. After the next sign-in, $target can be deleted." }
    else { Remove-Item $target; 'BulkShare is removed.' }
  }
  return
}

New-Item -ItemType Directory -Force "$target\fonts" | Out-Null
foreach ($file in $files) { Copy-Item "$built\$file" $target }
if (Test-Path "$PSScriptRoot\$loader") { Copy-Item "$PSScriptRoot\$loader" $target }
Copy-Item "$built\fonts\*" "$target\fonts" -Force
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$shortcut.TargetPath = $agent; $shortcut.WorkingDirectory = $target; $shortcut.Description = 'Send files to people nearby'; $shortcut.Save()
$setup = Start-Process $agent '--install' -Wait -PassThru
if ($setup.ExitCode -ne 0) { throw 'The setup did not finish.' }
Start-Process $agent
"BulkShare is installed in $target"
