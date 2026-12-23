# Builds the Glint installer and the portable zip into dist\.
#   -UseDebug   use target\debug instead of building release (test only)
#   -SkipBuild  use the existing release build, do not run cargo
#   -NoModel    leave the Qwen3-VL model out of the installer (fast dev build)
# Signing: set GLINT_SIGN_THUMBPRINT to a code signing cert thumbprint. Unset = unsigned.
param([switch]$UseDebug, [switch]$SkipBuild, [switch]$NoModel)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Run($exe, [string[]]$a, [switch]$Quiet) {
  # Native tools write progress to stderr; only the exit code decides failure.
  $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
  if ($Quiet) { & $exe @a *> $null } else { & $exe @a 2>&1 | ForEach-Object { "$_" } | Out-Host }
  $code = $LASTEXITCODE
  $ErrorActionPreference = $old
  if ($code -ne 0) { throw "$exe failed with exit code $code" }
}

# Version from [workspace.package].
$ver = $null
$m = [regex]::Match((Get-Content -Raw "$root\Cargo.toml"), '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"')
if ($m.Success) { $ver = $m.Groups[1].Value }
if (-not $ver) {
  $m = [regex]::Match((Get-Content -Raw "$root\crates\glint-app\Cargo.toml"), '(?m)^\s*version\s*=\s*"([^"]+)"')
  if ($m.Success) { $ver = $m.Groups[1].Value }
}
if ($ver -notmatch '^\d+\.\d+\.\d+$') { throw "version '$ver' is not x.y.z" }
Write-Host "version $ver"

# Build.
if ($UseDebug) {
  $bin = "$root\target\debug"
  Write-Warning 'UseDebug: packaging a debug build. Do not ship this.'
} else {
  $bin = "$root\target\release"
  if (-not $SkipBuild) { Run cargo @('build', '--release', '-p', 'glint-app', '-p', 'glint-cli') }
}
if (-not (Test-Path "$bin\glint.exe")) { throw "missing $bin\glint.exe" }
$haveCli = Test-Path "$bin\glint-cli.exe"
if (-not $haveCli) {
  if ($UseDebug) { Write-Warning 'glint-cli.exe not found in target\debug, skipping it' }
  else { throw "missing $bin\glint-cli.exe" }
}

# Inputs that must exist.
$redist = "$root\vendor\redist\vc_redist.x64.exe"
if (-not (Test-Path $redist)) { throw 'vendor\redist\vc_redist.x64.exe missing. Run scripts\fetch-redist.ps1' }
$sig = Get-AuthenticodeSignature $redist
if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { throw 'vc_redist.x64.exe signature is not a valid Microsoft signature' }
$model = 'Qwen3VL-2B-Instruct-Q4_K_M.gguf', 'mmproj-Qwen3VL-2B-Instruct-F16.gguf'
if (-not $NoModel) {
  foreach ($f in $model) { if (-not (Test-Path "$root\vendor\llama\$f")) { throw "missing model $f. Run scripts\fetch-vendor.ps1 or use -NoModel" } }
}

# Stage.
$dist = "$root\dist"
$stage = "$dist\stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage, "$stage\vendor\whisper", "$stage\vendor\llama" | Out-Null
Copy-Item "$bin\glint.exe" $stage
if ($haveCli) { Copy-Item "$bin\glint-cli.exe" $stage }
Copy-Item "$root\assets\glint.ico" $stage
Copy-Item "$root\installer\LICENSE.txt" $stage

