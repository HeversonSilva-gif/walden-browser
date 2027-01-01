#Requires -Version 5.1
# Validacao do AppContainer padrao (Entrega 2, Frente A). Maquina Windows x64,
# checkout com build de release em target\release\walden.exe.
#
# O que o roteiro faz:
#   1. Confere versoes (Windows, Rust, Servo).
#   2. Deriva o SID do container (nome fixo "Walden.Conteudo") e concede
#      leitura/execucao apenas na pasta de instalacao (reversivel ao final).
#   3. Executa o teste de fumaca duas vezes: sem a variavel (container padrao,
#      sem sondas) e com WALDEN_POC_APPCONTAINER=1 (ligar as sondas da PoC).
#   4. Le os registros das provas escritos pelos processos de conteudo.
#   5. Imprime um resumo pronto para VALIDACAO.md.
#   6. Aponta a pasta de perfil da PoC antiga (Walden.PoC.Conteudo), se
#      existir, e o comando exato para remove-la (nada e apagado aqui).
#
# Reverter a concessao da pasta: icacls "<pasta>" /remove *<SID> /T
# (o roteiro imprime o comando exato ao final).

$ErrorActionPreference = 'Stop'
$Raiz = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $Raiz 'target\release\walden.exe'
$Perfil = 'Walden.Conteudo'

if (-not (Test-Path -LiteralPath $Exe)) {
    throw "Build ausente. Rode .\scripts\preparar.ps1 e .\scripts\compilar.ps1 -Release -Testes primeiro."
}

Write-Host '=== Versoes ==='
[System.Environment]::OSVersion | Format-List Version, VersionString
& cargo --version
& rustc --version
$lock = Join-Path $Raiz 'Cargo.lock'
$bloco = (Get-Content $lock) -join "`n"
if ($bloco -match 'name = "servo"[\s\S]{0,40}?version = "([0-9.]+)"') {
    Write-Host ("Servo (workspace): {0}" -f $Matches[1])
}

Write-Host '=== SID do container ==='
# O SID do container (S-1-15-2-…) vem de DeriveAppContainerSidFromAppContainerName,
# não de DeriveCapabilitySidsFromName — a segunda gera SIDs de capability
# (S-1-15-3-…) e não serve para o perfil (confirmado em Windows 11: com ela,
# o CreateProcessW falha com o erro 4250). Esta API devolve HRESULT: sucesso é 0.
$fonte = @'
using System;
using System.Runtime.InteropServices;
public static class Sids {
    [DllImport("KernelBase.dll", CharSet = CharSet.Unicode)]
    private static extern int DeriveAppContainerSidFromAppContainerName(
        string name, out IntPtr sid);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
    private static extern int ConvertSidToStringSidW(IntPtr sid, out IntPtr text);
    [DllImport("kernel32.dll")]
    private static extern IntPtr LocalFree(IntPtr h);
    public static string Sid(string name) {
        IntPtr sid;
        int hr = DeriveAppContainerSidFromAppContainerName(name, out sid);
        if (hr != 0) throw new Exception("hr=0x" + hr.ToString("X8"));
        IntPtr texto;
        if (ConvertSidToStringSidW(sid, out texto) == 0)
            throw new System.ComponentModel.Win32Exception();
        string resultado = Marshal.PtrToStringUni(texto);
        LocalFree(texto);
        LocalFree(sid);
        return resultado;
    }
}
'@
Add-Type -TypeDefinition $fonte
$SidContainer = [Sids]::Sid($Perfil)
Write-Host ("SID derivado de {0}: {1}" -f $Perfil, $SidContainer)

