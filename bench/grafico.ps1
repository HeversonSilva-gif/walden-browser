#Requires -Version 5.1
# Optional, static companion to the interactive report. No browser or network.
param(
    [Parameter(Mandatory)][string]$Pasta,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Versao
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$pt = [Globalization.CultureInfo]::GetCultureInfo('pt-BR')
$dir = (Resolve-Path -LiteralPath $Pasta).Path
$memory = Import-Csv -LiteralPath "$dir\resumo.csv" -Encoding UTF8 -Delimiter ';'
$startup = Import-Csv -LiteralPath "$dir\resumo-abertura.csv" -Encoding UTF8 -Delimiter ';'
$names = @('Walden', 'Zen', 'Firefox', 'Brave', 'Chrome')

function Get-WaldenMedian($Data, [string]$Name, [string]$Metric) {
    $row = @($Data | Where-Object { $_.Navegador -ceq $Name -and $_.'Cenário' -ceq '1 aba' })
    if ($row.Count -ne 1) { throw "Esperava uma única linha de uma aba para $Name." }
    $value = [double]::Parse($row[0].$Metric, [Globalization.NumberStyles]::Float, $pt)
    if (-not ($value -gt 0) -or [double]::IsInfinity($value)) { throw "Valor incorreto em $Metric." }
    return $value
}

$rows = foreach ($name in $names) {
    [pscustomobject]@{
        Name = $name
        Load = Get-WaldenMedian $startup $name 'Até carregar (ms)'
        Ram = Get-WaldenMedian $memory $name 'RAM privada (MiB)'
        Task = Get-WaldenMedian $startup $name 'JS e layout (ms)'
    }
}
$columns = @(
    @{Key='Load'; Title='Abertura'; Unit='ms'; Format='N0'},
    @{Key='Ram'; Title='RAM privada'; Unit='MiB'; Format='N1'},
    @{Key='Task'; Title='JavaScript e layout'; Unit='ms'; Format='N1'}
)
$bitmap = [Drawing.Bitmap]::new(1600, 768)
$g = [Drawing.Graphics]::FromImage($bitmap)
$g.ScaleTransform(2,2)
$g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias

function Write-WaldenLabel([string]$Text, $X, $Y, $Width, $Size, $Ink, [switch]$Right, [switch]$Bold) {
    $style = if ($Bold) { [Drawing.FontStyle]::Bold } else { [Drawing.FontStyle]::Regular }
    $font = [Drawing.Font]::new('Segoe UI', $Size, $style, [Drawing.GraphicsUnit]::Pixel)
    $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($Ink))
    $format = [Drawing.StringFormat]::new()
    try {
        $format.FormatFlags = [Drawing.StringFormatFlags]::NoWrap
        if ($Right) { $format.Alignment = [Drawing.StringAlignment]::Far }
        $bounds = [Drawing.RectangleF]::new($X, $Y, $Width, 34)
        if ($g.MeasureString($Text, $font).Width -gt $Width) { throw "Texto fora da coluna. $Text" }
        $g.DrawString($Text, $font, $brush, $bounds, $format)
    } finally { $font.Dispose(); $brush.Dispose(); $format.Dispose() }
}

function Add-WaldenBar($X, $Y, $Width, $Height, $Color) {
    $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($Color))
    try { $g.FillRectangle($brush, [Drawing.RectangleF]::new($X, $Y, $Width, $Height)) }
    finally { $brush.Dispose() }
}

try {
    $ink = '#132F41'
    $soft = '#496573'
    $blue = '#116784'
    $g.Clear([Drawing.ColorTranslator]::FromHtml('#F4F8FA'))
    Write-WaldenLabel "WALDEN    /    $Versao ALPHA" 25 17 469 11 $blue -Bold
    Write-WaldenLabel 'Windows 11   ·   x64' 502 15 269 13 $soft -Right
    Write-WaldenLabel 'Uma página local em cinco navegadores' 24 36 600 23 $ink -Bold
    Add-WaldenBar 26 79 746 1 '#C8D9E1'
    for ($i=0; $i -lt $rows.Count; $i++) {
        $y = 122 + 40*$i
        if ($i -eq 0) { Add-WaldenBar 19 $y 762 38 '#DEEEF4' }
        Write-WaldenLabel $rows[$i].Name 26 ($y+8) 110 15 $ink -Bold:($i -eq 0)
    }
    for ($i=0; $i -lt $columns.Count; $i++) {
        $col = $columns[$i]
        $key = $col.Key
        $x = 148 + 216*$i
        $max = ($rows | Measure-Object -Property $key -Maximum).Maximum
        Write-WaldenLabel $col.Title ($x-2) 94 157 14 $ink -Bold
        Write-WaldenLabel $col.Unit ($x+154) 94 40 13 $soft -Right
        for ($j=0; $j -lt $rows.Count; $j++) {
            $value = $rows[$j].$key
            $y = 122 + 40*$j
            $color = if ($j -eq 0) { $blue } else { '#7692A1' }
            Add-WaldenBar $x ($y+15) 126 9 '#D4E0E6'
            Add-WaldenBar $x ($y+15) (126*$value/$max) 9 $color
            Write-WaldenLabel ($value.ToString($col.Format,$pt)) ($x+127) ($y+8) 67 14 $ink -Right -Bold:($j -eq 0)
        }
    }
    Add-WaldenBar 26 332 746 1 '#C8D9E1'
    Write-WaldenLabel 'Medianas de cinco rodadas por cenário. Barras mais curtas indicam menos tempo ou memória.' 25 348 750 13 $soft
    $bitmap.Save("$dir\resumo.png", [Drawing.Imaging.ImageFormat]::Png)
} finally { $g.Dispose(); $bitmap.Dispose() }
