# Shared by the other scripts. Git for Windows brings OpenSSL along, so nothing has to be installed.
$openssl = @((Get-Command openssl -ErrorAction SilentlyContinue).Source, "$env:ProgramFiles\Git\mingw64\bin\openssl.exe", "$env:ProgramFiles\Git\usr\bin\openssl.exe") |
  Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $openssl) { throw 'OpenSSL is missing. It comes with Git for Windows.' }

function OpenSsl {
  # OpenSSL also reports good news as errors, so only its result counts.
  $ErrorActionPreference = 'Continue'
  & $openssl @args 2>$null | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "OpenSSL did not work: $($args[0])" }
}

# The public half of a secret key as 64 hex characters.
function PublicKey($secret) {
  $file = [IO.Path]::GetTempFileName()
  try {
    OpenSsl pkey -in $secret -pubout -outform DER -out $file
    $bytes = [IO.File]::ReadAllBytes($file)
    if ($bytes.Length -ne 44) { throw 'This is not an Ed25519 key.' }
    -join ($bytes[12..43] | ForEach-Object { $_.ToString('x2') })
  } finally { Remove-Item $file }
}
