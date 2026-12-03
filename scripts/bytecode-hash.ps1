<#
.SYNOPSIS
    Hashea el bytecode de `vn inspect phases -p bytecode` para tests/ y examples/ y lo compara con una base.

.DESCRIPTION
    Ley 4: mismo input, mismo bytecode. -Record guarda la base en target/tmp/baseline/bytecode.tsv;
    -Compare regenera los hashes y reporta IDENTICAL o cada diferencia. Un archivo que no compila
    se registra como ERROR:<hash de su salida de diagnóstico>, de modo que un cambio de render también
    se detecta.

.PARAMETER Record
    Guarda la base.

.PARAMETER Compare
    Compara contra la base.

.PARAMETER Profile
    Perfil del binario vn (por defecto quick).

.PARAMETER Binary
    Ruta de un binario vn concreto; reemplaza al del perfil. Sirve para registrar la base con el
    binario del commit base.
#>

param (
    [switch]$Record,
    [switch]$Compare,
    [string]$Profile = "quick",
    [string]$Binary = ""
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $RootDir

if ($Record -eq $Compare) {
    Write-Host "usage: bytecode-hash.ps1 -Record | -Compare"
    exit 2
}

$vn = if ($Binary) { (Resolve-Path $Binary).Path } else { Join-Path $RootDir "target\$Profile\vn.exe" }
if (-not (Test-Path $vn)) { $vn = Join-Path $RootDir "target\$Profile\vn" }

$env:NO_COLOR = "1"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$baseDir = Join-Path $RootDir "target\tmp\baseline"
$baseFile = Join-Path $baseDir "bytecode.tsv"
New-Item -ItemType Directory -Force $baseDir | Out-Null

$files = @(Get-ChildItem tests, examples -Recurse -Filter *.vn -File |
    ForEach-Object { $_.FullName.Substring($RootDir.Length + 1).Replace('\', '/') } |
    Sort-Object)

$lines = $files | ForEach-Object -ThrottleLimit 8 -Parallel {
    $rel = $_
    $text = & $using:vn inspect phases $rel -p bytecode 2>&1 | Out-String
    $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($text)))
    if ($LASTEXITCODE -eq 0) { "$rel`t$hash" } else { "$rel`tERROR:$hash" }
} | Sort-Object

if ($Record) {
    $lines | Set-Content $baseFile -Encoding utf8
    $errors = @($lines | Where-Object { $_ -like "*`tERROR:*" }).Count
    Write-Host "RECORDED $($lines.Count) files ($errors ERROR) -> $baseFile"
    exit 0
}

if (-not (Test-Path $baseFile)) {
    Write-Host "no baseline: run -Record first"
    exit 2
}

$base = @(Get-Content $baseFile)
$diff = Compare-Object $base $lines
if (-not $diff) {
    Write-Host "IDENTICAL ($($lines.Count) files)"
    exit 0
}
$diff | ForEach-Object { Write-Host "$($_.SideIndicator) $($_.InputObject)" }
Write-Host "DIFFERENT"
exit 1
