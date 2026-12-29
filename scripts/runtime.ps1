#Requires -Version 5.1
param(
    [ValidateSet('debug','release')][string]$Perfil = 'release',
    [Parameter(Mandatory)][string]$Destino,
    [string]$Runtime = ''
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'ambiente.ps1')
if ($Runtime) {$Media = (Resolve-Path -LiteralPath $Runtime).Path}
$bin = Join-Path $Artifacts $Perfil
$dest = [IO.Path]::GetFullPath($Destino)
if (Test-Path -LiteralPath $dest) { throw 'Use uma nova pasta para o programa.' }
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -products '*' -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$dump = (Get-ChildItem "$vs\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" | Select-Object -Last 1).FullName
if (-not $dump) {throw 'Requer as ferramentas C++ x64 do Visual Studio.'}

# Same baseline as servo 0.9.0 / gstreamer_plugin_lists for Windows.
$plugins = @(
    'coreelements','nice','app','audioconvert','audioresample','gio','ogg',
    'opengl','opus','playback','theora','typefindfunctions','videoconvertscale',
    'volume','vorbis','audiofx','audioparsers','autodetect','deinterlace',
    'id3demux','interleave','isomp4','matroska','rtp','rtpmanager','videofilter',
    'vpx','wavparse','audiobuffersplit','dtls','id3tag','proxy','videoparsersbad',
    'webrtc','libav','wasapi'
)
$runtimeFiles = @{}
foreach ($entry in Get-ChildItem -LiteralPath "$Media\bin" -File -Filter '*.dll') {
    $runtimeFiles[$entry.Name] = $entry.FullName
}
$files = @{'WaldenApp.exe' = "$bin\walden.exe"; 'walden_core.dll' = "$bin\walden_core.dll"}
foreach ($plugin in $plugins) {
    $dll = "gst$plugin.dll"
    $files[$dll] = "$Media\lib\gstreamer-1.0\$dll"
}

# Resolve the import closure by batches, only inside this GStreamer distribution.
$queue = @($files.Values)
while ($queue.Count -gt 0) {
    $output = & $dump /NOLOGO /DEPENDENTS @queue
    if ($LASTEXITCODE) {throw "Nao foi possivel ler as dependencias do pacote."}
    $queue = @()
    foreach ($line in $output) {
        $dll = $line.Trim()
        if ($runtimeFiles.ContainsKey($dll) -and -not $files.ContainsKey($dll)) {
            $files[$dll] = $runtimeFiles[$dll]
            $queue += $files[$dll]
        }
    }
}
$null = New-Item -ItemType Directory -Force -Path $dest
foreach ($name in $files.Keys) {
    Copy-Item -LiteralPath $files[$name] -Destination (Join-Path $dest $name) -Force
}
Copy-Item -LiteralPath (Join-Path $Root 'LICENSE') -Destination $dest -Force
Copy-Item -LiteralPath "$Root\TERCEIROS.md","$Root\LEIA-ME.txt" -Destination $dest -Force
$licenseDir = Join-Path $dest 'licencas'
$ipcDir = Join-Path $licenseDir 'ipc-channel'
$null = New-Item -Path $ipcDir -ItemType Directory -Force
foreach ($notice in @('LICENSE-MIT','LICENSE-APACHE')) {
    Copy-Item -LiteralPath "$Root\.tools\motor\ipc-channel-0.23.2\$notice" -Destination $ipcDir
}
$bloodDir = Join-Path $licenseDir 'blood'
$null = New-Item -ItemType Directory -Path $bloodDir -Force
Copy-Item -LiteralPath "$Tools\LICENSE","$Tools\THIRD-PARTY-NOTICES.md","$Tools\UNICODE-LICENSE.txt" -Destination $bloodDir -Force
$packages = foreach ($manifest in @("$Root\Cargo.toml", "$Root\updater\Cargo.toml")) {
    $metadata = (& cargo metadata --manifest-path $manifest --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json)
    if ($LASTEXITCODE) { throw 'Falha ao enumerar as dependencias do Cargo.' }
    $metadata.packages
}
$packages | Sort-Object -Property name,version -Unique | Select-Object -Property name,version,license,repository |
    Export-Csv -LiteralPath "$licenseDir\rust.tsv" -Delimiter "`t" -NoTypeInformation -Encoding UTF8
if (Test-Path -LiteralPath "$Media\share\licenses") {
    Copy-Item -Path "$Media\share\licenses\*" -Destination $licenseDir -Recurse -Force
}
$bytes = (Get-ChildItem -LiteralPath $dest -File | Measure-Object -Property Length -Sum).Sum
Write-Host "Walden $Perfil em $dest. $($files.Count) arquivos de programa, $([math]::Round($bytes/1MB,1)) MiB."
