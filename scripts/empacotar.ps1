#Requires -Version 5.1
# Assemble locally. Neither this script nor the signer publishes assets.
param(
    [ValidateSet('debug','release')][string]$Perfil = 'release',
    [string]$Destino = 'dist\Walden',
    [string]$Runtime = '',
    [string]$Chave = "$env:LOCALAPPDATA\Walden\Publicador\chave.dpapi",
    [string]$Repositorio = ''
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'ambiente.ps1')
Push-Location $Root
try {
    $dest = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destino)
    $version = [regex]::Match((Get-Content -LiteralPath 'Cargo.toml' -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
    if (-not $version) { throw 'Versao de pacote invalida.' }
    $bin = "$Artifacts\atualizador\$Perfil"
    $signer = "$bin\walden-publish.exe"
    $key = (Resolve-Path -LiteralPath $Chave).Path
    $public = "$Root\updater\chave-publica.hex"
    $release = Join-Path (Split-Path -Parent $dest) "github-releases\v$version-alpha"
    $installed = "$dest\versoes\$version"
    if ((Test-Path -LiteralPath $dest) -or (Test-Path -LiteralPath $release)) {
        throw 'Destino ou versao existente. Use -Destino em uma pasta nova. Nao misture arquivos de duas versoes.'
    }
    foreach ($item in @("$Artifacts\$Perfil\walden.exe", "$bin\walden-launcher.exe")) {
        if ((Get-Item -LiteralPath $item).VersionInfo.FileVersion -ne $version) {
            throw "Versao incorreta em $item. Recompile primeiro."
        }
    }
    & "$PSScriptRoot\runtime.ps1" -Perfil $Perfil -Runtime $Runtime -Destino $installed
    & python -B "$PSScriptRoot\revisar.py" $installed "$bin\walden-launcher.exe"
    if ($LASTEXITCODE) { throw 'Falha na verificacao de privacidade.' }
    & $signer pack $key $public $version $installed $release
    if ($LASTEXITCODE) { throw 'Nao foi possivel assinar o pacote.' }
    $manifest = "$release\walden-windows-x64.json"
    Copy-Item -LiteralPath $manifest -Destination "$dest\base.json"
    Copy-Item -LiteralPath $manifest -Destination $installed
    Copy-Item -LiteralPath "$bin\walden-launcher.exe" -Destination "$dest\Walden.exe"
    Copy-Item -LiteralPath "$Root\LEIA-ME.txt","$Root\LICENSE","$Root\ATUALIZACOES.md" -Destination $dest
    $null = New-Item -Path "$dest\atualizacoes" -ItemType Directory
    if ($Repositorio) {
        & "$PSScriptRoot\canal.ps1" -Perfil $Perfil -Repositorio $Repositorio -Chave $key -Destino "$dest\canal.json"
    }
    $test = Start-Process -FilePath "$dest\Walden.exe" -ArgumentList '--check-install' -WorkingDirectory $dest -WindowStyle Hidden -PassThru -Wait
    if ($test.ExitCode -ne 0) { throw "Falha no teste do pacote $version." }
    Write-Host "Portatil pronto em $dest"
    Write-Host "Arquivos assinados em $release. Nada publicado."
} finally { Pop-Location }
