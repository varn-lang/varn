param(
    [string]$Target = ''
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $Target) {
    $Target = ((rustc -vV) -match '^host: ')[0] -replace '^host: ', ''
}
$suffix = if ($Target -like '*windows*') { '.exe' } else { '' }

$tool = if ($IsWindows) { 'llvm-profdata.exe' } else { 'llvm-profdata' }
$hostTriple = ((rustc -vV) -match '^host: ')[0] -replace '^host: ', ''
$profdata = Join-Path (rustc --print sysroot) 'lib' 'rustlib' $hostTriple 'bin' $tool
if (-not (Test-Path $profdata)) {
    throw "Falta llvm-profdata: rustup component add llvm-tools"
}

$work = Join-Path $root 'target' 'pgo'
$raw = Join-Path $work 'raw'
$merged = Join-Path $work 'merged.profdata'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force -Path $raw | Out-Null

$baseFlags = @()
if ($env:RUSTFLAGS) { $baseFlags = @($env:RUSTFLAGS -split ' ' | Where-Object { $_ }) }
if ($Target -like 'aarch64*') { $baseFlags += '-Cforce-frame-pointers=yes' }

function Invoke-Build([string[]]$Flags, [string]$TargetDir) {
    $env:CARGO_ENCODED_RUSTFLAGS = ($baseFlags + $Flags) -join [char]0x1f
    try {
        cargo build --profile dist --bin vn --target $Target --target-dir $TargetDir
        if ($LASTEXITCODE -ne 0) { throw "cargo build falló con $Flags" }
    } finally {
        Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
    }
}

$instrumentedDir = Join-Path $work 'instrumented'
Invoke-Build @("-Cprofile-generate=$raw") $instrumentedDir

$previousJitCache = $env:VN_JIT_CACHE
$previousCacheDir = $env:VN_CACHE_DIR
$env:VN_JIT_CACHE = 'off'
$env:VN_CACHE_DIR = Join-Path $work 'cache'
try {
    & (Join-Path $instrumentedDir $Target 'dist' "vn$suffix") test 'tests/*.test.vn'
    if ($LASTEXITCODE -ne 0) { throw 'La suite de entrenamiento falló' }
} finally {
    $env:VN_JIT_CACHE = $previousJitCache
    $env:VN_CACHE_DIR = $previousCacheDir
}

& $profdata merge -o $merged $raw
if ($LASTEXITCODE -ne 0) { throw 'llvm-profdata merge falló' }

Invoke-Build @("-Cprofile-use=$merged") (Join-Path $root 'target')
