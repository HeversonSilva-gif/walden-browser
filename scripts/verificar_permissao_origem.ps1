#Requires -Version 5.1
# Verificacao do E5 (Fase E, decisao D5): o PermissionRequest do Servo 0.9.0
# expoe a origem do requerente? Somente leitura: nada e compilado, nada e
# alterado. A saida inteira vai para a thread do projeto.
#
# Onde procura a fonte (a primeira com o crate "servo" 0.9.0 decide):
#   .tools\motor\*          crates 0.9.0 preparados por scripts\motor.py
#   registry do cargo       crate "servo" 0.9.0 puro, extraido por cargo
#
# Veredito mecanico (evidencia em caminho:linha):
#   EXPOE         o struct ou um impl declara membro de origem/URL
#   NAO EXPOE     struct presente, sem membro de origem/URL
#   FONTE AUSENTE rodar .\scripts\preparar.ps1 (e uma compilacao anterior
#                 que extraia o crate "servo") antes de reexecutar
#
# Codigos de saida: 0 = veredito obtido; 1 = fonte ausente.

$ErrorActionPreference = 'Stop'
$Raiz = Split-Path -Parent $PSScriptRoot
$Motor = Join-Path $Raiz '.tools\motor'
# $Raizes entra no escopo da funcao Buscar pelo escopo do roteiro.
$Raizes = @()
if (Test-Path -LiteralPath $Motor) {
    $Raizes += @(Get-ChildItem -LiteralPath $Motor -Directory).FullName | Where-Object { $_ }
}
$CargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$Registro = Join-Path $CargoHome 'registry\src'
if (Test-Path -LiteralPath $Registro) {
    $Raizes += Get-ChildItem -LiteralPath $Registro -Directory |
        ForEach-Object { Join-Path $_.FullName 'servo-0.9.0' } |
        Where-Object { Test-Path -LiteralPath $_ }
}

function Buscar([string]$Padrao) {
    $achados = @()
    foreach ($raiz in $Raizes) {
        # O crate e grande; -Filter '*.rs' evita varrer binarios e metadados.
        # Erros de enumeracao (caminho longo) sao impressos e a varredura segue.
        $achados += @(Get-ChildItem -LiteralPath $raiz -Recurse -Filter '*.rs' -File -ErrorAction Continue |
            Select-String -Pattern $Padrao)
    }
    return $achados
}

# Extrai o bloco (struct ou impl) que comeca na linha do casamento: da
# linha inicial ate fechar a chave inicial (com teto de seguranca).
# Devolve linhas rotuladas; a impressao e o veredito leem o MESMO bloco.
function LinhasDoBloco([Microsoft.PowerShell.Commands.MatchInfo]$Ocorrencia, [int]$Teto) {
    $linhas = Get-Content -LiteralPath $Ocorrencia.Path
    $saida = @()
    $profundidade = 0
    $entrou = $false
    $inicio = $Ocorrencia.LineNumber
    for ($i = $inicio - 1; $i -lt $linhas.Count; $i++) {
        $linha = $linhas[$i]
        $abre = $linha.Length - $linha.Replace('{', '').Length
        $fecha = $linha.Length - $linha.Replace('}', '').Length
        $profundidade += $abre - $fecha
        if ($profundidade -gt 0) { $entrou = $true }
        $saida += [pscustomobject]@{
            Rotulo = '{0}:{1}: {2}' -f $Ocorrencia.Path, ($i + 1), $linha
            Texto  = $linha
        }
        if ($entrou -and $profundidade -le 0) { break }
        if (($i + 1) -ge ($inicio + $Teto)) {
            $saida += [pscustomobject]@{
                Rotulo = '{0}:{1}: [teto de {2} linhas atingido]' -f $Ocorrencia.Path, ($i + 2), $Teto
                Texto  = ''
            }
            break
        }
    }
    return $saida
}

