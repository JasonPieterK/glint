# Fetches the local speech and vision servers and their models into vendor\.
# Resume-safe: partial files continue, valid files are skipped.
# Hashes: model hashes are pinned below. Zip hashes come from the
# GitHub release API (asset digest). Any entry with an empty hash is recorded
# in scripts\vendor.sha256 after the first download and checked on later runs.
# The CUDA build and the large Whisper model are for a local cargo build and the word error
# rate test. The installer does not contain them.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$store = Join-Path $PSScriptRoot 'vendor.sha256'
$WhisperTag = 'b5907'   # whisper.cpp release built next to v1.9.6 (v1.9.6 itself ships no binaries)
$LlamaTag = 'b13568'
$hf = 'https://huggingface.co'
$items = @(
  @{ Dir='whisper'; Name='whisper-bin-x64.zip'; Zip=$true;
     Url="https://github.com/ggml-org/whisper.cpp/releases/download/$WhisperTag/whisper-bin-x64.zip";
     Sha='ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b'; Check='whisper-server.exe' },
  @{ Dir='whisper'; Name='ggml-base-q5_1.bin';
     Url="$hf/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin";
     Sha='422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898' },
  @{ Dir='whisper'; Name='whisper-bin-win-cuda-12.4.0-x64.zip'; Zip=$true; Sub='cuda';
     Url="https://github.com/ggml-org/whisper.cpp/releases/download/$WhisperTag/whisper-bin-win-cuda-12.4.0-x64.zip";
     Sha='34f872ce724ca1ff0a4afca481853e5ee74250f8cb22153e499f953562846039'; Check='whisper-server.exe' },
  @{ Dir='whisper'; Name='ggml-large-v3-turbo-q5_0.bin';
     Url="$hf/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin";
     Sha='394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2' },
  @{ Dir='llama'; Name='llama-bin-win-cpu-x64.zip'; Zip=$true;
     Url="https://github.com/ggml-org/llama.cpp/releases/download/$LlamaTag/llama-$LlamaTag-bin-win-cpu-x64.zip";
     Sha='b01f87d2e3ce4c14008906cf14ce467e0757844b1a5bbc3e78bf6a1930a332dc'; Check='llama-server.exe' },
  @{ Dir='llama'; Name='Qwen3VL-2B-Instruct-Q4_K_M.gguf';
     Url="$hf/Qwen/Qwen3-VL-2B-Instruct-GGUF/resolve/52d6c8ffea26cc873ac5ad116f8631268d7eb503/Qwen3VL-2B-Instruct-Q4_K_M.gguf";
     Sha='089d75c52f4b7ffc56ba998ffc50aae89fcafc755f9e7208aacca281dca6c2ae' },
  @{ Dir='llama'; Name='mmproj-Qwen3VL-2B-Instruct-F16.gguf';
     Url="$hf/Qwen/Qwen3-VL-2B-Instruct-GGUF/resolve/52d6c8ffea26cc873ac5ad116f8631268d7eb503/mmproj-Qwen3VL-2B-Instruct-F16.gguf";
     Sha='c3d5afbef5287953acd57b4043d2269456e5761a4eaccb3b71b062996970aea5' }
)
$saved = @{}
if (Test-Path $store) { Get-Content $store | ForEach-Object { $p = $_ -split '\s+', 2; if ($p.Count -eq 2) { $saved[$p[1]] = $p[0] } } }
function Get-Hash($f) { (Get-FileHash -Algorithm SHA256 -LiteralPath $f).Hash.ToLower() }

foreach ($i in $items) {
  $dir = Join-Path $root "vendor\$($i.Dir)"
  New-Item -ItemType Directory -Force $dir | Out-Null
  $file = Join-Path $dir $i.Name
  $want = if ($i.Sha) { $i.Sha } else { $saved[$i.Name] }
  # A zip unpacks into Sub when the item has one (the CUDA build repeats the CPU file names).
  $into = if ($i.Sub) { Join-Path $dir $i.Sub } else { $dir }
  $unpacked = $i.Zip -and (Test-Path (Join-Path $into $i.Check))
  $valid = (Test-Path $file) -and $want -and ((Get-Hash $file) -eq $want)
  if ($unpacked -and -not (Test-Path $file)) { Write-Host "skip $($i.Name) (unpacked)"; continue }
  if (-not $valid) {
    Write-Host "download $($i.Name)"
    for ($try = 1; $try -le 2; $try++) {
      & curl.exe -L --fail --retry 3 -C - -o $file $i.Url
      if ($LASTEXITCODE -eq 0) { break }
      if ($try -eq 2) { throw "download failed: $($i.Url) (curl exit $LASTEXITCODE)" }
    }
    $got = Get-Hash $file
    if ($want -and $got -ne $want) { Remove-Item $file; throw "sha256 mismatch for $($i.Name): got $got" }
    if (-not $want) { Add-Content $store "$got  $($i.Name)"; Write-Host "recorded $($i.Name) $got" }
  } else { Write-Host "ok $($i.Name)" }
  if ($i.Zip -and -not (Test-Path (Join-Path $into $i.Check))) {
    New-Item -ItemType Directory -Force $into | Out-Null
    $tmp = Join-Path $dir '_unzip'
    if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
    Expand-Archive -LiteralPath $file -DestinationPath $tmp
    # Zips nest files under Release\ or the root; flatten every file into $into.
    Get-ChildItem $tmp -Recurse -File | ForEach-Object { Move-Item -Force $_.FullName (Join-Path $into $_.Name) }
    Remove-Item -Recurse -Force $tmp
  }
}
Write-Host 'vendor ready'
