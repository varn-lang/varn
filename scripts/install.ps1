param (
    [string]$Dest
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot

if (-not $Dest) {
    $vnHome = if ($env:VN_HOME) { $env:VN_HOME } else { Join-Path $HOME ".vn" }
    $Dest = Join-Path $vnHome "bin"
}
New-Item -ItemType Directory -Force $Dest | Out-Null
$runtimes = @("vn-aot-min", "vn-aot-net", "vn-aot-full")

Push-Location $repoRoot
try {
    & cargo build --release -p vn-cli -p vn-shadow
    if ($LASTEXITCODE -ne 0) { throw "cargo build falló (exit $LASTEXITCODE)" }
    foreach ($runtime in $runtimes) {
        & cargo build --release -p $runtime
        if ($LASTEXITCODE -ne 0) { throw "cargo build de $runtime falló (exit $LASTEXITCODE)" }
    }
} finally {
    Pop-Location
}

$stamp = Get-Date -Format "yyyyMMddHHmmssfff"
foreach ($bin in @("vn.exe", "vn-shadow.exe") + @($runtimes | ForEach-Object { "$_.exe" })) {
    $installed = Join-Path $Dest $bin
    Get-ChildItem -Path $Dest -Filter "$bin.old-*" -ErrorAction SilentlyContinue |
        ForEach-Object { Remove-Item -Force $_.FullName -ErrorAction SilentlyContinue }
    if (Test-Path $installed) {
        Rename-Item -Path $installed -NewName "$bin.old-$stamp"
    }
    $built = Join-Path $repoRoot "target\release\$bin"
    if ($bin -eq "vn.exe") {
        & $built --std (Join-Path $repoRoot "std") seal --out $installed
        if ($LASTEXITCODE -ne 0) { throw "vn seal falló (exit $LASTEXITCODE)" }
    } else {
        Copy-Item -Path $built -Destination $installed
    }
    Write-Host "instalado: $installed" -ForegroundColor Green
}
