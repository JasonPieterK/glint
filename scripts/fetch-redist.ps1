# Fetches the Microsoft VC++ 2015-2022 x64 redistributable into vendor\redist\.
# Checks the Authenticode signature (must be valid and signed by Microsoft).
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'vendor\redist'
$file = Join-Path $dir 'vc_redist.x64.exe'
$url = 'https://aka.ms/vs/17/release/vc_redist.x64.exe'

function Test-Redist($f) {
  $s = Get-AuthenticodeSignature -LiteralPath $f
  if ($s.Status -ne 'Valid') { return "signature status: $($s.Status)" }
  if ($s.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { return "signer is not Microsoft: $($s.SignerCertificate.Subject)" }
  return $null
}

New-Item -ItemType Directory -Force $dir | Out-Null
if (-not (Test-Path $file) -or (Test-Redist $file)) {
  $tmp = "$file.part"
  & curl.exe -L --fail --retry 3 -o $tmp $url
  if ($LASTEXITCODE -ne 0) { throw "download failed: $url (curl exit $LASTEXITCODE)" }
  $bad = Test-Redist $tmp
  if ($bad) { Remove-Item $tmp; throw "redist rejected: $bad" }
  Move-Item -Force $tmp $file
}
$sig = Get-AuthenticodeSignature -LiteralPath $file
Write-Host "file:   $file"
Write-Host "size:   $((Get-Item $file).Length) bytes"
Write-Host "sha256: $((Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLower())"
Write-Host "sig:    $($sig.Status), $($sig.SignerCertificate.Subject)"
Write-Host "ver:    $((Get-Item $file).VersionInfo.FileVersion)"
