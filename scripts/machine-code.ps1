<#
.SYNOPSIS
  Fails when a type lowers to more machine code than it needs.

.DESCRIPTION
  Compiles tests/machine/types.vn, one function per type, and reads the code
  that `vn inspect machine` prints. tests/machine/types.expect lists for each
  function the calls it may contain, whether it may set up a frame, and its
  instruction ceiling. The ceiling only holds on x86-64. Outside Windows a call
  passes values in other registers, so a row may add `sysv=N`, the ceiling with
  that convention; without it `max` holds for both. No function may compare a
  register with itself.
  Called by scripts/verify.ps1; can also be run by hand.

.PARAMETER VnBin
  Path to the vn executable (default: target/release/vn).

.PARAMETER Update
  Lowers the limits of types.expect to the code of this build and adds the new
  functions. It never raises a limit: that takes an edit by hand. It writes the
  ceiling of the convention it runs on and keeps the other one.
#>
[CmdletBinding()]
param(
    [string]$VnBin,
    [switch]$Update
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $VnBin) {
    $exe = if ($IsWindows) { 'vn.exe' } else { 'vn' }
    $VnBin = Join-Path $root "target/release/$exe"
}
$table = Join-Path $root 'tests/machine/types.expect'

Push-Location $root
try {
    $env:NO_COLOR = '1'
    $listing = & $VnBin inspect machine tests/machine/types.vn 2>&1
    if ($LASTEXITCODE -ne 0) { throw "vn inspect machine fallo: $($listing | Select-Object -First 5)" }
}
finally {
    Pop-Location
}

$x64 = "$($listing[0])".Contains('x86-64')
$found = [ordered]@{}
$current = $null
foreach ($line in $listing) {
    $text = "$line"
    if ($text -match '^fn (\S+) \[(.+)\]') {
        $current = $null
        if ($Matches[1] -eq '<module>') { continue }
        $current = [pscustomobject]@{
            Name = $Matches[1]; Native = $Matches[2].StartsWith('native')
            Frame = $Matches[2].Contains('frame aware'); Calls = -1; Size = -1; Repeated = $null
        }
        $found[$current.Name] = $current
    }
    elseif ($null -eq $current) { continue }
    elseif ($text -match '; size: \d+ bytes, (\d+) instructions, (\d+) calls') {
        $current.Size = [int]$Matches[1]
        $current.Calls = [int]$Matches[2]
    }
    elseif ($text -match '\bcmp (\w+),\s*\1\s*$') { $current.Repeated = $text.Trim() }
}

$sysv = -not $IsWindows
$rowPattern = '^(\S+) calls=(\d+) frame=(yes|no) max=(\d+)(?: sysv=(\d+))?$'

if ($Update) {
    $written = @{}
    foreach ($row in Get-Content $table) {
        if ($row -match $rowPattern) { $written[$Matches[1]] = @([int]$Matches[2], ($Matches[3] -eq 'yes'), [int]$Matches[4], [int]$Matches[5]) }
    }
    $rows = $found.Values | ForEach-Object {
        $calls = $_.Calls; $frame = $_.Frame; $size = $_.Size; $sysvSize = 0
        if ($written.ContainsKey($_.Name)) {
            $calls = [Math]::Min($calls, $written[$_.Name][0])
            $frame = $frame -and $written[$_.Name][1]
            $max = $written[$_.Name][2]; $sysvSize = $written[$_.Name][3]
            if ($sysv) {
                $sysvSize = [Math]::Min($size, $(if ($sysvSize) { $sysvSize } else { $max }))
                $size = $max
            }
            else { $size = [Math]::Min($size, $max) }
        }
        $row = "$($_.Name) calls=$calls frame=$(if ($frame) { 'yes' } else { 'no' }) max=$size"
        if ($sysvSize -and $sysvSize -ne $size) { "$row sysv=$sysvSize" } else { $row }
    }
    [System.IO.File]::WriteAllText($table, ($rows -join "`n") + "`n")
    Write-Host "Codigo maquina: $($rows.Count) funciones escritas en tests/machine/types.expect."
    exit 0
}

$problems = [System.Collections.Generic.List[string]]::new()
$expected = @{}
foreach ($row in Get-Content $table) {
    if ($row -notmatch $rowPattern) { $problems.Add("fila invalida: $row"); continue }
    $name = $Matches[1]; $calls = [int]$Matches[2]; $frame = $Matches[3] -eq 'yes'; $max = [int]$Matches[4]
    if ($sysv -and $Matches[5]) { $max = [int]$Matches[5] }
    $expected[$name] = $true
    $have = $found[$name]
    if ($null -eq $have) { $problems.Add("${name}: no aparece en el listado"); continue }
    if (-not $have.Native) { $problems.Add("${name}: la ejecuta el interprete"); continue }
    if ($have.Size -lt 0) { $problems.Add("${name}: el listado no dice su tamano"); continue }
    if ($have.Calls -gt $calls) { $problems.Add("${name}: $($have.Calls) llamadas, se admiten $calls") }
    if ($have.Frame -and -not $frame) { $problems.Add("${name}: prepara un marco que no necesita") }
    if ($x64 -and $have.Size -gt $max) { $problems.Add("${name}: $($have.Size) instrucciones, se admiten $max") }
    if ($have.Repeated) { $problems.Add("${name}: compara un registro consigo mismo: $($have.Repeated)") }
}
foreach ($name in $found.Keys) {
    if (-not $expected.ContainsKey($name)) { $problems.Add("${name}: falta en tests/machine/types.expect") }
}

Write-Host "Codigo maquina: $($found.Count) funciones revisadas."
if ($problems.Count -gt 0) {
    Write-Host "Hay codigo maquina de mas:" -ForegroundColor Red
    $problems | ForEach-Object { Write-Host "  $_" -ForegroundColor Red }
    exit 1
}
exit 0
