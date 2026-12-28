#Requires -Version 5.1
param([switch]$Release,[switch]$Testes,[switch]$Rede,[switch]$Carga)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'ambiente.ps1')
Push-Location $Root
try {
    & python -B "$PSScriptRoot\motor.py"
    if ($LASTEXITCODE) { throw 'Falha ao preparar o motor.' }
    Push-Location core
    try {
        & blood check
        if ($LASTEXITCODE) { throw 'Blood check falhou.' }
        if ($Testes) {
            & blood test
            if ($LASTEXITCODE) { throw 'Blood test falhou.' }
            & blood lint
            if ($LASTEXITCODE) { throw 'Blood lint falhou.' }
        }
    } finally { Pop-Location }
    $options = @('--locked')
    $profile = 'debug'
    if ($Release) {
        $profile = 'release'
        $options += '--release'
    }
    & cargo build @options
    if ($LASTEXITCODE) { throw 'A compilacao falhou.' }
    $updater = @('--manifest-path', "$Root\updater\Cargo.toml", '--target-dir', "$Artifacts\atualizador")
    & cargo build @options @updater
    if ($LASTEXITCODE) { throw 'A compilacao do atualizador falhou.' }
    if ($Testes) {
        & cargo test @options @updater
        if ($LASTEXITCODE) { throw 'Os testes do atualizador falharam.' }
        & cargo test @options
        if ($LASTEXITCODE) { throw 'Os testes de Rust falharam.' }
        $check = @('--check')
        if ($Rede) { $check += '--network' }
        if ($Carga) { $check += '--stress' }
        $run = Start-Process -FilePath "$Artifacts\$profile\walden.exe" -ArgumentList $check -WindowStyle Hidden -Wait -PassThru
        if ($run.ExitCode -ne 0) { throw 'O teste integrado falhou.' }
    }
    Write-Host "Executavel criado em $Artifacts\$profile\walden.exe"
} finally { Pop-Location }
