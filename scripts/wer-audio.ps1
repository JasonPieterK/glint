# Writes the speech for the word error rate test (crates/glint-audio/src/wer.rs).
# Usage: wer-audio.ps1 -Out <folder>
param([Parameter(Mandatory)][string]$Out)
Add-Type -AssemblyName System.Speech
New-Item -ItemType Directory -Force $Out | Out-Null
# "|" is a thinking pause of 900 ms inside one dictation.
$lines = @(
  'Open Spotify and play some jazz.'
  'Open Chrome and search for the weather in Jakarta.'
  'Stop.'
  'Take a screenshot.'
  'Close Notepad.'
  'Turn off dark mode.'
  'Open WhatsApp and send a message to my brother.'
  'Minimize Discord and open Visual Studio Code.'
  'Split Claude and Chrome on my first monitor.'
  'Open Obsidian and create a new note about the meeting.'
  'I think we should move the deadline | to next Friday, because the design is not ready.'
  'Please remind me to buy milk, eggs, and coffee on the way home.'
  'The quarterly report needs two more charts | and a short summary at the top.'
  'Open Steam.'
  'Volume up.'
  'Can you check whether the server is still running after the update?'
)
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$text = New-Object System.Collections.Generic.List[string]
$i = 0
foreach ($voice in 'Microsoft David Desktop', 'Microsoft Zira Desktop') {
  foreach ($rate in 0, 4) {
    foreach ($line in $lines) {
      $s.SelectVoice($voice); $s.Rate = $rate
      $s.SetOutputToWaveFile((Join-Path $Out "$i.wav"), $fmt)
      $p = New-Object System.Speech.Synthesis.PromptBuilder
      $p.Culture = $s.Voice.Culture
      $first = $true
      foreach ($part in $line.Split('|')) {
        if (-not $first) { $p.AppendBreak([TimeSpan]::FromMilliseconds(900)) }
        $p.AppendText($part.Trim()); $first = $false
      }
      $s.Speak($p)
      $text.Add($line.Replace(' |', ''))
      $i++
    }
  }
}
$s.Dispose()
[IO.File]::WriteAllLines((Join-Path $Out 'text.txt'), $text)
"$i clips in $Out"
