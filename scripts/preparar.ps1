#Requires -Version 5.1
# Download pinned dependencies into this checkout. No machine-wide installation.
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Tools = Join-Path $Root '.tools'
$null = New-Item -ItemType Directory -Force -Path $Tools
& python -B "$PSScriptRoot\motor.py"
if ($LASTEXITCODE) { throw 'Falha ao preparar o motor. Requer Python 3.12+.' }
$SevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe'
if (-not (Test-Path -LiteralPath $SevenZip)) {
    $SevenZip = (Get-Command '7z.exe' -ErrorAction Stop).Source
}

function Get-WaldenFile([string]$File, [string]$Url, [string]$Hash) {
    $path = Join-Path $Tools $File
    if ((Test-Path -LiteralPath $path) -and (Get-FileHash -LiteralPath $path).Hash -eq $Hash) { return $path }
    Write-Host "Baixando $File"
    $part = "$path.part"
    & curl.exe --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 3 --retry-all-errors --output $part $Url
    if ($LASTEXITCODE -ne 0) { throw "Download interrompido. $Url" }
    if ((Get-FileHash -LiteralPath $part -Algorithm SHA256).Hash -ne $Hash) { throw "SHA-256 incorreto. $File" }
    Move-Item -LiteralPath $part -Destination $path -Force
    return $path
}

$Blood = Get-WaldenFile 'blood.zip' 'https://github.com/anomalyco/blood/releases/download/v0.0.25/blood-0.0.25-windows-x86_64.zip' '5a1b0c39c73243f5371d05e60f9f9880255f1d8e3b5069a86c4c77f4bf81b914'
if (-not (Test-Path -LiteralPath "$Tools\bin\blood.exe")) {
    & tar.exe -xf $Blood -C $Tools
    if ($LASTEXITCODE -ne 0) {throw 'Falha ao extrair Blood'}
}
$Llvm = Get-WaldenFile 'llvm.exe' 'https://github.com/llvm/llvm-project/releases/download/llvmorg-21.1.8/LLVM-21.1.8-win64.exe' '7a5386c26497db1691f320121e5b113364dd0274b98e55f15f4dbc00c0450113'
if (-not (Test-Path -LiteralPath "$Tools\llvm\bin\libclang.dll")) {
    & $SevenZip x -y "-o$Tools\llvm" $Llvm 'bin\clang.exe' 'bin\libclang.dll' 'bin\lld-link.exe' 'bin\llvm-lib.exe' 'bin\llvm-ar.exe' 'lib\clang\*' 'bin\LLVM-C.dll'
    if ($LASTEXITCODE -ne 0) { throw 'Falha ao extrair LLVM' }
}
# The 1.28 archive supplies runtime, headers, import libraries and pkg-config.
$Unpacker = Get-WaldenFile 'innoextract670.zip' 'https://github.com/UserUnknownFactor/innoextract_win/releases/download/670/innoextract670.zip' '79b69b9b1fcd98f42ccd4b245efdf6a03bcfb674ba6af482f5a46891c9ed4d14'
$Inno = Join-Path $Tools 'inno'
$null = New-Item -ItemType Directory -Force -Path $Inno
& tar.exe -xf $Unpacker -C $Inno
if ($LASTEXITCODE) { throw 'Falha ao extrair innoextract.' }
$Name = 'gstreamer-1.0-msvc-x86_64-1.28.10.exe'
$Url = "https://gstreamer.freedesktop.org/data/pkg/windows/1.28.10/msvc/$Name"
$Hash = '7c43ad886d746267f818e84aeaddafca1f7d41099a35ef0762b7bef181d3df11'
$Archive = Join-Path $Tools $Name
if (-not (Test-Path -LiteralPath $Archive) -or (Get-FileHash -LiteralPath $Archive).Hash -ne $Hash) {
    # Some CDN nodes truncate the full installer. Resume by byte range,
    # and verify the complete SHA-256 before extracting any part of it.
    $part = "$Archive.part"
    $size = 531583336
    $base = if (Test-Path -LiteralPath $part) {(Get-Item -LiteralPath $part).Length} else {0}
    while ($base -lt $size) {
        $end = [math]::Min($base + 8388607, $size - 1)
        Write-Progress -Activity 'GStreamer' -Status "$base / $size bytes" -PercentComplete (100 * $base / $size)
        $received = $false
        foreach ($suffix in @('', '?download=1', '?download=yes')) {
            & curl.exe --fail --location --silent --show-error --max-time 90 --proto '=https' --proto-redir '=https' --range "$base-$end" --output "$part.next" ($Url + $suffix)
            if ($LASTEXITCODE -eq 0 -and (Get-Item -LiteralPath "$part.next").Length -eq ($end - $base + 1)) {
                $received = $true
                break
            }
        }
        if (-not $received) {throw "Falha em $base bytes. Execute preparar.ps1 novamente para continuar."}
        $bytes = [IO.File]::ReadAllBytes("$part.next")
        $stream = [IO.File]::Open($part, [IO.FileMode]::Append)
        try { $stream.Write($bytes, 0, $bytes.Length) } finally { $stream.Dispose() }
        $base += $bytes.Length
    }
    Remove-Item -LiteralPath "$part.next" -ErrorAction SilentlyContinue
    if ((Get-FileHash -LiteralPath $part).Hash -ne $Hash) {
        Remove-Item -LiteralPath $part
        throw 'SHA-256 incorreto no GStreamer.'
    }
    Move-Item -LiteralPath $part -Destination $Archive -Force
}
$GstRoot = Join-Path $Tools 'gst-new'
if (-not (Test-Path -LiteralPath "$GstRoot\app\bin\gst-inspect-1.0.exe") -or -not (Test-Path -LiteralPath "$GstRoot\app\lib\gstreamer-1.0\gstvpx.dll")) {
    & "$Inno\innoextract.exe" -e -s -m -d $GstRoot -I 'app\bin' -I 'app\lib' -I 'app\libexec' -I 'app\include' -I 'app\share\licenses' $Archive
    if ($LASTEXITCODE) {throw 'Falha ao extrair GStreamer.'}
}
. (Join-Path $PSScriptRoot 'ambiente.ps1')
& blood version
if ($LASTEXITCODE) { throw 'Blood indisponivel.' }
& pkg-config --modversion gstreamer-1.0
if ($LASTEXITCODE) { throw 'SDK do GStreamer indisponivel.' }
& gst-inspect-1.0.exe --version
if ($LASTEXITCODE) { throw 'GStreamer indisponivel.' }
& gst-inspect-1.0.exe --exists vp9dec
if ($LASTEXITCODE) { throw 'Decodificador VP9 indisponivel para os exemplos locais.' }
