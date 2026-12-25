# Writes THIRD-PARTY-NOTICES.txt from cargo metadata, the licence files in the local cargo
# registry and installer\licenses (texts copied from the official source of each project).
# Offline. Run `cargo fetch` first. Run it again after each change to Cargo.lock.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$lic = Join-Path $root 'installer\licenses'
$utf8 = New-Object Text.UTF8Encoding $false

# Crates that do not include a licence file: the text comes from installer\licenses\crates.
$alias = @{ 'profiling-procmacros' = 'profiling' }
foreach ($n in 'ecolor', 'eframe', 'egui-wgpu', 'egui-winit', 'egui_glow', 'emath', 'epaint', 'epaint_default_fonts') { $alias[$n] = 'egui' }
# Upstream publishes no licence text for these. A new crate without a text stops the script.
$noText = 'adobe-cmap-parser', 'pdf-extract', 'type1-encoding-parser'

# Bundled parts that are not crates: name, licence, source, file.
$parts = @(
  @('whisper.cpp b5907', 'MIT', 'https://github.com/ggml-org/whisper.cpp', 'whisper.cpp.txt'),
  @('llama.cpp b13568', 'MIT', 'https://github.com/ggml-org/llama.cpp', 'llama.cpp.txt'),
  @('llamafile sgemm (in whisper.cpp and llama.cpp)', 'MIT', 'https://github.com/ggml-org/llama.cpp/blob/b13568/ggml/src/ggml-cpu/llamafile/sgemm.cpp', 'llamafile-sgemm.txt'),
  @('cpp-httplib (in whisper.cpp and llama.cpp)', 'MIT', 'https://github.com/yhirose/cpp-httplib', 'cpp-httplib.txt'),
  @('JSON for Modern C++ (in whisper.cpp and llama.cpp)', 'MIT', 'https://github.com/nlohmann/json', 'nlohmann-json.txt'),
  @('miniaudio (in whisper.cpp and llama.cpp)', 'MIT-0 or public domain', 'https://github.com/mackron/miniaudio', 'miniaudio.txt'),
  @('stb_vorbis (in whisper.cpp)', 'MIT or public domain', 'https://github.com/nothings/stb', 'stb-vorbis.txt'),
  @('BoringSSL 0.20261208.0 (in llama.cpp)', 'Apache-2.0 and others', 'https://boringssl.googlesource.com/boringssl', 'boringssl.txt'),
  @('Wuffs (in llama.cpp)', 'see text', 'https://github.com/google/wuffs', 'wuffs.txt'),
  @('subprocess.h (in llama.cpp)', 'Unlicense', 'https://github.com/sheredom/subprocess.h', 'subprocess.txt'),
  @('xxHash (in llama.cpp)', 'BSD-2-Clause', 'https://github.com/Cyan4973/xxHash', 'xxhash.txt'),
  @('rotate-bits (in llama.cpp)', 'MIT', 'https://github.com/ggml-org/llama.cpp/tree/b13568/vendor/hash/rotate-bits', 'rotate-bits.txt'),
  @('SHA-1 and SHA-256 code (in llama.cpp)', 'public domain', 'https://github.com/ggml-org/llama.cpp/tree/b13568/vendor/hash', 'sha.txt'),
  @('Jitterentropy (in the aws-lc-sys crate)', 'BSD-3-Clause (chosen from: BSD-3-Clause OR GPL-2.0)', 'https://github.com/aws/aws-lc', 'jitterentropy.txt'),
  @('s2n-bignum (in the aws-lc-sys crate)', 'see text', 'https://github.com/aws/aws-lc', 's2n-bignum.txt'),
  @('fiat-crypto (in the aws-lc-sys crate)', 'MIT', 'https://github.com/aws/aws-lc', 'fiat-crypto.txt'),
  @('LLVM OpenMP runtime (libomp.dll)', 'Apache-2.0 WITH LLVM-exception', 'https://github.com/llvm/llvm-project', 'llvm-openmp.txt'),
  @('Whisper models in ggml format', 'MIT', 'https://huggingface.co/ggerganov/whisper.cpp and https://github.com/openai/whisper', 'whisper-models.txt'),
  @('Qwen3-VL 2B Instruct GGUF model (optional files)', 'Apache-2.0', 'https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct-GGUF', 'qwen3-vl.txt'),
  @('Hugeicons free icons', 'MIT', 'https://hugeicons.com', 'hugeicons.txt'),
  @('LobeHub icons', 'MIT', 'https://github.com/lobehub/lobe-icons', 'lobehub.txt'),
  @('Provider logos', 'see text', 'assets/icons/providers', 'provider-logos.txt'),
  @('Fonts in egui', 'MIT, Bitstream Vera, OFL-1.1, Ubuntu-font-1.0', 'https://github.com/emilk/egui', 'fonts.txt')
)

function Read-Text($path) {
  $t = [IO.File]::ReadAllText($path).TrimStart([char]0xFEFF) -replace "`r`n?", "`n"
  ($t -replace '[ \t]+(?=\n|$)', '').Trim("`n")
}

