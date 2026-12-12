# Gera assets\sensoryx.ico (16 a 256 px) e assets\icon-256.png a partir de:
#   icon-small.svg  -> 16, 20, 24, 32, 40, 48 px (traço reforçado: tamanhos de barra de título e tarefas)
#   icon.svg        -> 64, 96, 128, 256 px (traço original: ícones grandes do Explorer)
# Renderiza com o Edge (ou Chrome) em modo headless, que desenha o SVG com fidelidade, e monta o .ico no
# formato clássico: até 128 px como BMP de 32 bits e só o de 256 px como PNG (alguns leitores, como o
# System.Drawing do .NET, falham com PNG em outros tamanhos).
# Uso: powershell -ExecutionPolicy Bypass -File assets\build-icons.ps1
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
$here = $PSScriptRoot

$browser = @(
  "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe",
  "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe",
  "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $browser) { throw "Edge ou Chrome nao encontrado" }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("sensoryx-icons-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $tmp | Out-Null

# Desenha o SVG em vários tamanhos numa única página e recorta cada um.
function Render-Sheet([string]$svg, [int[]]$sizes) {
  $uri = ([Uri](Join-Path $here $svg)).AbsoluteUri
  $x = 0; $imgs = ""; $pos = @{}
  foreach ($s in $sizes) {
    $imgs += "<img src='$uri' style='position:absolute;left:${x}px;top:0;width:${s}px;height:${s}px'>"
    $pos[$s] = $x
    $x += $s + 8
  }
  $html = Join-Path $tmp "$svg.html"
  "<!doctype html><html><body style='margin:0;background:transparent'>$imgs</body></html>" | Set-Content $html -Encoding UTF8
  $png = Join-Path $tmp "$svg.png"
  $argv = @(
    "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
    "--default-background-color=00000000", "--user-data-dir=`"$(Join-Path $tmp 'profile')`"",
    "--window-size=800,300", "--screenshot=`"$png`"", ([Uri]$html).AbsoluteUri
  )
  Start-Process -FilePath $browser -ArgumentList $argv -Wait -WindowStyle Hidden
  if (-not (Test-Path $png)) { throw "o navegador nao gerou a imagem de $svg" }
  $sheet = [System.Drawing.Bitmap]::FromFile($png)
  $out = @{}
  foreach ($s in $sizes) {
    $rect = New-Object System.Drawing.Rectangle($pos[$s], 0, $s, $s)
    $bmp = $sheet.Clone($rect, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $f = Join-Path $tmp "icon-$s.png"
    $bmp.Save($f, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $out[$s] = $f
  }
  $sheet.Dispose()
  return $out
}

# Entrada de ícone no formato BMP (DIB) de 32 bits: cabeçalho, pixels BGRA de baixo para cima e máscara AND.
function Get-DibBytes([string]$pngPath) {
  $bmp = [System.Drawing.Bitmap]::FromFile($pngPath)
  $n = $bmp.Width
  $rect = New-Object System.Drawing.Rectangle(0, 0, $n, $n)
  $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $stride = $data.Stride
  $raw = New-Object byte[] ($stride * $n)
  [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)
  $bmp.UnlockBits($data); $bmp.Dispose()

  $maskRow = [int]([Math]::Ceiling($n / 32.0) * 4)
  $ms = New-Object IO.MemoryStream
  $w = New-Object IO.BinaryWriter($ms)
  $w.Write([int]40); $w.Write([int]$n); $w.Write([int]($n * 2)); $w.Write([int16]1); $w.Write([int16]32)
  $w.Write([int]0); $w.Write([int]($n * $n * 4 + $maskRow * $n)); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0)
  for ($y = $n - 1; $y -ge 0; $y--) { $w.Write($raw, $y * $stride, $n * 4) }
  for ($y = $n - 1; $y -ge 0; $y--) {
    $row = New-Object byte[] $maskRow
    for ($x = 0; $x -lt $n; $x++) {
      if ($raw[$y * $stride + $x * 4 + 3] -eq 0) { $i = [int][Math]::Floor($x / 8); $row[$i] = $row[$i] -bor (0x80 -shr ($x % 8)) }
    }
    $w.Write($row)
  }
  $w.Flush()
  return , $ms.ToArray()
}

function Write-Ico([string]$path, [hashtable]$pngs) {
  $sizes = @($pngs.Keys | Sort-Object)
  $blobs = @(foreach ($s in $sizes) { if ($s -lt 256) { , (Get-DibBytes $pngs[$s]) } else { , ([IO.File]::ReadAllBytes($pngs[$s])) } })
  $ms = New-Object IO.MemoryStream
  $w = New-Object IO.BinaryWriter($ms)
  $w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$sizes.Count)
  $offset = 6 + 16 * $sizes.Count
  for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $b = $blobs[$i]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $w.Write([byte]$dim); $w.Write([byte]$dim); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([int16]1); $w.Write([int16]32); $w.Write([int]$b.Length); $w.Write([int]$offset)
    $offset += $b.Length
  }
  foreach ($b in $blobs) { $w.Write($b) }
  $w.Flush()
  [IO.File]::WriteAllBytes($path, $ms.ToArray())
}

try {
  $small = Render-Sheet "icon-small.svg" @(16, 20, 24, 32, 40, 48)
  $large = Render-Sheet "icon.svg" @(64, 96, 128, 256)
  $all = @{}
  foreach ($k in $small.Keys) { $all[$k] = $small[$k] }
  foreach ($k in $large.Keys) { $all[$k] = $large[$k] }
  Write-Ico (Join-Path $here "sensoryx.ico") $all
  Copy-Item $all[256] (Join-Path $here "icon-256.png") -Force
  Write-Host "Gerado: assets\sensoryx.ico ($(@($all.Keys).Count) tamanhos) e assets\icon-256.png"
} finally {
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
