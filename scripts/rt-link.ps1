<#
.SYNOPSIS
  Fails when the vn-vm runtime stops being linkable without the interpreter,
  the natives, the UI stack or Cranelift.

.DESCRIPTION
  Builds crates/vn-vm/examples/rt_link.rs (vn-vm plus NativeDriver and an
  empty NativeProvider) in release and checks three things:
    1. the dependency tree of vn-vm holds none of the forbidden crates;
    2. the binary carries no interpreter string literal;
    3. the binary stays under the size budget.
#>
[CmdletBinding()]
param(
    [int]$BudgetBytes = 2621440
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$forbidden = @('vn-interp', 'vn-builtins', 'vn-gpu', 'vn-ui', 'cranelift-codegen', 'wgpu', 'rustls', 'rusqlite')
$interpreterMarkers = @('is not an op-id', 'BindMethod: method is not callable', 'mismatched opcode dispatcher: BytesLength')

Push-Location $root
try {
    $failures = @()

    $tree = cargo tree -p vn-vm --edges normal --prefix none 2>&1 | Out-String
    foreach ($crate in $forbidden) {
        if ($tree -match "(?m)^$([regex]::Escape($crate)) v") {
            $failures += "vn-vm depends on $crate"
        }
    }

    $stubForbidden = @('vn-pipeline', 'vn-checker', 'vn-compiler', 'vn-emit', 'vn-interp', 'vn-tier', 'vn-jit', 'cranelift-codegen', 'vn-gpu', 'vn-ui', 'wgpu', 'rusqlite', 'rustls')
    $stubTree = cargo tree -p vn-aot-min --edges normal --prefix none 2>&1 | Out-String
    foreach ($crate in $stubForbidden) {
        if ($stubTree -match "(?m)^$([regex]::Escape($crate)) v") {
            $failures += "vn-aot-min depends on $crate"
        }
    }

    cargo build --release --example rt_link -p vn-vm 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'cargo build of rt_link failed' }
    $exe = Join-Path $root 'target/release/examples/rt_link.exe'
    if (-not (Test-Path $exe)) { $exe = Join-Path $root 'target/release/examples/rt_link' }

    $run = & $exe 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) { $failures += "rt_link exited with $LASTEXITCODE" }

    $bytes = [System.IO.File]::ReadAllBytes($exe)
    $text = [System.Text.Encoding]::Latin1.GetString($bytes)
    foreach ($marker in $interpreterMarkers) {
        if ($text.Contains($marker)) { $failures += "binary carries interpreter text: '$marker'" }
    }
    if ($bytes.Length -gt $BudgetBytes) {
        $failures += "binary is $($bytes.Length) bytes, budget is $BudgetBytes"
    }

    if ($failures.Count -gt 0) {
        Write-Host 'rt-link: FAILED'
        $failures | ForEach-Object { Write-Host "  $_" }
        exit 1
    }
    Write-Host "rt-link: ok ($($bytes.Length) bytes, budget $BudgetBytes)"
}
finally {
    Pop-Location
}
