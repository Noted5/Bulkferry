# Installs the Bulkferry that was built here, for this user only. No administrator needed.
#   cargo build --release --workspace
#   powershell -ExecutionPolicy Bypass -File packaging\windows\install.ps1            install or update
#   powershell -ExecutionPolicy Bypass -File packaging\windows\install.ps1 -Remove    remove again
# The real installer comes with version 1.0. Settings and received files always stay.
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$built = Join-Path $PSScriptRoot '..\..\target\release'
$target = Join-Path $env:LOCALAPPDATA 'Programs\Bulkferry'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Bulkferry.lnk'
$agent = Join-Path $target 'bulkferry-agent.exe'
$files = 'bulkferry-agent.exe', 'bulkferry-ui.exe', 'bulkferry_menu.dll'
# Older copies had these next to the program. Now Bulkferry fetches them itself, see decision 0002.
$loader = 'Microsoft.WindowsAppRuntime.Bootstrap.dll', 'Microsoft.WindowsAppRuntime.Bootstrap.license.txt'

if (-not $Remove) { foreach ($file in $files) { if (-not (Test-Path "$built\$file")) { throw "$file is missing. Run: cargo build --release --workspace" } } }

# An update keeps what the person has switched off in the settings of Bulkferry or in the Task Manager.
$options = @('--install')
if (Test-Path $agent) {
  $start = 'HKCU:\Software\Microsoft\Windows\CurrentVersion'
  $approved = (Get-ItemProperty "$start\Explorer\StartupApproved\Run" -ErrorAction SilentlyContinue).Bulkferry
  if (-not (Get-ItemProperty "$start\Run" -ErrorAction SilentlyContinue).Bulkferry -or ($approved -and ($approved[0] -band 1))) { $options += '--no-autostart' }
  if (-not (Test-Path 'HKCU:\Software\Classes\AllFilesystemObjects\shell\Bulkferry')) { $options += '--no-menu' }
}

# Stops the running Bulkferry and takes everything out of the registry.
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
    if (Get-ChildItem $target) { "Bulkferry is removed. One file is still open in the Explorer. After the next sign-in, $target can be deleted." }
    else { Remove-Item $target; 'Bulkferry is removed.' }
  }
  return
}

New-Item -ItemType Directory -Force "$target\fonts" | Out-Null
foreach ($file in $files) { Copy-Item "$built\$file" $target }
Copy-Item "$built\fonts\*" "$target\fonts" -Force
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$shortcut.TargetPath = $agent; $shortcut.WorkingDirectory = $target; $shortcut.Description = 'Send files to people nearby'; $shortcut.Save()
$setup = Start-Process $agent $options -Wait -PassThru
if ($setup.ExitCode -ne 0) { throw 'The setup did not finish.' }
Start-Process $agent
"Bulkferry is installed in $target"
