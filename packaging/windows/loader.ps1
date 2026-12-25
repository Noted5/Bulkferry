# Fetches Microsoft's small loader for the Windows App Runtime and puts it next to this script. Only Windows 10 needs it.
# Microsoft allows it inside an app, but not on its own, so it is not in this repository.
$ErrorActionPreference = 'Stop'
$version = '2.7.2'
$sha256 = 'A9ADC6A1B868AA3FF4B726A27998F2C6D40DE025CA3AA5F695D7D93B04062B38'
$kind = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'win-arm64' } else { 'win-x64' }
$name = 'Microsoft.WindowsAppRuntime.Bootstrap'
$package = Join-Path ([IO.Path]::GetTempPath()) "bulkshare-$([Guid]::NewGuid().ToString('N')).zip"

[Net.ServicePointManager]::SecurityProtocol = 'Tls12'
$ProgressPreference = 'SilentlyContinue'
try {
  Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/microsoft.windowsappsdk.foundation/$version/microsoft.windowsappsdk.foundation.$version.nupkg" -OutFile $package -UseBasicParsing
  if ((Get-FileHash $package -Algorithm SHA256).Hash -ne $sha256) { throw 'The package from Microsoft is not the expected one.' }
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $zip = [IO.Compression.ZipFile]::OpenRead($package)
  try {
    [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("runtimes/$kind/native/$name.dll"), "$PSScriptRoot\$name.dll", $true)
    [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('license.txt'), "$PSScriptRoot\$name.license.txt", $true)
  } finally { $zip.Dispose() }
} finally { if (Test-Path $package) { Remove-Item $package } }
"$name.dll $version is ready."
