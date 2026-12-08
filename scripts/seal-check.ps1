<#
.SYNOPSIS
    Sella la biblioteca estandar en una copia de vn y comprueba el resultado.

.DESCRIPTION
    1. `vn seal` desde el arbol del repositorio, dos veces con cachés vacias: los
       dos ejecutables deben ser identicos byte a byte.
    2. El ejecutable sellado, copiado fuera del checkout y sin VN_STD, ejecuta un
       programa que importa la std y declara que la tomo de su propio sello.
#>
param(
    [Parameter(Mandatory)][string]$VnBin,
    [Parameter(Mandatory)][string]$Out
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$vn = (Resolve-Path $VnBin).Path
$sealed = [System.IO.Path]::GetFullPath($Out, $root)
New-Item -ItemType Directory -Force (Split-Path -Parent $sealed) | Out-Null
$work = Join-Path ([System.IO.Path]::GetTempPath()) ("vn-seal-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $work | Out-Null
$extension = [System.IO.Path]::GetExtension($vn)

function Stop-Check($message) {
    Write-Host $message -ForegroundColor Red
    Set-Location $root
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
    exit 1
}

Remove-Item Env:VN_STD -ErrorAction SilentlyContinue

$second = Join-Path $work "second$extension"
$env:VN_CACHE_DIR = Join-Path $work "cache-a"
& $vn seal --out $sealed
if ($LASTEXITCODE -ne 0) { Stop-Check "vn seal fallo." }
$env:VN_CACHE_DIR = Join-Path $work "cache-b"
& $vn seal --out $second
if ($LASTEXITCODE -ne 0) { Stop-Check "vn seal fallo." }
if ((Get-FileHash $sealed).Hash -ne (Get-FileHash $second).Hash) {
    Stop-Check "Dos sellados del mismo arbol difieren: la imagen de la std no es determinista."
}

$probe = Join-Path $work "vn$extension"
Copy-Item $sealed $probe
Set-Content (Join-Path $work "probe.vn") 'import { floor } from "std:math"', 'print(floor(2.7))'
Set-Location $work
$env:VN_CACHE_DIR = Join-Path $work "cache-probe"
$printed = & $probe run probe.vn
if ($LASTEXITCODE -ne 0 -or "$printed" -ne "2.0") { Stop-Check "El binario sellado no ejecuta fuera del checkout: '$printed'." }
$doctor = (& $probe doctor) -join "`n"
if ($doctor -notmatch "sealed into this binary") { Stop-Check "El binario sellado no usa su propia std:`n$doctor" }

Set-Location $root
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
Write-Host "Sello determinista y autonomo: $sealed"