# Raizes candidatas: crates preparados e o crate "servo" do registry.
if ($Raizes.Count -eq 0) {
    Write-Host 'VEREDITO: FONTE AUSENTE'
    Write-Host ("Nenhuma fonte do motor encontrada em {0} ou {1}." -f $Motor, $Registro)
    Write-Host 'Rode .\scripts\preparar.ps1 e uma compilacao (.\scripts\compilar.ps1 -Release -Testes) para extrair o crate "servo" 0.9.0, depois reexecute este roteiro.'
    exit 1
}
Write-Host '=== Raizes pesquisadas ==='
$Raizes | ForEach-Object { Write-Host $_ }

Write-Host ''
Write-Host '=== Definicao de PermissionRequest ==='
$Definicoes = Buscar 'struct\s+PermissionRequest\b'
if ($Definicoes.Count -eq 0) {
    Write-Host 'VEREDITO: FONTE AUSENTE'
    Write-Host 'Nenhum "struct PermissionRequest" encontrado nas raizes acima.'
    exit 1
}
$Blocos = @()
foreach ($d in $Definicoes) {
    $Bloco = LinhasDoBloco $d 120
    $Blocos += $Bloco
    $Bloco | ForEach-Object { Write-Host $_.Rotulo }
}

Write-Host ''
Write-Host '=== Impl de PermissionRequest (metodos e traits) ==='
$Impls = Buscar 'impl(\s+\w+)?\s+for\s+PermissionRequest\b|impl\s+PermissionRequest\b'
foreach ($i in $Impls) {
    $Bloco = LinhasDoBloco $i 160
    $Blocos += $Bloco
    $Bloco | ForEach-Object { Write-Host $_.Rotulo }
}
if ($Impls.Count -eq 0) { Write-Host '(nenhum impl encontrado)' }

Write-Host ''
Write-Host '=== Onde o motor constroi PermissionRequest ==='
$Construcoes = Buscar 'PermissionRequest\s*\{' |
    Where-Object { $_.Line -notmatch 'struct\s+PermissionRequest|impl\s+PermissionRequest' }
foreach ($c in $Construcoes) {
    Write-Host ('{0}:{1}: {2}' -f $c.Path, $c.LineNumber, $c.Line.Trim())
}
if ($Construcoes.Count -eq 0) { Write-Host '(nenhuma construcao encontrada)' }

Write-Host ''
Write-Host '=== Chamada no host (src/page.rs) ==='
$Page = Join-Path $Raiz 'src\page.rs'
if (Test-Path -LiteralPath $Page) {
    $Ancoras = @(Select-String -LiteralPath $Page -Pattern 'fn request_permission')
    foreach ($a in $Ancoras) {
        $linhas = Get-Content -LiteralPath $Page
        $fim = [math]::Min($a.LineNumber + 24, $linhas.Count)
        for ($i = $a.LineNumber - 1; $i -lt $fim; $i++) {
            Write-Host ('{0}:{1}: {2}' -f $Page, ($i + 1), $linhas[$i])
        }
    }
}

Write-Host ''
Write-Host '=== Veredito mecanico ==='
# O casamento e largo de proposito (requesting_origin nao tem fronteira de
# palavra antes de origin): um falso EXPOE sai com a evidencia impressa,
# um falso NAO EXPOE esconderia a exposicao.
$Membros = $Blocos | Where-Object { $_.Texto -match '(?i)(origin|url)' }
if ($Membros.Count -gt 0) {
    Write-Host 'VEREDITO: EXPOE'
    Write-Host 'Linha do struct ou de um impl que menciona origem/URL:'
    $Membros | ForEach-Object { Write-Host $_.Rotulo }
    Write-Host 'Confira se o membro realmente identifica O REQUERENTE (o quadro que pediu), e nao a origem do topo ja usada pelo host. Cole esta saida inteira na thread.'
    exit 0
}
Write-Host 'VEREDITO: NAO EXPOE'
Write-Host ('O struct PermissionRequest da 0.9.0 (e seus impls) nao declara membro de origem/URL. Evidencia: struct em {0}.' -f ($Definicoes[0].Path))
Write-Host 'Cole esta saida inteira na thread: GUIA.md/SECURITY.md registram que "frame embutido herda a decisao da origem do topo".'
exit 0
