param(
    [string]$Vn = (Join-Path $PSScriptRoot '..\target\quick\vn.exe'),
    [int]$Stress = 256,
    [int]$TimeoutSec = 1500
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$vn = if ([IO.Path]::IsPathRooted($Vn)) { (Resolve-Path $Vn).Path } else { (Resolve-Path (Join-Path $repo $Vn)).Path }

function Invoke-Mode($arguments, $variables) {
    # Start-Process with file redirection instead of an in-memory pipe: test
    # helpers (tcp_echo_server & co) inherit stdio and can outlive the runner,
    # which would block pipe EOF forever. Waiting on process exit plus a hard
    # timeout with tree kill fails loud instead of hanging silently.
    $saved = @{}
    foreach ($key in $variables.Keys) {
        $saved[$key] = [Environment]::GetEnvironmentVariable($key)
        Set-Item -Path "Env:$key" -Value $variables[$key]
    }
    $out = [IO.Path]::GetTempFileName()
    $err = "$out.err"
    try {
        $proc = Start-Process -FilePath $vn -ArgumentList $arguments -RedirectStandardOutput $out -RedirectStandardError $err -NoNewWindow -PassThru
        if (-not $proc.WaitForExit($TimeoutSec * 1000)) {
            try { & taskkill /PID $proc.Id /T /F 2>$null | Out-Null } catch {}
            return [pscustomobject]@{ Lines = @(); Code = -1; TimedOut = $true }
        }
        $lines = @(
            Get-Content -LiteralPath $out -ErrorAction SilentlyContinue | ForEach-Object { "$_" }
            Get-Content -LiteralPath $err -ErrorAction SilentlyContinue | ForEach-Object { "$_" }
        )
        return [pscustomobject]@{ Lines = $lines; Code = $proc.ExitCode; TimedOut = $false }
    } finally {
        foreach ($key in $saved.Keys) {
            if ($null -eq $saved[$key]) {
                Remove-Item "Env:$key" -ErrorAction SilentlyContinue
            } else {
                Set-Item -Path "Env:$key" -Value $saved[$key]
            }
        }
        Remove-Item -LiteralPath $out -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $err -ErrorAction SilentlyContinue
    }
}

function Get-VerdictMap($lines) {
    $text = ($lines -join "`n") -replace "`r", "`n"
    $text = $text -replace "$([char]27)\[[0-9;]*m", ""
    $map = @{}
    $re = [regex]'(ok|FAILED)\s+(\S+?\.test\.vn)'
    foreach ($m in $re.Matches($text)) { $map[$m.Groups[2].Value] = $m.Groups[1].Value }
    return $map
}

function Test-Case($name, $arguments, $verdicts) {
    $plain = Invoke-Mode $arguments @{}
    if ($plain.TimedOut) {
        Write-Host "[FAIL] $name : plain run timed out after ${TimeoutSec}s (tree killed)" -ForegroundColor Red
        return $false
    }
    $stressVars = @{ VN_GC_STRESS = "$Stress"; VN_GC_VERIFY = '1' }
    $stress = Invoke-Mode $arguments $stressVars
    if ($stress.TimedOut) {
        Write-Host "[FAIL] $name : stress run timed out after ${TimeoutSec}s (tree killed)" -ForegroundColor Red
        return $false
    }
    $artifacts = Join-Path ([IO.Path]::GetTempPath()) ("gc-diff-" + $name.Replace(' ', '_'))
    New-Item -ItemType Directory -Force -Path $artifacts | Out-Null
    Set-Content -LiteralPath (Join-Path $artifacts "plain.txt") -Value @($plain.Lines -join "`n")
    Set-Content -LiteralPath (Join-Path $artifacts "stress.txt") -Value @($stress.Lines -join "`n")
    if ($plain.Code -ne $stress.Code) {
        Write-Host "[FAIL] $name : exit codes differ ($($plain.Code) vs $($stress.Code)); artifacts: $artifacts" -ForegroundColor Red
        return $false
    }
    if (-not $verdicts) {
        $left = @($plain.Lines)
        $right = @($stress.Lines)
        $diff = Compare-Object $left $right -SyncWindow 0
        if ($null -ne $diff) {
            Write-Host "[FAIL] $name : $($diff.Count) diverging line(s); artifacts: $artifacts" -ForegroundColor Red
            return $false
        }
        Write-Host "[PASS] $name : $($left.Count) line(s) identical" -ForegroundColor Green
        return $true
    }
    $lmap = Get-VerdictMap $plain.Lines
    $rmap = Get-VerdictMap $stress.Lines
    $changed = @($lmap.Keys | Where-Object { $rmap.ContainsKey($_) -and $rmap[$_] -ne $lmap[$_] } | ForEach-Object { "$_ : $($lmap[$_]) -> $($rmap[$_])" })
    $onlyLeft = @($lmap.Keys | Where-Object { -not $rmap.ContainsKey($_) })
    $onlyRight = @($rmap.Keys | Where-Object { -not $lmap.ContainsKey($_) })
    if ($changed.Count -or $onlyLeft.Count -or $onlyRight.Count) {
        Write-Host "[FAIL] $name : status changes: $($changed.Count), only-plain: $($onlyLeft.Count), only-stress: $($onlyRight.Count); artifacts: $artifacts" -ForegroundColor Red
        Write-Host (($changed + ($onlyLeft | ForEach-Object { "$_ : present only in plain" }) + ($onlyRight | ForEach-Object { "$_ : present only in stress" }) | Select-Object -First 30) -join "`n")
        return $false
    }
    Write-Host "[PASS] $name : $($lmap.Count) suites identical" -ForegroundColor Green
    $true
}

$ok = $true
$ok = (Test-Case 'corpus' @('test', 'tests/*.test.vn') $true) -and $ok
$ok = (Test-Case 'object graphs' @('run', 'tests/gc/graphs.vn') $false) -and $ok
if (-not $ok) {
    Write-Host "GC differential verification failed." -ForegroundColor Red
    exit 1
}
Write-Host "GC differential verification passed." -ForegroundColor Green
