<#
.SYNOPSIS
  Fails when the amount of dynamic typing reaching the backend changes.

.DESCRIPTION
  Runs `vn inspect phases -p tir:check` over the integration suite and std and
  compares, per file and reason, the dynamic nodes and by-name resolutions with
  dyn-ratchet.allow. The comparison is exact: a rise is a regression and a drop
  has to be recorded with -Update so it cannot be lost.
  Called by scripts/verify.ps1; can also be run by hand.

.PARAMETER VnBin
  Path to the vn executable (default: target/release/vn).

.PARAMETER Update
  Rewrites dyn-ratchet.allow with the current counts.
#>
[CmdletBinding()]
param(
    [string]$VnBin,
    [switch]$Update
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $VnBin) {
    $exe = if ($IsWindows -or $env:OS -eq 'Windows_NT') { 'vn.exe' } else { 'vn' }
    $VnBin = Join-Path $root "target/release/$exe"
}
$VnBin = (Resolve-Path $VnBin).Path
$allow = Join-Path $PSScriptRoot 'dyn-ratchet.allow'

$files = @(
    Get-ChildItem -Path (Join-Path $root 'tests') -Filter '*.test.vn' -File
    Get-ChildItem -Path (Join-Path $root 'std') -Filter '*.vn' -File -Recurse
)

$previousEncoding = [Console]::OutputEncoding
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Push-Location $root
try {
    $results = $files | ForEach-Object -ThrottleLimit 8 -Parallel {
        $env:NO_COLOR = '1'
        $relative = [IO.Path]::GetRelativePath($using:root, $_.FullName).Replace('\', '/')
        $output = & $using:VnBin inspect phases -p tir:check $_.FullName 2>&1 | Out-String
        $output = $output -replace '\x1b\[[0-9;]*m', ''
        $measured = $false
        $rows = foreach ($line in ($output -split "`r?`n")) {
            if ($line -match '^\s*nodes \d+\s+static \d+\s+by name \d+') { $measured = $true }
            elseif ($line -match '^\s*(?<reason>.+?)\s+dynamic\s+(?<dynamic>\d+)\s+by name\s+(?<named>\d+)\s+slots\s+(?<slots>\d+)') {
                "$relative|$($Matches.reason)|$($Matches.dynamic)|$($Matches.named)|$($Matches.slots)"
            }
        }
        [pscustomobject]@{ File = $relative; Measured = $measured; Rows = @($rows) }
    }
}
finally {
    Pop-Location
    [Console]::OutputEncoding = $previousEncoding
}

$unmeasured = @($results | Where-Object { -not $_.Measured })
if ($unmeasured.Count -gt 0) {
    Write-Host "tir:check no midio $($unmeasured.Count) archivo(s):" -ForegroundColor Red
    $unmeasured | Select-Object -First 20 | ForEach-Object { Write-Host "  $($_.File)" -ForegroundColor Red }
    exit 1
}

$current = [string[]]@($results | ForEach-Object { $_.Rows })
[Array]::Sort($current, [StringComparer]::Ordinal)

$totals = [ordered]@{}
foreach ($row in $current) {
    $parts = $row.Split('|')
    if (-not $totals.Contains($parts[1])) { $totals[$parts[1]] = @(0, 0, 0) }
    $totals[$parts[1]][0] += [int]$parts[2]
    $totals[$parts[1]][1] += [int]$parts[3]
    $totals[$parts[1]][2] += [int]$parts[4]
}
Write-Host "Tipado dinamico en el TIR: $($files.Count) archivos."
$totals.GetEnumerator() | Sort-Object { $_.Value[0] } -Descending | ForEach-Object {
    Write-Host ("  {0,-18} dinamico {1,6}   por nombre {2,5}   declaraciones {3,5}" -f $_.Key, $_.Value[0], $_.Value[1], $_.Value[2])
}

if ($Update) {
    $header = '# archivo|razon|nodos dinamicos|por nombre|declaraciones dinamicas   (scripts/dyn-ratchet.ps1 -Update)'
    [System.IO.File]::WriteAllText($allow, ((@($header) + $current) -join "`n") + "`n")
    Write-Host "Linea base actualizada."
    exit 0
}

$expected = [string[]]@(Get-Content $allow | Where-Object { $_ -and -not $_.StartsWith('#') })
$changes = @(Compare-Object -ReferenceObject $expected -DifferenceObject $current -CaseSensitive)
if ($changes.Count -gt 0) {
    Write-Host "El tipado dinamico cambio respecto a la linea base ('<=' antes, '=>' ahora):" -ForegroundColor Red
    $changes | Sort-Object InputObject | Select-Object -First 40 | ForEach-Object {
        Write-Host "  $($_.SideIndicator) $($_.InputObject)" -ForegroundColor Red
    }
    Write-Host "Si el cambio es una mejora buscada, registrala con -Update." -ForegroundColor Red
    exit 1
}
exit 0
