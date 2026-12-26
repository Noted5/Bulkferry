# Makes the key that signs new versions. Run it once, before the first release:
#   powershell -ExecutionPolicy Bypass -File packaging\new-update-key.ps1
# The secret half stays in docs\private, which is never published. Keep a copy of it somewhere else, offline:
# without it, installed copies cannot get updates any more. Whoever has it can send software to all of them.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\openssl.ps1"
$secret = Join-Path $PSScriptRoot '..\docs\private\update-key.pem'
$public = Join-Path $PSScriptRoot '..\assets\update-key.txt'
if (Test-Path $secret) { throw "There is a key already: $secret. A new one would cut off all installed copies." }
New-Item -ItemType Directory -Force (Split-Path $secret) | Out-Null
OpenSsl genpkey -algorithm ed25519 -out $secret
[IO.File]::WriteAllText($public, (PublicKey $secret) + "`n")
"The secret key is in $(Resolve-Path $secret). Copy it to a safe place now."
'The public half is in assets\update-key.txt and belongs into the next commit.'
