<#
.SYNOPSIS
    Puerta de ejemplos: todo .vn de tests/examples, examples y tests/planned compila.

.DESCRIPTION
    Ejecuta `vn check` sobre cada archivo .vn de los tres directorios. Los
    fixtures intencionalmente rotos viven fuera de ellos (tests/errors,
    tests/helpers/broken-escape.vn) y no se tocan. Sale con 1 si algun
    ejemplo no compila.
#>
param (
    [Parameter(Mandatory = $true)][string]$VnBin
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $RootDir

$files = @("tests/examples", "examples", "tests/planned") |
    Where-Object { Test-Path $_ } |
    ForEach-Object { Get-ChildItem -Path $_ -Filter *.vn -Recurse -File } |
    Sort-Object FullName

Write-Host "Ejemplos: $($files.Count) archivos"
$failures = @()
foreach ($file in $files) {
    $relative = [System.IO.Path]::GetRelativePath($RootDir, $file.FullName).Replace('\', '/')
    $out = & $VnBin check $relative 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) {
        $failures += $relative
        Write-Host "FAIL $relative" -ForegroundColor Red
        Write-Host $out
    }
}
if ($failures.Count -gt 0) {
    Write-Host "$($failures.Count) ejemplo(s) no compilan." -ForegroundColor Red
    exit 1
}
Write-Host "Todos los ejemplos compilan."
exit 0