Write-Host '=== Concessao de leitura/execucao (reversivel) ==='
$pastas = @(Split-Path -Parent $Exe)
foreach ($nome in 'GST_PLUGIN_PATH', 'GST_PLUGIN_PATH_1_0', 'GST_PLUGIN_SYSTEM_PATH', 'GST_PLUGIN_SYSTEM_PATH_1_0') {
    $valor = [System.Environment]::GetEnvironmentVariable($nome)
    if ($valor -and (Test-Path -LiteralPath $valor)) { $pastas += $valor }
}
foreach ($pasta in ($pastas | Select-Object -Unique)) {
    & icacls $pasta /grant ("*{0}:(OI)(CI)(RX)" -f $SidContainer) | Out-Host
    Write-Host ("Reverter com: icacls `"{0}`" /remove *{1} /T" -f $pasta, $SidContainer)
}

# A prova 4a só é conclusiva se %LOCALAPPDATA%\Walden existir.
$PerfilWalden = Join-Path $env:LOCALAPPDATA 'Walden'
if (-not (Test-Path -LiteralPath $PerfilWalden)) {
    New-Item -ItemType Directory -Path $PerfilWalden | Out-Null
    Write-Host ("Criada pasta vazia para a sonda: {0}" -f $PerfilWalden)
}
# A sonda de leitura tenta ler um arquivo existente; sem arquivo, ela fica
# inconclusiva. Garante um marcador conhecido para a prova.
$SondaLeitura = Join-Path $PerfilWalden 'poc-leitura-sonda.txt'
if (-not (Test-Path -LiteralPath $SondaLeitura)) {
    Set-Content -LiteralPath $SondaLeitura -Value 'sonda de leitura da PoC AppContainer' -Encoding ascii
    Write-Host ("Arquivo sonda criado para a prova de leitura: {0}" -f $SondaLeitura)
}

$Inicio = Get-Date
function Executar-Smoke([string]$Rotulo, [bool]$ComProvas) {
    Write-Host ("=== Teste de fumaca: {0} ===" -f $Rotulo)
    if ($ComProvas) { $env:WALDEN_POC_APPCONTAINER = '1' } else { Remove-Item env:WALDEN_POC_APPCONTAINER -ErrorAction SilentlyContinue }
    & $Exe --check | Out-Host
    $codigo = $LASTEXITCODE
    Write-Host ("Resultado {0}: exit {1}" -f $Rotulo, $codigo)
    return $codigo
}
$SucessoPadrao = Executar-Smoke 'container padrao (sem sondas)' $false
$SucessoContainer = Executar-Smoke 'container com sondas (PoC)' $true
Remove-Item env:WALDEN_POC_APPCONTAINER -ErrorAction SilentlyContinue

Write-Host '=== Registros das provas (processos de conteudo) ==='
$PastaAC = Join-Path $env:LOCALAPPDATA ("Packages\{0}\AC" -f $Perfil)
$Registros = @(Get-ChildItem -LiteralPath $PastaAC -Filter 'poc-conteudo-*.log' -ErrorAction SilentlyContinue |
    Where-Object { $_.LastWriteTime -ge $Inicio })
if (-not $Registros) {
    # Fora do container as sondas também renomeiam para poc-conteudo-<pid>.log
    # (com prefixo, nunca exatamente walden-poc-conteudo.log).
    $Registros = @(Get-ChildItem -LiteralPath $env:TEMP -Filter 'poc-conteudo-*.log' -ErrorAction SilentlyContinue |
        Where-Object { $_.LastWriteTime -ge $Inicio })
}
foreach ($registro in $Registros) {
    Write-Host ("--- {0}" -f $registro.Name)
    Get-Content -LiteralPath $registro.FullName | Out-Host
}
if (-not $Registros) {
    Write-Warning 'Nenhum registro das provas foi encontrado para esta execucao.'
}

Write-Host '=== Residuo da PoC (Entrega 1) ==='
$PerfilAntigo = Join-Path $env:LOCALAPPDATA 'Packages\Walden.PoC.Conteudo'
if (Test-Path -LiteralPath $PerfilAntigo) {
    Write-Host ("Pasta de perfil da PoC antiga encontrada (o container atual e {0}):" -f $Perfil)
    Write-Host $PerfilAntigo
    Write-Host ("Comando para remove-la, se desejado:")
    Write-Host ("Remove-Item -LiteralPath '{0}' -Recurse -Force" -f $PerfilAntigo)
} else {
    Write-Host 'Sem residuo da PoC antiga (Walden.PoC.Conteudo).'
}

Write-Host '=== Resumo (cole em VALIDACAO.md) ==='
Write-Host ("| container padrao (sem sondas) | exit {0} |" -f $SucessoPadrao)
Write-Host ("| container com sondas (PoC) | exit {0} |" -f $SucessoContainer)
Write-Host ("| SID do container | {0} |" -f $SidContainer)
Write-Host ("| registros das provas | {0} arquivo(s) |" -f $Registros.Count)