Push-Location $root
[Console]::OutputEncoding = $utf8
try { $json = & cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc } finally { Pop-Location }
if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed with exit code $LASTEXITCODE" }
$meta = ConvertFrom-Json ($json -join '')
$pkg = @{}; foreach ($p in $meta.packages) { $pkg[$p.id] = $p }
$node = @{}; foreach ($n in $meta.resolve.nodes) { $node[$n.id] = $n }

# Walk the graph from the workspace. Dev dependencies do not count.
$seen = @{}
$todo = New-Object Collections.Generic.Stack[string]
foreach ($id in $meta.workspace_members) { $todo.Push($id) }
while ($todo.Count) {
  $id = $todo.Pop()
  if ($seen[$id]) { continue }
  $seen[$id] = $true
  foreach ($d in $node[$id].deps) {
    if ($d.dep_kinds | Where-Object { $_.kind -ne 'dev' }) { $todo.Push($d.pkg) }
  }
}
$crates = $seen.Keys | ForEach-Object { $pkg[$_] } | Where-Object { $_.source } | Sort-Object name, version

$texts = New-Object Collections.Specialized.OrderedDictionary   # licence text -> crates
$list = @(); $missing = @()
foreach ($p in $crates) {
  $id = "$($p.name) $($p.version)"
  $shown = if ($p.name -eq 'self_cell') { 'Apache-2.0 (chosen from: ' + $p.license + ')' } else { $p.license }
  $line = "$id | $shown | $($p.repository)"
  if ($p.authors) { $line += ' | ' + ($p.authors -join ', ') }
  $list += $line

  $dir = Split-Path -Parent $p.manifest_path
  $files = @(Get-ChildItem $dir -File | Where-Object { $_.Name -match '^(licen[sc]e|copying|notice|unlicense|copyright)' -and $_.Name -notmatch 'GPL' })
  # A free choice that includes MIT: the MIT text has the copyright line, so the Apache text is not necessary.
  if ($p.license -notmatch '\bAND\b' -and ($files | Where-Object { $_.Name -match 'MIT' })) {
    $files = @($files | Where-Object { $_.Name -match 'MIT|notice|copyright' })
  }
  $files = @($files | ForEach-Object FullName)
  if (-not $files) {
    $name = if ($alias[$p.name]) { $alias[$p.name] } else { $p.name }
    $f = Join-Path $lic "crates\$name.txt"
    if (Test-Path $f) { $files = @($f) }
    elseif ($noText -contains $p.name) { $missing += $line }
    else { throw "no licence text for $id. Add installer\licenses\crates\$($p.name).txt from the official source" }
  }
  if ($p.name -eq 'epaint_default_fonts') { $files += Get-ChildItem "$dir\fonts\*.txt" | ForEach-Object FullName }
  foreach ($f in $files) {
    $t = Read-Text $f
    if (-not $texts.Contains($t)) { $texts[$t] = New-Object Collections.Generic.List[string] }
    if (-not $texts[$t].Contains($id)) { $texts[$t].Add($id) }
  }
}

$bar = '=' * 78
$out = New-Object Text.StringBuilder
function Add($s) { [void]$out.Append("$s`n") }
Add 'THIRD-PARTY NOTICES FOR GLINT'
Add ''
Add 'Glint includes the third-party software, models, fonts and icons in this file.'
Add 'Each part keeps its own licence. The MIT licence of Glint is in LICENSE.'
Add 'scripts\make-notices.ps1 writes this file. Do not edit it by hand.'
Add ''
Add 'The setup file also contains the Microsoft Visual C++ Redistributable. Microsoft'
Add 'licenses it under its own terms. The file is not changed.'
Add ''
Add 'Parts of Glint are based on earlier code under the MIT text in LICENSE:'
Add 'Copyright (c) 2026 Saad Kamal and Opensky contributors'
Add ''
Add $bar; Add 'PART 1: PROGRAMS, MODELS, FONTS AND ICONS'; Add $bar
foreach ($x in $parts) {
  Add ''; Add $x[0]; Add "Licence: $($x[1])"; Add "Source: $($x[2])"; Add ''
  Add (Read-Text (Join-Path $lic $x[3])); Add ''; Add ('-' * 78)
}
Add ''; Add $bar; Add "PART 2: RUST CRATES ($($list.Count))"; Add $bar
Add 'Name and version | licence | source | authors in the crate manifest'
Add ''
foreach ($l in $list) { Add $l }
Add ''
Add 'These crates declare the MIT licence, but their projects publish no licence text:'
foreach ($l in $missing) { Add $l }
Add ''; Add $bar; Add 'PART 3: LICENCE TEXTS OF THE RUST CRATES'; Add $bar
foreach ($t in $texts.Keys) {
  Add ''; Add ('Used by: ' + ($texts[$t] -join ', ')); Add ''; Add $t; Add ''; Add ('-' * 78)
}
if ($out.ToString() -match 'TERMS AND CONDITIONS FOR COPYING, DISTRIBUTION AND MODIFICATION') { throw 'the GPL text got into the notices' }
[IO.File]::WriteAllText((Join-Path $root 'THIRD-PARTY-NOTICES.txt'), $out.ToString(), $utf8)
Write-Host "$($list.Count) crates, $($texts.Count) texts, $($missing.Count) without a text"
$missing | ForEach-Object { Write-Host "  no text: $_" }
