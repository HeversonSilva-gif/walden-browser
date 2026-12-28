#Requires -Version 5.1
# Dot-source in a fresh PowerShell before a distributable build. This keeps
# native source paths away from the Windows profile. No credentials are copied.
param([Parameter(Mandatory)][string]$Pasta)
$ErrorActionPreference = 'Stop'
$rootProject = (Resolve-Path -LiteralPath (Split-Path -Parent $PSScriptRoot)).Path
$work = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Pasta).TrimEnd('\')
if ($work.StartsWith($rootProject, [StringComparison]::OrdinalIgnoreCase) -or
    $work.StartsWith($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -or
    $work.Length -lt 4) { throw 'Escolha uma pasta de build dedicada, fora do perfil e do projeto.' }
$null = New-Item -Path $work -ItemType Directory -Force
$env:CARGO_HOME = Join-Path $work 'cargo'
$env:CARGO_TARGET_DIR = Join-Path $work 'target'
$flags = @(
    "--remap-path-prefix=$env:USERPROFILE=profile",
    "--remap-path-prefix=$rootProject=walden",
    "--remap-path-prefix=$work=build"
)
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
Write-Host 'Ambiente de distribuicao pronto apenas nesta sessao.'
