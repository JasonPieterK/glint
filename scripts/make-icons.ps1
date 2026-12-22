# Renders assets\logo.svg and assets\icons\*.svg into PNG, ICO and installer BMP files.
# Usage: powershell -File scripts\make-icons.ps1
param($Root = (Split-Path $PSScriptRoot -Parent))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, PresentationCore, WindowsBase

function ConvertTo-Color($value) { [Windows.Media.ColorConverter]::ConvertFromString($value) }

function ConvertTo-Brush($value, $svg) {
  if (-not $value -or $value -eq 'none') { return $null }
  if ($value -eq 'currentColor') { $value = '#ffffff' }
  if ($value -match '^url\(#(.+)\)$') {
    # userSpaceOnUse linear gradients only
    $def = $svg.SelectSingleNode("//*[@id='$($Matches[1])']")
    $brush = New-Object Windows.Media.LinearGradientBrush
    $brush.MappingMode = 'Absolute'
    $brush.StartPoint = New-Object Windows.Point ([double]$def.x1), ([double]$def.y1)
    $brush.EndPoint = New-Object Windows.Point ([double]$def.x2), ([double]$def.y2)
    foreach ($s in $def.ChildNodes) {
      $color = ConvertTo-Color $s.'stop-color'
      if ($s.'stop-opacity') { $color.A = [byte](255 * [double]$s.'stop-opacity') }
      $brush.GradientStops.Add((New-Object Windows.Media.GradientStop $color, ([double]$s.offset)))
    }
    return $brush
  }
  New-Object Windows.Media.SolidColorBrush (ConvertTo-Color $value)
}

# Presentation attributes come from the element or its closest parent.
function Get-Inherited($e, [string]$name) {
  while ($e -is [Xml.XmlElement]) {
    if ($e.HasAttribute($name)) { return $e.GetAttribute($name) }
    $e = $e.ParentNode
  }
}

# Handles only what these files use: g (translate, scale), path, circle, rect, ellipse.
function Add-Shapes($dc, $parent, $svg) {
  foreach ($e in $parent.ChildNodes | Where-Object { $_.NodeType -eq 'Element' -and $_.LocalName -notin 'title', 'defs' }) {
    if ($e.LocalName -eq 'g') {
      $pushed = 0
      foreach ($m in [regex]::Matches($e.GetAttribute('transform'), '(translate|scale)\(([^)]*)\)')) {
        $v = [double[]]($m.Groups[2].Value.Trim() -split '[ ,]+')
        if ($m.Groups[1].Value -eq 'translate') { $dc.PushTransform((New-Object Windows.Media.TranslateTransform $v[0], $v[1])) }
        else { $dc.PushTransform((New-Object Windows.Media.ScaleTransform $v[0], $v[-1])) }
        $pushed++
      }
      Add-Shapes $dc $e $svg
      for ($k = 0; $k -lt $pushed; $k++) { $dc.Pop() }
      continue
    }
    $geo = switch ($e.LocalName) {
      'path' {
        $rule = if ((Get-Inherited $e 'fill-rule') -eq 'evenodd') { 'F0 ' } else { 'F1 ' }
        [Windows.Media.Geometry]::Parse($rule + $e.d)
      }
      'circle' { New-Object Windows.Media.EllipseGeometry (New-Object Windows.Point ([double]$e.cx), ([double]$e.cy)), ([double]$e.r), ([double]$e.r) }
      'ellipse' { New-Object Windows.Media.EllipseGeometry (New-Object Windows.Point ([double]$e.cx), ([double]$e.cy)), ([double]$e.rx), ([double]$e.ry) }
      'rect' { New-Object Windows.Media.RectangleGeometry (New-Object Windows.Rect ([double]$e.x), ([double]$e.y), ([double]$e.width), ([double]$e.height)), ([double]$e.rx), ([double]$e.rx) }
      default { throw "Unsupported element '$_'" }
    }
    $pen = $null
    $stroke = ConvertTo-Brush (Get-Inherited $e 'stroke') $svg
    if ($stroke) {
      $pen = New-Object Windows.Media.Pen $stroke, ([double](Get-Inherited $e 'stroke-width'))
      if ((Get-Inherited $e 'stroke-linecap') -eq 'round') { $pen.StartLineCap = 'Round'; $pen.EndLineCap = 'Round' }
      if ((Get-Inherited $e 'stroke-linejoin') -eq 'round') { $pen.LineJoin = 'Round' }
    }
    $dc.DrawGeometry((ConvertTo-Brush (Get-Inherited $e 'fill') $svg), $pen, $geo)
  }
}

