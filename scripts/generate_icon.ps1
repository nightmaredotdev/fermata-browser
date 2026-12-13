# Builds app/icons/icon.ico (embedded in the exe through fermata.rc) from app/icons/icon.svg.
# Microsoft Edge draws the SVG at each size, so small sizes are drawn, not scaled down.
# Then run scripts/compress_icon.py, which makes the images smaller, pixels unchanged.
# Every size is needed: without 20 and 40 px, Windows scales others at 125% and the
# icon blurs.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$svg = Join-Path $root 'app\icons\icon.svg'
$ico = Join-Path $root 'app\icons\icon.ico'
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe",
    "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $edge) { throw 'Microsoft Edge was not found.' }
$work = Join-Path ([IO.Path]::GetTempPath()) "fermata-icon-$PID"
New-Item -ItemType Directory -Path $work | Out-Null
try {
    Copy-Item $svg (Join-Path $work 'icon.svg')
    $sizes = 16, 20, 24, 32, 40, 48, 64, 256
    $images = foreach ($size in $sizes) {
        $page = Join-Path $work "$size.html"
        $png = Join-Path $work "$size.png"
        Set-Content -Path $page -Value "<!doctype html><body style='margin:0;overflow:hidden'><img src='icon.svg' width='$size' height='$size' style='display:block'>"
        # Edge logs to stderr, which is not an error here.
        $ErrorActionPreference = 'Continue'
        & $edge --headless --disable-gpu --hide-scrollbars --default-background-color=00000000 `
            "--user-data-dir=$work\profile" "--window-size=$size,$size" "--screenshot=$png" ([Uri]$page).AbsoluteUri 2>&1 | Out-Null
        $ErrorActionPreference = 'Stop'
        $bytes = [IO.File]::ReadAllBytes($png)
        # The PNG's width and height (bytes 16-23) must be the size asked for.
        $width = [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($bytes, 16))
        $height = [Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($bytes, 20))
        if ($width -ne $size -or $height -ne $size) { throw "Edge drew $size px as ${width}x$height." }
        , $bytes
    }
    # An .ico: a header, one directory entry per size, then each size as a PNG.
    $out = New-Object IO.MemoryStream
    $writer = New-Object IO.BinaryWriter $out
    $writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]$sizes.Count)
    $offset = 6 + 16 * $sizes.Count
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $side = if ($sizes[$i] -ge 256) { 0 } else { $sizes[$i] }
        $writer.Write([byte]$side); $writer.Write([byte]$side); $writer.Write([byte]0); $writer.Write([byte]0)
        $writer.Write([uint16]1); $writer.Write([uint16]32)
        $writer.Write([uint32]$images[$i].Length); $writer.Write([uint32]$offset)
        $offset += $images[$i].Length
    }
    foreach ($image in $images) { $writer.Write($image) }
    [IO.File]::WriteAllBytes($ico, $out.ToArray())
    "Wrote $ico ($($out.Length) bytes, sizes $($sizes -join ', '))"
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