# Pruned vendor: only what whisper-server and llama-server need.
$wk = 'whisper-server.exe', 'whisper.dll', 'ggml.dll', 'ggml-base.dll', 'ggml-cpu-*.dll', 'ggml-base-q5_1.bin', 'ggml-large-v3-turbo-q5_0.bin'
foreach ($p in $wk) {
  $hit = Get-ChildItem "$root\vendor\whisper\$p" -File -ErrorAction SilentlyContinue
  if (-not $hit) { throw "vendor\whisper\$p not found. Run scripts\fetch-vendor.ps1" }
  $hit | Copy-Item -Destination "$stage\vendor\whisper"
}
New-Item -ItemType Directory -Force "$stage\vendor\whisper\cuda" | Out-Null
$ck = 'whisper-server.exe', 'whisper.dll', 'ggml.dll', 'ggml-base.dll', 'ggml-cpu-*.dll', 'ggml-cuda.dll', 'cublas64_12.dll', 'cublasLt64_12.dll', 'cudart64_12.dll'
foreach ($p in $ck) {
  $hit = Get-ChildItem "$root\vendor\whisper\cuda\$p" -File -ErrorAction SilentlyContinue
  if (-not $hit) { throw "vendor\whisper\cuda\$p not found. Run scripts\fetch-vendor.ps1" }
  $hit | Copy-Item -Destination "$stage\vendor\whisper\cuda"
}
$lk = 'llama-server.exe', 'llama-server-impl.dll', 'llama-common.dll', 'llama.dll', 'mtmd.dll', 'ggml.dll', 'ggml-base.dll', 'ggml-cpu-*.dll', 'libomp.dll', 'LICENSE-LLVM-OpenMP'
foreach ($p in $lk) {
  $hit = Get-ChildItem "$root\vendor\llama\$p" -File -ErrorAction SilentlyContinue
  if (-not $hit) { throw "vendor\llama\$p not found. Run scripts\fetch-vendor.ps1" }
  $hit | Copy-Item -Destination "$stage\vendor\llama"
}
# Smoke test: both servers must start from the pruned folders.
Run "$stage\vendor\whisper\whisper-server.exe" @('--help') -Quiet
Run "$stage\vendor\whisper\cuda\whisper-server.exe" @('--help') -Quiet
Run "$stage\vendor\llama\llama-server.exe" @('--version') -Quiet
Write-Host 'pruned servers start ok'

# Signing helper.
$thumb = $env:GLINT_SIGN_THUMBPRINT
function Sign($file) {
  if (-not $thumb) { return }
  $st = (Get-Command signtool.exe -ErrorAction SilentlyContinue).Source
  if (-not $st) { $st = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue | Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName }
  if (-not $st) { throw 'GLINT_SIGN_THUMBPRINT is set but signtool.exe was not found' }
  Run $st @('sign', '/sha1', $thumb, '/fd', 'SHA256', '/tr', 'http://timestamp.digicert.com', '/td', 'SHA256', $file)
}
if ($thumb) {
  Sign "$stage\glint.exe"
  if ($haveCli) { Sign "$stage\glint-cli.exe" }
} else {
  Write-Warning 'unsigned: SmartScreen will warn'
}

# Installer.
$setup = "$dist\Glint-$ver-win-x64-Setup.exe"
$nsis = 'C:\Program Files (x86)\NSIS\makensis.exe'
if (-not (Test-Path $nsis)) { $nsis = (Get-Command makensis.exe -ErrorAction Stop).Source }
$na = @('/WX', '/V2', "/DVERSION=$ver", "/DSTAGE=$stage", "/DROOT=$root", "/DOUTFILE=$setup")
if (-not $NoModel) { $na += '/DEMBED_MODEL' }
if ($haveCli) { $na += '/DHAVE_CLI' }
if (Test-Path $setup) { Remove-Item -Force $setup }
if (-not $NoModel) { foreach ($f in $model) { Copy-Item -Force "$root\vendor\llama\$f" $dist } }
Run $nsis ($na + "$root\installer\glint.nsi")
if (-not (Test-Path $setup)) { throw 'makensis did not produce the setup exe' }
Sign $setup

# Portable zip (no Qwen model, no installer-only files).
$zip = "$dist\Glint-$ver-win-x64.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip -CompressionLevel Optimal

# Checksums.
$out = @($setup, $zip)
if (-not $NoModel) { $out += $model | ForEach-Object { "$dist\$_" } }
$sums = foreach ($f in $out) { "$((Get-FileHash -Algorithm SHA256 $f).Hash.ToLower())  $(Split-Path -Leaf $f)" }
Set-Content -Path "$dist\SHA256SUMS" -Value $sums -Encoding ascii

Write-Host ''
Get-ChildItem ($out + "$dist\SHA256SUMS") | ForEach-Object { '{0,14:N0}  {1}' -f $_.Length, $_.Name }
if (-not $thumb) { Write-Host 'unsigned: SmartScreen will warn' }