function Get-PngBytes([string]$svgPath, [int]$size) {
  $svg = ([xml](Get-Content $svgPath -Raw)).DocumentElement
  $box = [double]($svg.viewBox -split ' ')[2]
  $visual = New-Object Windows.Media.DrawingVisual
  $dc = $visual.RenderOpen()
  $dc.PushTransform((New-Object Windows.Media.ScaleTransform ($size / $box), ($size / $box)))
  Add-Shapes $dc $svg $svg
  $dc.Close()
  $target = New-Object Windows.Media.Imaging.RenderTargetBitmap $size, $size, 96, 96, ([Windows.Media.PixelFormats]::Pbgra32)
  $target.Render($visual)
  $encoder = New-Object Windows.Media.Imaging.PngBitmapEncoder
  $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($target))
  $stream = New-Object IO.MemoryStream
  $encoder.Save($stream)
  , $stream.ToArray()
}

function Save-Bmp([string]$path, [int]$width, [int]$height, [int]$mark) {
  $bitmap = New-Object Drawing.Bitmap $width, $height, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [Drawing.Graphics]::FromImage($bitmap)
  $g.Clear([Drawing.ColorTranslator]::FromHtml('#191919'))
  $stream = New-Object IO.MemoryStream (, (Get-PngBytes $logo $mark))
  $image = [Drawing.Image]::FromStream($stream)
  $g.DrawImage($image, [int](($width - $mark) / 2), [int](($height - $mark) / 2), $mark, $mark)
  $g.Dispose(); $image.Dispose()
  $bitmap.Save($path, [Drawing.Imaging.ImageFormat]::Bmp)
  $bitmap.Dispose()
}

$assets = Join-Path $Root 'assets'
$logo = Join-Path $assets 'logo.svg'
[IO.File]::WriteAllBytes((Join-Path $assets 'glint.png'), (Get-PngBytes $logo 512))
Save-Bmp (Join-Path $Root 'installer\welcome.bmp') 164 314 128
Save-Bmp (Join-Path $Root 'installer\header.bmp') 150 57 48

# ICO with PNG frames, each rendered from the vector at its own size.
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$frames = @(foreach ($s in $sizes) { , (Get-PngBytes $logo $s) })
$writer = New-Object IO.BinaryWriter ([IO.File]::Create((Join-Path $assets 'glint.ico')))
$writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($k = 0; $k -lt $sizes.Count; $k++) {
  $side = [byte]($sizes[$k] % 256)
  $writer.Write($side); $writer.Write($side); $writer.Write([uint16]0)
  $writer.Write([uint16]1); $writer.Write([uint16]32)
  $writer.Write([uint32]$frames[$k].Length); $writer.Write([uint32]$offset)
  $offset += $frames[$k].Length
}
foreach ($f in $frames) { $writer.Write($f) }
$writer.Close()

# UI icons: white on transparent, tinted by egui. 64 px covers 18 pt up to 350 % scale.
$out = Join-Path $assets 'icons\png'
New-Item -ItemType Directory -Force $out | Out-Null
foreach ($file in Get-ChildItem (Join-Path $assets 'icons\*.svg')) {
  [IO.File]::WriteAllBytes((Join-Path $out ($file.BaseName + '.png')), (Get-PngBytes $file.FullName 64))
}
[IO.File]::WriteAllBytes((Join-Path $out 'logo.png'), (Get-PngBytes $logo 64))

# Provider logos: white where the mark takes the text color, else the brand colors.
foreach ($file in Get-ChildItem (Join-Path $assets 'icons\providers\*.svg')) {
  [IO.File]::WriteAllBytes((Join-Path $file.DirectoryName ($file.BaseName + '.png')), (Get-PngBytes $file.FullName 64))
}
