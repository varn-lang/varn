<#
.SYNOPSIS
  Compara la salida de `vn run` con la del ejecutable AOT de cada ejemplo.

.DESCRIPTION
  Para cada archivo de tests/examples construye un ejecutable con
  `vn build --format program` con todos los permisos, lo ejecuta y compara su
  salida y su codigo de salida con los de `vn run -A`. Los ejemplos listados
  en aot-compare.allow se saltan porque su salida depende del instante, del
  proceso o de la red.

.PARAMETER VnBin
  Ruta de vn (por defecto target/release/vn). Los runtimes vn-aot-* deben
  estar junto a el.

.PARAMETER Filter
  Patron de nombre de archivo (por defecto *.vn).
#>
[CmdletBinding()]
param(
    [string]$VnBin,
    [string]$Filter = '*.vn'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $VnBin) {
    $exe = if ($IsWindows -or $env:OS -eq 'Windows_NT') { 'vn.exe' } else { 'vn' }
    $VnBin = Join-Path $root "target/release/$exe"
}
$skipped = @(
    Get-Content (Join-Path $PSScriptRoot 'aot-compare.allow') |
        Where-Object { $_ -and -not $_.StartsWith('#') }
)
$work = Join-Path ([System.IO.Path]::GetTempPath()) "vn-aot-compare-$PID"
New-Item -ItemType Directory -Force $work | Out-Null

function Invoke-Captured([string]$File, [string[]]$Arguments) {
    $psi = [System.Diagnostics.ProcessStartInfo]::new($File)
    foreach ($a in $Arguments) { $psi.ArgumentList.Add($a) }
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardInput = $true
    $psi.UseShellExecute = $false
    $psi.WorkingDirectory = $root
    $process = [System.Diagnostics.Process]::Start($psi)
    $process.StandardInput.Close()
    $out = $process.StandardOutput.ReadToEndAsync()
    $err = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit(60000)) {
        $process.Kill($true)
        return @{ Code = -1; Text = 'timeout' }
    }
    return @{ Code = $process.ExitCode; Text = ($out.Result + $err.Result) }
}

Push-Location $root
$failures = @()
$compared = 0
try {
    foreach ($file in Get-ChildItem (Join-Path $root 'tests/examples') -Filter $Filter -File | Sort-Object Name) {
        if ($skipped -contains $file.Name) {
            Write-Host "  skip $($file.Name)"
            continue
        }
        $built = Join-Path $work ($file.BaseName + $(if ($IsWindows -or $env:OS -eq 'Windows_NT') { '.exe' } else { '' }))
        $build = Invoke-Captured $VnBin @('build', $file.FullName, '--format', 'program', '-A', '-o', $built)
        if ($build.Code -ne 0) {
            $failures += "$($file.Name): build failed: $($build.Text.Trim().Split("`n")[0])"
            continue
        }
        $expected = Invoke-Captured $VnBin @('run', '-A', $file.FullName)
        $actual = Invoke-Captured $built @()
        $compared++
        if ($expected.Code -ne $actual.Code -or $expected.Text -ne $actual.Text) {
            $failures += "$($file.Name): run exit $($expected.Code), exe exit $($actual.Code), output differs"
        }
        else {
            Write-Host "  ok   $($file.Name)"
        }
    }
}
finally {
    Pop-Location
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

if ($failures.Count -gt 0) {
    Write-Host "aot-compare: FAILED ($($failures.Count) of $compared)"
    $failures | ForEach-Object { Write-Host "  $_" }
    exit 1
}
Write-Host "aot-compare: ok ($compared examples)"
