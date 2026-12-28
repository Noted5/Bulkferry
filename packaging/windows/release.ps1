# Makes the installer and the signed files for a release on GitHub. The version comes from Cargo.toml.
#   powershell -ExecutionPolicy Bypass -File packaging\windows\release.ps1
# It publishes nothing. At the end it says what to upload. GitHub uses it with -Unsigned, and signs in a later step.
param([string]$Key = "$PSScriptRoot\..\..\docs\private\update-key.pem", [string]$Vpk = 'vpk', [string]$Out, [switch]$Unsigned)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\..\openssl.ps1"
$root = Resolve-Path "$PSScriptRoot\..\.."
$version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "([^"]+)"').Groups[1].Value
if (-not $Out) { $Out = "$root\target\releases\$version" }
if (Test-Path $Out) { throw "$Out exists already. Raise the version in Cargo.toml, or delete the folder." }
if (-not (Get-Command $Vpk -ErrorAction SilentlyContinue)) { throw 'The packing tool is missing. Run: dotnet tool install -g vpk --version 1.2.161' }
if (-not $Unsigned) {
  if (-not (Test-Path $Key)) { throw 'The key is missing. Run packaging\new-update-key.ps1 once.' }
  $public = if ($env:BULKSHARE_TEST_KEY) { $env:BULKSHARE_TEST_KEY } else { [IO.File]::ReadAllText("$root\assets\update-key.txt").Trim() }
  if ((PublicKey $Key) -ne $public) { throw 'This key does not fit to assets\update-key.txt, so nobody could install the update.' }
}

Push-Location $root
try { cargo build --release --workspace --locked; if ($LASTEXITCODE -ne 0) { throw 'The build failed.' } } finally { Pop-Location }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root\target" }

$stage = Join-Path ([IO.Path]::GetTempPath()) "bulkshare-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory "$stage\fonts" | Out-Null
try {
  foreach ($file in 'bulkshare-agent.exe', 'bulkshare-ui.exe', 'bulkshare_menu.dll') { Copy-Item "$target\release\$file" $stage }
  Copy-Item "$target\release\fonts\*" "$stage\fonts"
  Copy-Item "$root\LICENSE", "$root\THIRD_PARTY_NOTICES.md", "$root\THIRD_PARTY_LICENSES.txt" $stage
  $icon = Get-ChildItem "$target\release\build" -Recurse -Filter bulkshare.ico | Sort-Object LastWriteTime | Select-Object -Last 1
  # The app looks for updates by this name and this channel, so both must never change. Small steps between versions
  # (deltas) are off, because nothing checks the result of putting them together.
  & $Vpk pack --packId BulkShare --packVersion $version --packDir $stage --mainExe bulkshare-agent.exe --packTitle BulkShare --packAuthors Noted5 --icon $icon.FullName --channel win --delta None --shortcuts StartMenuRoot --outputDir $Out
  if ($LASTEXITCODE -ne 0) { throw 'Packing failed.' }
} finally { Remove-Item $stage -Recurse }

# Only these are for the release. The rest is for other ways of installing.
$wanted = 'Setup\.exe$|-full\.nupkg$|^releases\.win\.json$'
Get-ChildItem $Out -File | Where-Object { $_.Name -notmatch $wanted } | Remove-Item
if ($Unsigned) { return Get-ChildItem $Out -File | ForEach-Object { $_.Name } }

$list = "$Out\releases.win.json"
OpenSsl pkeyutl -sign -rawin -inkey $Key -in $list -out "$list.sig"
if ((Get-Item "$list.sig").Length -ne 64) { throw 'The signature has a wrong length.' }
''
"BulkShare $version is ready in $Out"
"On GitHub: Releases, Draft a new release, tag v$version, and upload these files:"
Get-ChildItem $Out -File | ForEach-Object { "  $($_.Name)  $([math]::Round($_.Length / 1MB, 2)) MB" }
