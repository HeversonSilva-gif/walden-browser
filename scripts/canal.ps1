#Requires -Version 5.1
# Offline. Save the signed binding outside the installation unless requested.
param(
    [Parameter(Mandatory)][string]$Repositorio,
    [string]$Destino = 'dist\canal.json',
    [string]$Chave = "$env:LOCALAPPDATA\Walden\Publicador\chave.dpapi",
    [ValidateSet('debug','release')][string]$Perfil = 'release'
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Artifacts = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $Root 'target' }
Push-Location $Root
try {
    $file = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destino)
    if ((Test-Path -LiteralPath $file) -or [IO.Path]::GetFileName($file) -ne 'canal.json') {
        throw 'Especifique um caminho novo terminado em canal.json.'
    }
    $null = New-Item -ItemType Directory -Force -Path (Split-Path -Parent $file)
    & "$Artifacts\atualizador\$Perfil\walden-publish.exe" github $Chave "$Root\updater\chave-publica.hex" $Repositorio $file
    if ($LASTEXITCODE) { throw 'Falha ao assinar a configuracao.' }
    Write-Host "Canal assinado em $file. Coloque esse arquivo ao lado de Walden.exe para usar GitHub Releases."
} finally { Pop-Location }
