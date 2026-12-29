<#
.SYNOPSIS
    Script de pre-verificación local de Varn para validar cambios antes de commit/push.

.DESCRIPTION
    Cada modo es un plan sobre el mismo catálogo de pasos: formateo (cargo fmt),
    clippy, auditoría de tamaño, compilación de `vn`, sellado de la std, corpus de
    errores, ejemplos, lint y formato del código Varn, bails del JIT, trinquete
    del tipado dinámico, capas del
    workspace, runtime enlazable sin intérprete, suite de integración
    (`vn test "tests/*.test.vn"` por cuadrantes) y benchmark. El plan se imprime
    al inicio (qué corre, qué se omite y por qué) y al final un resumen con el
    tiempo de cada paso.

    Cuadrantes de la suite: Q1 árbol std/ + JIT, Q2 árbol sin JIT, QY JIT síncrono, QT todo
    optimizado desde la primera llamada, QS binario
    sellado, GC estrés 256 + verificador y Q5 caché JIT tibia de Q1 verificada
    byte a byte (VN_JIT_CACHE=verify). Cuando corre más de uno, Q1, Q2, QY, QT, QS y GC
    van en paralelo, cada uno con su propio
    VN_HOME/VN_CACHE_DIR y una parte de los cores, y Q5 después sobre la caché
    de Q1.

    Cada proceso externo corre en su propio job object de Windows con un límite
    de tiempo por paso (la suite: 5 min por cuadrante con quick, 10 con release;
    el doble para GC). Al terminar, agotar el tiempo o abortar verify se cierra
    el job y con él cualquier proceso que haya quedado vivo. Un paso solo
    imprime su salida en vivo; los cuadrantes en paralelo imprimen fallos al
    momento y su avance cada 20 s, con el log completo en el directorio que
    indica el resumen.

.PARAMETER Affected
    Modo de cada día: deriva de git los archivos y crates tocados, cierra el
    conjunto con el grafo real de dependencias (`cargo metadata`) y corre solo
    los pasos a los que alcanza el cambio, con el perfil `quick`.

.PARAMETER Since
    Con -Affected: referencia contra la que se mide el cambio. `<ref>` compara
    el árbol de trabajo (incluidos archivos sin seguimiento) con <ref>; `a..b`
    compara solo ese rango de commits. Por defecto, la base común con
    origin/main: los commits sin empujar más lo que no está commiteado.

.PARAMETER Plan
    Imprime el plan del modo elegido y termina sin ejecutar nada.

.PARAMETER Fast
    Puerta previa al push: corre solo el camino que se distribuye (el binario
    sellado) y omite el benchmark. La matriz completa la corre el CI en cada
    push; sin banderas se corre aquí completa.

.PARAMETER SkipLint
    Omite cargo fmt y cargo clippy.

.PARAMETER CleanCache
    Limpia la caché de Varn (`vn cache clean`) antes de cada cuadrante en serie.
    En la matriz en paralelo las cachés ya son directorios frescos por trabajo;
    Q5 nunca se limpia porque debe reutilizar la caché tibia de Q1.

.PARAMETER Quick
    Ciclo de iteración: perfil `quick`, sin lint ni benchmark, y solo Q1.

.PARAMETER Min
    Como -Quick y además sin auditoría de tamaño. El corpus tests/errors sí
    corre: es estático y barato.

.PARAMETER Jobs
    Máximo de cuadrantes en paralelo. 0 = automático: el número de cuadrantes,
    acotado por los cores y por la memoria (8 GB por cuadrante: la suite llega a
    ~7 GB de pico por recursion-through-callbacks y bytes-and-string-limits).

.PARAMETER NoParallel
    Fuerza los cuadrantes en serie. Útil para depurar un cuadrante o en
    máquinas con poca RAM.

.EXAMPLE
    .\scripts\verify.ps1 -Affected
    .\scripts\verify.ps1 -Affected -Since HEAD~3 -Plan
    .\scripts\verify.ps1 -Affected -Since 'abc123~1..abc123'
    .\scripts\verify.ps1 -Quick
    .\scripts\verify.ps1 -Fast
    .\scripts\verify.ps1
#>

param (
    [switch]$Affected,
    [string]$Since,
    [switch]$Plan,
    [switch]$Fast,
    [switch]$SkipLint,
    [switch]$CleanCache,
    [switch]$Quick,
    [switch]$Min,
    [int]$Jobs = 0,
    [switch]$NoParallel
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = Split-Path -Parent $ScriptDir
Set-Location $RootDir

if ($Affected -and ($Fast -or $Quick -or $Min)) {
    throw "-Affected no se combina con -Fast, -Quick ni -Min: cada modo fija su propio plan."
}
if ($Since -and -not $Affected) {
    throw "-Since solo se usa con -Affected."
}
if ($Min) { $Quick = $true }
if ($Quick) {
    $SkipLint = $true
    $Fast = $true
}
$Mode = if ($Affected) { "Affected" } elseif ($Min) { "Min" } elseif ($Quick) { "Quick" } elseif ($Fast) { "Fast" } else { "Full" }
$BuildProfile = if ($Quick -or $Affected) { "quick" } else { "release" }

if (-not $env:RUSTC_WRAPPER) {
    if (Get-Command sccache -ErrorAction SilentlyContinue) {
        $env:RUSTC_WRAPPER = "sccache"
    }
}

$VnTestCmd = "test"
$VnTestPattern = Join-Path $RootDir "tests\*.test.vn"
$script:vnBin = $null
$script:sealedBin = $null
$script:failedSteps = @()
$script:stepWarned = $false
$script:stepPeak = 0
$script:subTimings = @()
$script:watchCount = 0
$script:logRoot = $null
$CpuCount = [Environment]::ProcessorCount
$PwshBin = (Get-Process -Id $PID).Path
if (-not ("VnProcessJob" -as [type])) {
    Add-Type -Path (Join-Path $ScriptDir "watched-process.cs")
}

$Timeouts = @{
    Short = 300
    Gate  = $(if ($BuildProfile -eq "quick") { 300 } else { 600 })
    Suite = $(if ($BuildProfile -eq "quick") { 300 } else { 600 })
    Cargo = 2700
}
$OkPattern = '^\s*(\e\[[\d;]*m)*ok(\e\[[\d;]*m)*\s'
$FailedPattern = '^\s*(\e\[[\d;]*m)*FAILED(\e\[[\d;]*m)*\s'
$AlertPattern = '^\s*(\e\[[\d;]*m)*FAILED|panicked|internal compiler error|memory allocation of|stack overflow|STATUS_[A-Z_]+'
$QuadrantMemoryBudget = 8GB
$QuadrantEnvKeys = @("VN_STD", "VN_NO_JIT", "VN_JIT_SYNC", "VN_JIT_TIER", "VN_JIT_TIER_STRAIGHT", "VN_JIT_CACHE", "VN_GC_STRESS", "VN_GC_VERIFY")

$Quadrants = [ordered]@{
    Q1 = @{ Name = "1: [arbol std/] + [JIT Habilitado]"; Env = @{}; TimeoutFactor = 1 }
    Q2 = @{ Name = "2: [arbol std/] + [Interprete Pure (VN_NO_JIT=1)]"; Env = @{ "VN_NO_JIT" = "1" }; TimeoutFactor = 1 }
    QY = @{ Name = "Y: [arbol std/] + [JIT sincrono (VN_JIT_SYNC=1)]"; Env = @{ "VN_JIT_SYNC" = "1" }; TimeoutFactor = 1 }
    QT = @{ Name = "T: [arbol std/] + [todo optimizado desde la primera llamada]"; Env = @{ "VN_JIT_SYNC" = "1"; "VN_JIT_TIER" = "1"; "VN_JIT_TIER_STRAIGHT" = "1" }; TimeoutFactor = 2 }
    QS = @{ Name = "S: [binario sellado] + [JIT Habilitado]"; Env = @{ "VN_STD" = "@sealed" }; TimeoutFactor = 1; Sealed = $true }
    GC = @{ Name = "GC: [estres GC 256] + [verificador de invariantes]"; Env = @{ "VN_GC_STRESS" = "256"; "VN_GC_VERIFY" = "1" }; TimeoutFactor = 2 }
    Q5 = @{ Name = "5: [cache JIT] + [VN_JIT_CACHE=verify]"; Env = @{ "VN_JIT_CACHE" = "verify" }; TimeoutFactor = 1 }
}
$FullMatrix = @("Q1", "Q2", "QY", "QT", "QS", "GC", "Q5")

$Reach = @{
    BinaryHost        = "vn-cli"
    ExecutionRoots    = @("vn-runtime")
    JitBailsRoots     = @("vn-debug")
    VnFmtRoots        = @("vn-fmt")
    RtLinkRoots       = @("vn-vm", "vn-aot-min")
    JitCrates         = @("vn-jit", "vn-jit-image", "vn-tier")
    InterpreterCrates = @("vn-interp")
    JitFiles          = '^crates/vn-vm/src/(jit/|clif_link\.rs$|exec/jit_helpers/|exec/driver/jit_)'
    StdLoaderFiles    = '^crates/(vn-modules/src/(std_root|std_image|artifact|attachment|library)\.rs|vn-cli/src/(std_source|std_stamp|commands/seal)\.rs|vn-pipeline/src/stdlib_image\.rs|vn-toolchain/)'
    GcFiles           = '^crates/vn-vm/src/(heap/|gc_|home_trace\.rs$|closure\.rs$|generator\.rs$|exec/ctx_gc\.rs$|exec/scheduler/suspend\.rs$)'
    WorkspaceFiles    = '^(Cargo\.(toml|lock)|rust-toolchain(\.toml)?|rustfmt\.toml|clippy\.toml|\.cargo/)'
}
$GateScripts = @("error-corpus.ps1", "examples-check.ps1", "jit-bails.ps1", "jit-bails.allow", "machine-code.ps1", "dyn-ratchet.ps1", "dyn-ratchet.allow", "dap-smoke.js", "layers.ps1", "layers.allow", "rt-link.ps1", "seal-check.ps1")

function Write-StepHeader($title) {
    Write-Host ""
    Write-Host ("=" * 70) -ForegroundColor Cyan
    Write-Host "  >> $title" -ForegroundColor Cyan
    Write-Host ("=" * 70) -ForegroundColor Cyan
}

function Write-Success($msg) {
    Write-Host " [PASS] $msg" -ForegroundColor Green
}

function Write-Failure($msg) {
    Write-Host " [FAIL] $msg" -ForegroundColor Red
}

function Write-WarningMsg($msg) {
    Write-Host " [WARN] $msg" -ForegroundColor Yellow
    $script:stepWarned = $true
}

function Add-Failure($name) {
    $script:failedSteps += $name
}

function Join-Short($items, $limit = 6) {
    $items = @($items)
    if ($items.Count -le $limit) { return ($items -join ", ") }
    return (($items | Select-Object -First $limit) -join ", ") + " y $($items.Count - $limit) mas"
}

function Get-WorkspaceGraph {
    $json = cargo metadata --format-version 1 --no-deps 2>$null
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata fallo." }
    $meta = ($json -join "`n") | ConvertFrom-Json
    $root = ($meta.workspace_root -replace '\\', '/').TrimEnd('/') + '/'
    $members = @{}
    foreach ($p in $meta.packages) { $members[$p.name] = $true }
    $graph = @{}
    foreach ($p in $meta.packages) {
        $dir = ((Split-Path -Parent $p.manifest_path) -replace '\\', '/') + '/'
        $local = @($p.dependencies | Where-Object { $_.path -and $members.ContainsKey($_.name) })
        $graph[$p.name] = [PSCustomObject]@{
            Name        = $p.name
            Dir         = $dir.Substring($root.Length)
            Edition     = $p.edition
            Deps        = @($local | ForEach-Object { $_.name } | Sort-Object -Unique)
            RuntimeDeps = @($local | Where-Object { $_.kind -ne "dev" } | ForEach-Object { $_.name } | Sort-Object -Unique)
        }
    }
    return $graph
}

function Get-DependencyClosure($graph, $roots) {
    $seen = @{}
    $queue = [System.Collections.Generic.Queue[string]]::new()
    foreach ($r in $roots) { if ($graph.ContainsKey($r) -and -not $seen.ContainsKey($r)) { $seen[$r] = $true; $queue.Enqueue($r) } }
    while ($queue.Count -gt 0) {
        foreach ($d in $graph[$queue.Dequeue()].RuntimeDeps) {
            if (-not $seen.ContainsKey($d)) { $seen[$d] = $true; $queue.Enqueue($d) }
        }
    }
    return @($seen.Keys | Sort-Object)
}

function Get-DependentClosure($graph, $seeds) {
    $dependents = @{}
    foreach ($c in $graph.Values) {
        foreach ($d in $c.Deps) {
            if (-not $dependents.ContainsKey($d)) { $dependents[$d] = @() }
            $dependents[$d] += $c.Name
        }
    }
    $seen = @{}
    $queue = [System.Collections.Generic.Queue[string]]::new()
    foreach ($s in $seeds) { if (-not $seen.ContainsKey($s)) { $seen[$s] = $true; $queue.Enqueue($s) } }
    while ($queue.Count -gt 0) {
        $n = $queue.Dequeue()
        if (-not $dependents.ContainsKey($n)) { continue }
        foreach ($d in $dependents[$n]) {
            if (-not $seen.ContainsKey($d)) { $seen[$d] = $true; $queue.Enqueue($d) }
        }
    }
    return @($seen.Keys | Sort-Object)
}

function Invoke-Git([string[]]$gitArgs) {
    $out = & git -c core.quotepath=off @gitArgs 2>$null
    if ($LASTEXITCODE -ne 0) { throw "git $($gitArgs -join ' ') fallo." }
    return @($out | Where-Object { $_ })
}

function Get-ChangeSet {
    if ($Since -and $Since.Contains("..")) {
        $label = "rango $Since"
        $files = Invoke-Git @("diff", "--name-only", "--no-renames", $Since)
    } else {
        $base = $Since
        if (-not $base) {
            $base = (& git merge-base HEAD origin/main 2>$null)
            if ($LASTEXITCODE -ne 0 -or -not $base) { $base = "HEAD" }
            $base = "$base".Trim()
        }
        $short = @(Invoke-Git @("rev-parse", "--short", $base))[0]
        $label = "arbol de trabajo frente a $short" + $(if ($Since) { " ($Since)" } else { " (base comun con origin/main)" })
        $files = @(Invoke-Git @("diff", "--name-only", "--no-renames", $base)) + @(Invoke-Git @("ls-files", "--others", "--exclude-standard"))
    }
    return [PSCustomObject]@{ Label = $label; Files = @($files | Sort-Object -Unique) }
}

function Get-CrateOf($graph, $file) {
    $best = $null
    foreach ($c in $graph.Values) {
        if ($file.StartsWith($c.Dir) -and (-not $best -or $c.Dir.Length -gt $best.Dir.Length)) { $best = $c }
    }
    return $best
}

function Get-ChangeFacts($graph, $files) {
    $facts = [PSCustomObject]@{
        Workspace   = $false
        Manifests   = $false
        Crates      = @()
        RustFiles   = @()
        Std         = $false
        VnSources   = $false
        TestFiles   = @()
        TestSupport = $false
        Errors      = $false
        MachineProbe = $false
        Examples    = $false
        Benches     = $false
        Scripts     = @()
        Files       = @($files)
        Ignored     = @()
    }
    $crates = @{}
    foreach ($f in $files) {
        if ($f -match '\.vn$') { $facts.VnSources = $true }
        if ($f -match $Reach.WorkspaceFiles) {
            $facts.Workspace = $true
            if ($f -match '^Cargo\.(toml|lock)$') { $facts.Manifests = $true }
            continue
        }
        if ($f.StartsWith("crates/")) {
            if ($f -match '\.md$') { $facts.Ignored += $f; continue }
            $crate = Get-CrateOf $graph $f
            if (-not $crate) { $facts.Workspace = $true; $facts.Manifests = $true; continue }
            $crates[$crate.Name] = $true
            if ($f -match '/Cargo\.toml$') { $facts.Manifests = $true }
            if ($f -match '\.rs$' -and (Test-Path -LiteralPath $f)) { $facts.RustFiles += $f }
            continue
        }
        if ($f.StartsWith("std/")) { $facts.Std = $true; continue }
        if ($f -match '^tests/[^/]+\.test\.vn$') { $facts.TestFiles += $f; continue }
        if ($f.StartsWith("tests/errors/")) { $facts.Errors = $true; continue }
        if ($f.StartsWith("tests/machine/")) { $facts.MachineProbe = $true; continue }
        if ($f -match '^(tests/examples|examples|tests/planned)/') { $facts.Examples = $true; continue }
        if ($f -match '^tests/benchmarks/vn/bench_[^/]+\.vn$') { $facts.Benches = $true; continue }
        if ($f.StartsWith("tests/benchmarks/")) { $facts.Ignored += $f; continue }
        if ($f.StartsWith("tests/")) { $facts.TestSupport = $true; continue }
        if ($f.StartsWith("scripts/")) {
            $name = $f.Substring("scripts/".Length)
            $facts.Scripts += $name
            if ($GateScripts -notcontains $name) { $facts.Ignored += $f }
            continue
        }
        $facts.Ignored += $f
    }
    $facts.Crates = if ($facts.Workspace) { @($graph.Keys | Sort-Object) } else { @($crates.Keys | Sort-Object) }
    return $facts
}

function New-PlanStep($id, $title, $run, $reason, $data = $null) {
    return [PSCustomObject]@{ Id = $id; Title = $title; Run = [bool]$run; Reason = $reason; Data = $data }
}

function Get-Titles {
    return @{
        "cargo-fmt"  = "Formateo Rust (cargo fmt --check)"
        "clippy"     = "Analisis estatico (cargo clippy -D warnings)"
        "size-audit" = "Gobernanza de tamano de archivos (Anti-God Files)"
        "build"      = "Compilacion (cargo build --profile $BuildProfile --bin vn)"
        "seal"       = "Sellado de la std en el binario (vn seal)"
        "corpus"     = "Corpus de errores (tests/errors)"
        "examples"   = "Ejemplos (vn check de tests/examples, examples y tests/planned)"
        "vn-lint"    = "Lint del codigo Varn (vn lint)"
        "vn-fmt"     = "Formato del codigo Varn (vn fmt --check)"
        "jit-bails"  = "Bails del JIT (funciones que el JIT deja al interprete)"
        "machine-code" = "Codigo maquina de cada tipo (tests/machine)"
        "dyn-ratchet" = "Tipado dinamico en el TIR (trinquete)"
        "dap"        = "Depurador (sesion DAP contra vn dap)"
        "layers"     = "Capas del workspace (dependencias entre crates)"
        "rt-link"    = "Runtime enlazable sin interprete (vn-vm + NativeDriver)"
        "tests"      = "Suite de integracion (vn test tests/*.test.vn)"
        "bench"      = "Benchmark de estabilidad (vn bench tests/benchmarks/vn/bench_fib.vn -v)"
        "readme"     = "Tabla comparativa del README (xtask compare: Varn vs Bun vs Node)"
    }
}

function Get-StaticPlan {
    $t = Get-Titles
    $lintReason = if ($Quick) { "-Quick: sin lint de Rust" } else { "-SkipLint activo" }
    $quickReason = "-Quick: se reserva para -Fast y el completo"
    $tests = if ($Quick) { @("Q1") } elseif ($Fast) { @("QS") } else { $FullMatrix }
    $testsReason = if ($Quick) {
        "solo Q1 (-Quick): correr la matriz completa antes de commitear"
    } elseif ($Fast) {
        "solo QS, el camino de produccion; Q1, Q2, QY, QT, Q5 y GC los corre el CI (sin banderas al tocar JIT, su cache o el cargador de std)"
    } else {
        "matriz completa"
    }
    return @(
        New-PlanStep "cargo-fmt" $t["cargo-fmt"] (-not $SkipLint) $(if ($SkipLint) { $lintReason } else { "todo el workspace" })
        New-PlanStep "clippy" $t["clippy"] (-not $SkipLint) $(if ($SkipLint) { $lintReason } elseif ($Mode -eq "Full") { "workspace --all-targets" } else { "default-members --bins --lib (Full: --all-targets)" })
        New-PlanStep "size-audit" $t["size-audit"] (-not $Min) $(if ($Min) { "-Min activo" } else { "todos los crates" })
        New-PlanStep "build" $t["build"] $true "perfil $BuildProfile"
        New-PlanStep "seal" $t["seal"] (-not $Quick) $(if ($Quick) { "Q1 usa el arbol std/" } else { "cuadrante QS" })
        New-PlanStep "corpus" $t["corpus"] $true "siempre"
        New-PlanStep "examples" $t["examples"] $true "siempre"
        New-PlanStep "vn-lint" $t["vn-lint"] $true "siempre"
        New-PlanStep "vn-fmt" $t["vn-fmt"] $true "siempre"
        New-PlanStep "jit-bails" $t["jit-bails"] (-not $Quick) $(if ($Quick) { $quickReason } else { "suite y benchmarks" })
        New-PlanStep "machine-code" $t["machine-code"] (-not $Quick) $(if ($Quick) { $quickReason } else { "una funcion por tipo" })
        New-PlanStep "dyn-ratchet" $t["dyn-ratchet"] (-not $Quick) $(if ($Quick) { $quickReason } else { "suite y std" })
        New-PlanStep "dap" $t["dap"] (-not $Quick) $(if ($Quick) { $quickReason } else { "sesion de depuracion completa" })
        New-PlanStep "layers" $t["layers"] (-not $Quick) $(if ($Quick) { $quickReason } else { "todos los crates" })
        New-PlanStep "rt-link" $t["rt-link"] (-not $Quick) $(if ($Quick) { $quickReason } else { "vn-vm y vn-aot-min" })
        New-PlanStep "tests" $t["tests"] $true $testsReason @{ Quadrants = $tests; Targets = @($VnTestPattern) }
        New-PlanStep "bench" $t["bench"] (-not $Fast) $(if ($Fast) { "solo el completo: mide, no verifica" } else { "completo" })
        New-PlanStep "readme" $t["readme"] (-not $Fast) $(if ($Fast) { "solo el completo: mide, no verifica" } else { "completo" })
    )
}

function Get-Hits($changed, $set) {
    return @($changed | Where-Object { $set -contains $_ })
}

function Get-AffectedPlan($graph, $facts) {
    $t = Get-Titles
    $changed = $facts.Crates
    $exec = @($Reach.BinaryHost) + (Get-DependencyClosure $graph $Reach.ExecutionRoots)
    $bailsReach = @($Reach.BinaryHost) + (Get-DependencyClosure $graph $Reach.JitBailsRoots)
    $vnFmtReach = @($Reach.BinaryHost) + (Get-DependencyClosure $graph $Reach.VnFmtRoots)
    $rtReach = Get-DependencyClosure $graph $Reach.RtLinkRoots
    $execHits = Get-Hits $changed $exec
    $scripts = $facts.Scripts

    function Reason-Of($parts) {
        $parts = @($parts | Where-Object { $_ })
        if ($parts.Count -eq 0) { return $null }
        return ($parts -join "; ")
    }
    function Crates-Reason($hits, $what) {
        if ($hits.Count -eq 0) { return $null }
        return "toca $(Join-Short $hits) ($what)"
    }

    $steps = @()

    $rs = $facts.RustFiles
    $steps += New-PlanStep "cargo-fmt" $t["cargo-fmt"] ($rs.Count -gt 0) $(if ($rs.Count) { "$($rs.Count) archivo(s) .rs tocados" } else { "ningun .rs tocado" }) @{ Files = $rs }

    if ($changed.Count -gt 0) {
        $clippyPkgs = if ($facts.Workspace) { $null } else { Get-DependentClosure $graph $changed }
        $why = if ($facts.Workspace) { "cambio de workspace (Cargo.toml/Cargo.lock/toolchain): todo el workspace" } else { "tocados: $(Join-Short $changed); con dependientes: $($clippyPkgs.Count) paquete(s)" }
        $steps += New-PlanStep "clippy" $t["clippy"] $true $why @{ Packages = $clippyPkgs }
    } else {
        $steps += New-PlanStep "clippy" $t["clippy"] $false "ningun crate tocado"
    }

    $steps += New-PlanStep "size-audit" $t["size-audit"] ($rs.Count -gt 0) $(if ($rs.Count) { "solo los .rs tocados" } else { "ningun .rs tocado" }) @{ Files = $rs }

    $execWhy = Crates-Reason $execHits "cierre de ejecucion de vn"
    $stdWhy = if ($facts.Std) { "toca std/" } else { $null }

    $corpusWhy = Reason-Of @($execWhy, $stdWhy, $(if ($facts.Errors) { "toca tests/errors" }), $(if ($scripts -contains "error-corpus.ps1") { "toca error-corpus.ps1" }))
    $examplesWhy = Reason-Of @($execWhy, $stdWhy, $(if ($facts.Examples) { "toca ejemplos" }), $(if ($scripts -contains "examples-check.ps1") { "toca examples-check.ps1" }))
    $vnLintWhy = Reason-Of @($execWhy, $(if ($facts.VnSources) { "toca codigo .vn" }))
    $vnFmtWhy = Reason-Of @((Crates-Reason (Get-Hits $changed $vnFmtReach) "cierre de vn fmt"), $(if ($facts.VnSources) { "toca codigo .vn" }))
    $bailsWhy = Reason-Of @(
        (Crates-Reason (Get-Hits $changed $bailsReach) "JIT o compilador SSA")
        $stdWhy
        $(if ($facts.TestFiles.Count) { "toca tests/*.test.vn" })
        $(if ($facts.Benches) { "toca benchmarks" })
        $(if ($scripts | Where-Object { $_ -like "jit-bails.*" }) { "toca jit-bails" })
    )
    $machineWhy = Reason-Of @(
        (Crates-Reason (Get-Hits $changed $bailsReach) "JIT, frontend o compilador SSA")
        $(if ($facts.MachineProbe) { "toca tests/machine" })
        $(if ($scripts -contains "machine-code.ps1") { "toca machine-code.ps1" })
    )
    $dynWhy = Reason-Of @(
        (Crates-Reason (Get-Hits $changed $bailsReach) "frontend o TIR")
        $stdWhy
        $(if ($facts.TestFiles.Count) { "toca tests/*.test.vn" })
        $(if ($scripts | Where-Object { $_ -like "dyn-ratchet.*" }) { "toca dyn-ratchet" })
    )
    $layersWhy = Reason-Of @($(if ($facts.Manifests) { "cambia un Cargo.toml o Cargo.lock" }), $(if ($scripts | Where-Object { $_ -like "layers.*" }) { "toca layers" }))
    $rtWhy = Reason-Of @((Crates-Reason (Get-Hits $changed $rtReach) "cierre de vn-vm/vn-aot-min"), $(if ($scripts -contains "rt-link.ps1") { "toca rt-link.ps1" }))

    $jitHits = Get-Hits $changed $Reach.JitCrates
    $jitFiles = @($facts.Files | Where-Object { $_ -match $Reach.JitFiles })
    $loaderFiles = @($facts.Files | Where-Object { $_ -match $Reach.StdLoaderFiles })
    $gcFiles = @($facts.Files | Where-Object { $_ -match $Reach.GcFiles })
    $interpHits = Get-Hits $changed $Reach.InterpreterCrates
    $picked = @()
    $targets = @($VnTestPattern)
    $testsWhy = $null
    if ($facts.Workspace -or $jitHits.Count -or $jitFiles.Count -or $loaderFiles.Count) {
        $picked = $FullMatrix
        $testsWhy = "matriz completa: " + (Reason-Of @(
            $(if ($facts.Workspace) { "cambio de workspace" })
            (Crates-Reason $jitHits "JIT o su cache")
            $(if ($jitFiles.Count) { "toca $(Join-Short $jitFiles 3)" })
            $(if ($loaderFiles.Count) { "toca el cargador de std ($(Join-Short $loaderFiles 3))" })
        ))
    } elseif ($execWhy -or $facts.Std -or $facts.TestSupport) {
        $picked = @("Q1")
        $extra = @()
        if ($interpHits.Count) { $picked += "Q2"; $extra += "Q2 por $(Join-Short $interpHits)" }
        if ($gcFiles.Count) { $picked += "GC"; $extra += "GC por $(Join-Short $gcFiles 3)" }
        $testsWhy = "Q1: " + (Reason-Of @($execWhy, $stdWhy, $(if ($facts.TestSupport) { "toca soporte de tests/" }))) + $(if ($extra.Count) { "; " + ($extra -join "; ") } else { "" })
    } elseif ($facts.TestFiles.Count) {
        $picked = @("Q1")
        $targets = @($facts.TestFiles | Where-Object { Test-Path -LiteralPath $_ } | ForEach-Object { Join-Path $RootDir $_ })
        $testsWhy = "Q1 solo sobre los tests tocados: $(Join-Short $facts.TestFiles 4)"
        if ($targets.Count -eq 0) { $picked = @(); $testsWhy = "los tests tocados se borraron" }
    }
    if (-not $testsWhy) {
        $testsWhy = if ($changed.Count) { "$(Join-Short $changed) fuera del cierre de ejecucion de vn: no cambia lo que corre la suite" } else { "nada toca el runtime, el compilador, std ni la suite" }
    }

    $needsSeal = (@($picked | Where-Object { $Quadrants[$_].Sealed }).Count -gt 0) -or ($scripts -contains "seal-check.ps1")
    $dapWhy = Reason-Of @($execWhy, $stdWhy, $(if ($scripts -contains "dap-smoke.js") { "toca dap-smoke.js" }))
    $binarySteps = @($dapWhy, $corpusWhy, $examplesWhy, $vnLintWhy, $vnFmtWhy, $bailsWhy, $dynWhy) | Where-Object { $_ }
    $needsBinary = ($binarySteps.Count -gt 0) -or ($picked.Count -gt 0) -or $needsSeal

    $steps += New-PlanStep "build" $t["build"] $needsBinary $(if ($needsBinary) { "perfil quick: lo necesitan los pasos sobre vn" } else { "ningun paso necesita el binario" })
    $steps += New-PlanStep "seal" $t["seal"] $needsSeal $(if ($needsSeal) { "cuadrante QS" } else { "ningun cambio alcanza el sellado" })
    $steps += New-PlanStep "corpus" $t["corpus"] ([bool]$corpusWhy) $(if ($corpusWhy) { $corpusWhy } else { "sin cambios en el cierre de ejecucion, std ni tests/errors" })
    $steps += New-PlanStep "examples" $t["examples"] ([bool]$examplesWhy) $(if ($examplesWhy) { $examplesWhy } else { "sin cambios en el cierre de ejecucion, std ni ejemplos" })
    $steps += New-PlanStep "vn-lint" $t["vn-lint"] ([bool]$vnLintWhy) $(if ($vnLintWhy) { $vnLintWhy } else { "sin cambios en el cierre de ejecucion ni en codigo .vn" })
    $steps += New-PlanStep "vn-fmt" $t["vn-fmt"] ([bool]$vnFmtWhy) $(if ($vnFmtWhy) { $vnFmtWhy } else { "sin cambios en vn-fmt ni en codigo .vn" })
    $steps += New-PlanStep "jit-bails" $t["jit-bails"] ([bool]$bailsWhy) $(if ($bailsWhy) { $bailsWhy } else { "sin cambios en el JIT, el compilador SSA, std ni la suite" })
    $steps += New-PlanStep "machine-code" $t["machine-code"] ([bool]$machineWhy) $(if ($machineWhy) { $machineWhy } else { "sin cambios en el JIT, el frontend ni la sonda" })
    $steps += New-PlanStep "dyn-ratchet" $t["dyn-ratchet"] ([bool]$dynWhy) $(if ($dynWhy) { $dynWhy } else { "sin cambios en el frontend, std ni la suite" })
    $steps += New-PlanStep "dap" $t["dap"] ([bool]$dapWhy) $(if ($dapWhy) { $dapWhy } else { "sin cambios en el cierre de ejecucion ni en std" })
    $steps += New-PlanStep "layers" $t["layers"] ([bool]$layersWhy) $(if ($layersWhy) { $layersWhy } else { "ningun Cargo.toml ni Cargo.lock cambia" })
    $steps += New-PlanStep "rt-link" $t["rt-link"] ([bool]$rtWhy) $(if ($rtWhy) { $rtWhy } else { "sin cambios en el cierre de vn-vm ni de vn-aot-min" })
    $steps += New-PlanStep "tests" $t["tests"] ($picked.Count -gt 0) $testsWhy @{ Quadrants = $picked; Targets = $targets }
    $steps += New-PlanStep "bench" $t["bench"] $false "solo el completo: mide, no verifica"
    $steps += New-PlanStep "readme" $t["readme"] $false "solo el completo: mide, no verifica"
    return $steps
}

function Write-Plan($steps, $header) {
    Write-StepHeader "Plan de verificacion ($Mode)"
    foreach ($line in $header) { Write-Host "  $line" -ForegroundColor DarkGray }
    Write-Host ""
    foreach ($s in $steps) {
        $mark = if ($s.Run) { "[CORRE]" } else { "[OMITE]" }
        $color = if ($s.Run) { "Green" } else { "DarkGray" }
        $detail = $s.Reason
        if ($s.Run -and $s.Id -eq "tests") { $detail = "$($s.Data.Quadrants -join ', ') -- $detail" }
        Write-Host (" {0} {1,-11} {2}" -f $mark, $s.Id, $detail) -ForegroundColor $color
    }
}

function Start-Watched($spec) {
    $argList = @($spec.Args | ForEach-Object { if ("$_" -match '[\s"]') { '"' + ("$_" -replace '"', '\"') + '"' } else { "$_" } })
    $log = $spec.Log
    $params = @{
        FilePath               = $spec.File
        WorkingDirectory       = $(if ($spec.WorkDir) { $spec.WorkDir } else { $RootDir })
        RedirectStandardOutput = $log
        RedirectStandardError  = "$log.err"
        NoNewWindow            = $true
        PassThru               = $true
    }
    if ($argList.Count) { $params.ArgumentList = $argList }
    if ($spec.Env -and $spec.Env.Count) { $params.Environment = $spec.Env }
    $proc = Start-Process @params
    $handle = $proc.Handle
    $job = if ($IsWindows) { [VnProcessJob]::new($handle) } else { $null }
    return [PSCustomObject]@{
        Name     = $spec.Name
        Quadrant = $spec.Quadrant
        Process  = $proc
        Job      = $job
        Log      = $log
        Out      = [VnLogTail]::new($log)
        Err      = [VnLogTail]::new("$log.err")
        Clock    = [System.Diagnostics.Stopwatch]::StartNew()
        Timeout  = $spec.Timeout
        ExitCode = $null
        TimedOut = $false
        Orphans  = @()
        PeakMB   = 0
        Ok       = 0
        Failed   = 0
    }
}

function Show-WatchedOutput($w, $live, $flush) {
    foreach ($tail in @($w.Out, $w.Err)) {
        foreach ($line in $tail.ReadNewLines($flush)) {
            if ($line -cmatch $OkPattern) { $w.Ok++ }
            if ($line -cmatch $FailedPattern) { $w.Failed++ }
            if ($live) {
                Write-Host $line
            } elseif ($line -cmatch $AlertPattern) {
                Write-Host "  [$($w.Name)] $line" -ForegroundColor Red
            }
        }
    }
}

function Stop-Watched($w) {
    if ($w.Job) {
        $w.Orphans = @($w.Job.ProcessIds() | Where-Object { $_ -ne $w.Process.Id } | ForEach-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue } | Where-Object { $_.ProcessName -ne "conhost" } | ForEach-Object { "$($_.ProcessName) ($($_.Id))" })
        $w.PeakMB = [int]($w.Job.PeakMemoryBytes() / 1MB)
        $script:stepPeak = [Math]::Max($script:stepPeak, $w.PeakMB)
        $w.Job.Dispose()
        $w.Job = $null
    } elseif (-not $w.Process.HasExited) {
        $w.Process.Kill($true)
    }
}

function Invoke-WatchedSet($specs, $maxPar) {
    $pending = [System.Collections.Generic.Queue[object]]::new()
    foreach ($s in $specs) { $pending.Enqueue($s) }
    $running = [System.Collections.Generic.List[object]]::new()
    $done = @()
    $live = $specs.Count -eq 1
    $report = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        while ($pending.Count -gt 0 -or $running.Count -gt 0) {
            while ($pending.Count -gt 0 -and $running.Count -lt $maxPar) {
                $w = Start-Watched $pending.Dequeue()
                $running.Add($w)
                if (-not $live) { Write-Host "  [inicio] $($w.Name) (log: $($w.Log))" -ForegroundColor DarkCyan }
            }
            foreach ($w in @($running)) {
                Show-WatchedOutput $w $live $false
                if ($w.Process.HasExited) {
                    Show-WatchedOutput $w $live $true
                    $w.ExitCode = $w.Process.ExitCode
                } elseif ($w.Clock.Elapsed.TotalSeconds -ge $w.Timeout) {
                    $w.TimedOut = $true
                    $w.ExitCode = -1
                } else {
                    continue
                }
                $w.Clock.Stop()
                Stop-Watched $w
                Show-WatchedOutput $w $live $true
                [void]$running.Remove($w)
                $done += $w
                $secs = [Math]::Round($w.Clock.Elapsed.TotalSeconds, 1)
                if ($w.TimedOut) {
                    Write-Failure "[TIMEOUT] $($w.Name): supero el limite de $($w.Timeout) s y se termino con todos sus procesos (log: $($w.Log))"
                } elseif (-not $live) {
                    $color = if ($w.ExitCode -eq 0) { "DarkCyan" } else { "Red" }
                    Write-Host "  [fin] $($w.Name): codigo $($w.ExitCode), $($w.Ok) ok, $($w.Failed) FAILED, ${secs} s, pico $($w.PeakMB) MB" -ForegroundColor $color
                }
                if ($w.Orphans.Count -gt 0) {
                    Write-WarningMsg "$($w.Name) dejo procesos vivos al terminar ($($w.Orphans -join ', ')); se terminaron con su job."
                }
            }
            if (-not $live -and $running.Count -gt 0 -and $report.Elapsed.TotalSeconds -ge 20) {
                $status = @($running | ForEach-Object { "$($_.Name): $($_.Ok) ok, $($_.Failed) FAILED, $([int]$_.Clock.Elapsed.TotalSeconds) s" })
                Write-Host "  [en curso] $($status -join ' | ')" -ForegroundColor DarkGray
                $report.Restart()
            }
            Start-Sleep -Milliseconds 200
        }
    } finally {
        foreach ($w in $running) { Stop-Watched $w }
    }
    return $done
}

function Invoke-Watched($name, $file, [string[]]$argList, $timeout, $envVars = $null, $workDir = $null) {
    $script:watchCount++
    $log = Join-Path $script:logRoot ("{0:D2}-{1}.log" -f $script:watchCount, ($name -replace '[^\w.-]', '_'))
    $w = @(Invoke-WatchedSet @(@{ Name = $name; File = $file; Args = $argList; Log = $log; Timeout = $timeout; Env = $envVars; WorkDir = $workDir }) 1)[0]
    return $w
}

function Invoke-Script($name, $script, [string[]]$scriptArgs, $timeout) {
    $pwshArgs = @("-NoProfile", "-NonInteractive", "-File", (Join-Path $PSScriptRoot $script)) + @($scriptArgs)
    return Invoke-Watched $name $PwshBin $pwshArgs $timeout
}

function Invoke-CargoFmt($data) {
    $code = 0
    if ($data -and $data.Files) {
        $graph = $script:graph
        foreach ($g in ($data.Files | Group-Object { (Get-CrateOf $graph $_).Edition })) {
            $w = Invoke-Watched "rustfmt" "rustfmt" (@("--check", "--edition", $g.Name) + @($g.Group)) $Timeouts.Short
            if ($w.ExitCode -ne 0) { $code = $w.ExitCode }
        }
    } else {
        $code = (Invoke-Watched "cargo-fmt" "cargo" @("fmt", "--all", "--", "--check") $Timeouts.Short).ExitCode
    }
    if ($code -ne 0) {
        Write-WarningMsg "El codigo tiene diferencias de formateo con cargo fmt. Puedes ejecutar 'cargo fmt --all' para estandarizar."
    } else {
        Write-Success "Formato de codigo correcto."
    }
}

function Invoke-Clippy($data) {
    $scope = if ($data -and $data.Packages) { @($data.Packages | ForEach-Object { "-p"; $_ }) } else { @() }
    $targets = if ($Mode -eq "Full") { @("--all-targets") } else { @("--bins", "--lib") }
    $w = Invoke-Watched "clippy" "cargo" (@("clippy") + $scope + $targets + @("--", "-D", "warnings")) $Timeouts.Cargo
    if ($w.ExitCode -ne 0) {
        Write-Failure "Clippy encontro avisos o errores."
        Add-Failure "cargo clippy"
    } else {
        Write-Success "Analisis de Clippy completado exitosamente."
    }
}

function Invoke-SizeAudit($data) {
    $files = if ($data -and $data.Files) { @($data.Files | ForEach-Object { Get-Item -LiteralPath $_ }) } else { @(Get-ChildItem -Path "crates" -Recurse -Filter "*.rs") }
    $largeFiles = $files |
        ForEach-Object {
            $lines = (Get-Content $_.FullName | Measure-Object -Line).Lines
            [PSCustomObject]@{
                Path   = $_.FullName.Replace("$RootDir\", "")
                Lines  = $lines
                Status = if ($lines -gt 1000) { "ERROR (>1000 lineas)" } elseif ($lines -gt 400) { "ADVERTENCIA (>400 lineas)" } else { "OK" }
            }
        } | Where-Object { $_.Lines -gt 400 } | Sort-Object Lines -Descending
    if ($largeFiles) {
        $largeFiles | Format-Table -AutoSize | Out-Host
        if ($largeFiles | Where-Object { $_.Lines -gt 1000 }) {
            Write-Failure "Se detectaron archivos que superan el limite estricto de 1000 lineas (Regla Anti-God File)."
            Add-Failure "File Size Governance (>1000 lines)"
        } else {
            Write-WarningMsg "Archivos entre 400 y 1000 lineas detectados. Techo AGENTS §6: 400 por dominio."
        }
    } else {
        Write-Success "Todos los archivos revisados cumplen con la gobernanza de tamano (<400 lineas)."
    }
}

function Invoke-Build {
    $w = Invoke-Watched "build" "cargo" @("build", "--profile", $BuildProfile, "--bin", "vn") $Timeouts.Cargo
    if ($w.ExitCode -ne 0) {
        Write-Failure "Error al compilar el binario 'vn' (perfil $BuildProfile)."
        Add-Failure "cargo build --profile $BuildProfile"
        return
    }
    Write-Success "Binario 'vn' compilado exitosamente (perfil $BuildProfile)."
    if ($env:RUSTC_WRAPPER -eq "sccache") {
        Write-Success "Compilacion acelerada con sccache."
    } else {
        Write-Host " (nota) sccache no detectado: 'cargo install sccache' acelera 3-10x las recompilaciones." -ForegroundColor DarkGray
    }
}

function Resolve-VnBin {
    $bin = Join-Path $RootDir "target\$BuildProfile\vn.exe"
    if (-not (Test-Path $bin)) { $bin = Join-Path $RootDir "target\$BuildProfile\vn" }
    return $bin
}

function Invoke-Seal {
    $extension = [System.IO.Path]::GetExtension($script:vnBin)
    $script:sealedBin = Join-Path (Split-Path -Parent $script:vnBin) "vn-sealed$extension"
    $w = Invoke-Script "seal" "seal-check.ps1" @("-VnBin", $script:vnBin, "-Out", $script:sealedBin) $Timeouts.Short
    if ($w.ExitCode -ne 0) {
        Write-Failure "El binario sellado no se pudo producir o no es autonomo."
        Add-Failure "vn seal"
    } else {
        Write-Success "Binario sellado, determinista y autonomo."
    }
}

function Complete-Gate($w, $failure, $failureName, $success) {
    if ($w.ExitCode -ne 0) {
        Write-Failure $failure
        Add-Failure $failureName
    } else {
        Write-Success $success
    }
}

function Invoke-Corpus {
    Complete-Gate (Invoke-Script "corpus" "error-corpus.ps1" @("-VnBin", $script:vnBin) $Timeouts.Gate) "Corpus de errores en rojo." "Corpus de errores (tests/errors)" "Corpus de errores: todas las fixtures conformes."
}

function Invoke-Examples {
    Complete-Gate (Invoke-Script "examples" "examples-check.ps1" @("-VnBin", $script:vnBin) $Timeouts.Gate) "Hay ejemplos que no compilan." "Ejemplos (tests/examples, examples, tests/planned)" "Ejemplos: todos compilan."
}

function Invoke-VnLint {
    Complete-Gate (Invoke-Watched "vn-lint" $script:vnBin @("lint", "--deny-warnings") $Timeouts.Gate) "El linter encontro problemas en el codigo Varn." "Lint del codigo Varn" "Lint del codigo Varn: sin avisos."
}

function Invoke-VnFmt {
    Complete-Gate (Invoke-Watched "vn-fmt" $script:vnBin @("fmt", "--check") $Timeouts.Gate) "Hay codigo Varn sin formatear (o que el formateador no puede procesar)." "Formato del codigo Varn" "Formato del codigo Varn: todo conforme a vn fmt."
}

function Invoke-JitBails {
    Complete-Gate (Invoke-Script "jit-bails" "jit-bails.ps1" @("-VnBin", $script:vnBin) $Timeouts.Gate) "El JIT rechazo funciones que debia compilar." "Bails del JIT" "Bails del JIT: solo los previstos (scripts/jit-bails.allow)."
}

function Invoke-MachineCode {
    Complete-Gate (Invoke-Script "machine-code" "machine-code.ps1" @("-VnBin", $script:vnBin) $Timeouts.Gate) "Un tipo baja con codigo maquina de mas." "Codigo maquina" "Codigo maquina: cada tipo dentro de tests/machine/types.expect."
}

function Invoke-DynRatchet {
    Complete-Gate (Invoke-Script "dyn-ratchet" "dyn-ratchet.ps1" @("-VnBin", $script:vnBin) $Timeouts.Gate) "El tipado dinamico del TIR cambio respecto a la linea base." "Tipado dinamico" "Tipado dinamico: igual a la linea base (scripts/dyn-ratchet.allow)."
}

function Invoke-Dap {
    Complete-Gate (Invoke-Watched "dap" "node" @((Join-Path $RootDir "scripts/dap-smoke.js"), $script:vnBin) $Timeouts.Gate) "El depurador no se comporta como se espera." "Depurador" "Depurador: la sesion DAP completa responde."
}

function Invoke-Layers {
    Complete-Gate (Invoke-Script "layers" "layers.ps1" @() $Timeouts.Gate) "Hay dependencias fuera del contrato de capas." "Capas del workspace" "Capas del workspace: solo las dependencias previstas (scripts/layers.allow)."
}

function Invoke-RtLink {
    Complete-Gate (Invoke-Script "rt-link" "rt-link.ps1" @() $Timeouts.Cargo) "El runtime ya no enlaza sin interprete o excede su presupuesto." "Runtime sin interprete" "Runtime enlazable sin interprete dentro de presupuesto."
}

function Get-MaxParallelism($count) {
    if ($NoParallel) { return 1 }
    if ($Jobs -gt 0) { return [Math]::Max(1, [Math]::Min($Jobs, $count)) }
    $byMemory = [Math]::Max(1, [Math]::Floor([GC]::GetGCMemoryInfo().TotalAvailableMemoryBytes * 0.75 / $QuadrantMemoryBudget))
    return [int][Math]::Min([Math]::Min($CpuCount, $count), $byMemory)
}

function New-QuadrantSpecs($id, $targets, $envVars, $workers, $workDir) {
    $q = $Quadrants[$id]
    $timeout = $Timeouts.Suite * $q.TimeoutFactor
    $i = 0
    foreach ($target in $targets) {
        $i++
        $testArgs = @($VnTestCmd, $target)
        if ($workers -gt 0) { $testArgs += @("-j", "$workers") }
        $name = if ($targets.Count -gt 1) { "$id#$i" } else { $id }
        $binary = if ($q.Sealed) { $script:sealedBin } else { $script:vnBin }
        @{ Name = $name; Quadrant = $id; File = $binary; Args = $testArgs; Env = $envVars; Timeout = $timeout; Log = (Join-Path $script:logRoot "$name.log"); WorkDir = $workDir }
    }
}

function Complete-Quadrants($runs) {
    foreach ($group in ($runs | Group-Object { $_.Quadrant })) {
        $id = $group.Name
        $failed = @($group.Group | Where-Object { $_.ExitCode -ne 0 })
        $secs = [Math]::Round(($group.Group | Measure-Object { $_.Clock.Elapsed.TotalSeconds } -Sum).Sum, 1)
        $peak = [int]($group.Group | Measure-Object PeakMB -Maximum).Maximum
        $status = if ($failed.Count) { "FAIL" } else { "PASS" }
        $script:subTimings += [PSCustomObject]@{ Paso = "  $id"; Estado = $status; Segundos = $secs; PicoMB = $peak }
        if ($failed.Count) {
            $why = if ($failed | Where-Object { $_.TimedOut }) { "agotado por tiempo" } else { "codigo $(($failed | ForEach-Object { $_.ExitCode }) -join ',')" }
            Write-Failure "Cuadrante fallido: $($Quadrants[$id].Name) ($why) -- log: $(($failed | ForEach-Object { $_.Log }) -join ', ')"
            Add-Failure $Quadrants[$id].Name
        } else {
            Write-Success "Cuadrante superado: $($Quadrants[$id].Name)"
        }
    }
}

function Invoke-Tests($data) {
    $ids = @($data.Quadrants)
    $targets = @($data.Targets)
    $matrix = @($ids | Where-Object { $_ -ne "Q5" } | Sort-Object -Stable { -$Quadrants[$_].TimeoutFactor })
    $concurrent = Get-MaxParallelism $matrix.Count
    $q1Cache = $null
    if ($concurrent -le 1) {
        foreach ($id in $matrix) {
            Write-Host "`n--- Ejecutando Cuadrante: $($Quadrants[$id].Name) ---" -ForegroundColor Yellow
            if ($CleanCache) { [void](Invoke-Watched "cache-clean" $script:vnBin @("cache", "clean") $Timeouts.Short $Quadrants[$id].Env) }
            $runs = Invoke-WatchedSet @(New-QuadrantSpecs $id $targets $Quadrants[$id].Env 0 $null) 1
            Complete-Quadrants $runs
        }
    } else {
        $workers = [Math]::Max(1, [Math]::Floor($CpuCount / $concurrent))
        Write-Host "Lanzando $($matrix.Count) cuadrantes en paralelo (max $concurrent a la vez, $workers workers de vn test cada uno, logs: $($script:logRoot))..." -ForegroundColor Yellow
        $specs = @()
        foreach ($id in $matrix) {
            $homeDir = Join-Path $script:logRoot "$id-home"
            $cacheDir = Join-Path $homeDir "cache"
            $workDir = Join-Path $script:logRoot "$id-work"
            New-Item -ItemType Directory -Force -Path $cacheDir, $workDir | Out-Null
            if ($id -eq "Q1") { $q1Cache = $cacheDir }
            $envVars = @{}
            foreach ($k in $QuadrantEnvKeys) { $envVars[$k] = $null }
            foreach ($k in $Quadrants[$id].Env.Keys) { $envVars[$k] = $Quadrants[$id].Env[$k] }
            $envVars["VN_HOME"] = $homeDir
            $envVars["VN_CACHE_DIR"] = $cacheDir
            $specs += New-QuadrantSpecs $id $targets $envVars $workers $workDir
        }
        Complete-Quadrants (Invoke-WatchedSet $specs $concurrent)
    }
    if ($ids -contains "Q5") {
        Write-Host "`n--- Ejecutando Cuadrante: $($Quadrants.Q5.Name) ---" -ForegroundColor Yellow
        $q5Env = $Quadrants.Q5.Env.Clone()
        if ($q1Cache) { $q5Env["VN_CACHE_DIR"] = $q1Cache }
        Complete-Quadrants (Invoke-WatchedSet @(New-QuadrantSpecs "Q5" $targets $q5Env 0 $null) 1)
    }
}

function Invoke-Bench {
    $w = Invoke-Watched "bench" $script:vnBin @("bench", "tests/benchmarks/vn/bench_fib.vn", "-v") $Timeouts.Gate
    if ($w.ExitCode -ne 0) {
        Write-Failure "El benchmark de estabilidad reporto errores."
        Add-Failure "Benchmark de Estabilidad"
    } else {
        Write-Success "Benchmark de estabilidad completado satisfactoriamente."
    }
}

function Invoke-ReadmeBench {
    $w = Invoke-Script "readme" "update-readme-benchmarks.ps1" @() $Timeouts.Cargo
    if ($w.ExitCode -ne 0) {
        Write-WarningMsg "No se pudo actualizar la tabla del README (codigo $($w.ExitCode), log: $($w.Log))."
    } else {
        Write-Success "README.md actualizado con las metricas actuales."
    }
}

$StepActions = @{
    "cargo-fmt"  = { param($d) Invoke-CargoFmt $d }
    "clippy"     = { param($d) Invoke-Clippy $d }
    "size-audit" = { param($d) Invoke-SizeAudit $d }
    "build"      = { param($d) Invoke-Build }
    "seal"       = { param($d) Invoke-Seal }
    "corpus"     = { param($d) Invoke-Corpus }
    "examples"   = { param($d) Invoke-Examples }
    "vn-lint"    = { param($d) Invoke-VnLint }
    "vn-fmt"     = { param($d) Invoke-VnFmt }
    "jit-bails"  = { param($d) Invoke-JitBails }
    "machine-code" = { param($d) Invoke-MachineCode }
    "dyn-ratchet" = { param($d) Invoke-DynRatchet }
    "dap"        = { param($d) Invoke-Dap }
    "layers"     = { param($d) Invoke-Layers }
    "rt-link"    = { param($d) Invoke-RtLink }
    "tests"      = { param($d) Invoke-Tests $d }
    "bench"      = { param($d) Invoke-Bench }
    "readme"     = { param($d) Invoke-ReadmeBench }
}

$startTime = [System.Diagnostics.Stopwatch]::StartNew()

if ($Affected) {
    $script:graph = Get-WorkspaceGraph
    $change = Get-ChangeSet
    $facts = Get-ChangeFacts $script:graph $change.Files
    $planSteps = Get-AffectedPlan $script:graph $facts
    $header = @(
        "Cambio: $($change.Label) -- $($change.Files.Count) archivo(s)",
        "Crates tocados: $(if ($facts.Crates.Count) { Join-Short $facts.Crates 10 } else { 'ninguno' })"
    )
    if ($facts.Ignored.Count) { $header += "Sin efecto en la verificacion: $(Join-Short $facts.Ignored 5)" }
} else {
    $planSteps = Get-StaticPlan
    $header = @("Modo $Mode, perfil $BuildProfile")
}
if ($SkipLint) {
    foreach ($s in $planSteps | Where-Object { $_.Id -in @("cargo-fmt", "clippy") -and $_.Run }) {
        $s.Run = $false
        $s.Reason = "-SkipLint activo"
    }
}
Write-Plan $planSteps $header
if ($Plan) { exit 0 }

Get-ChildItem -Path ([System.IO.Path]::GetTempPath()) -Directory -Filter 'vn-verify-*' -ErrorAction SilentlyContinue |
    Where-Object { $_.LastWriteTime -lt (Get-Date).AddDays(-2) } |
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
$script:logRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("vn-verify-" + (Get-Date -Format "yyyyMMdd-HHmmss") + "-$PID")
New-Item -ItemType Directory -Force -Path $script:logRoot | Out-Null
$toRun = @($planSteps | Where-Object { $_.Run })
$timings = @()
$index = 0
foreach ($step in $toRun) {
    $index++
    Write-StepHeader "$index/$($toRun.Count): $($step.Title)"
    $before = $script:failedSteps.Count
    $script:stepWarned = $false
    $script:stepPeak = 0
    $script:subTimings = @()
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    & $StepActions[$step.Id] $step.Data | Out-Host
    $sw.Stop()
    $status = if ($script:failedSteps.Count -gt $before) { "FAIL" } elseif ($script:stepWarned) { "WARN" } else { "PASS" }
    $timings += [PSCustomObject]@{ Paso = $step.Id; Estado = $status; Segundos = [Math]::Round($sw.Elapsed.TotalSeconds, 1); PicoMB = $script:stepPeak }
    $timings += $script:subTimings
    if ($step.Id -eq "build") {
        if ($status -eq "FAIL") { break }
        $script:vnBin = Resolve-VnBin
    }
}

$startTime.Stop()
$elapsed = [Math]::Round($startTime.Elapsed.TotalSeconds, 2)

Write-Host ""
Write-Host ("=" * 70) -ForegroundColor Cyan
Write-Host "  RESUMEN DE PRE-VERIFICACION LOCAL ($Mode, tiempo total: ${elapsed}s)" -ForegroundColor Cyan
Write-Host ("=" * 70) -ForegroundColor Cyan
if ($timings.Count) {
    $timings | Format-Table -AutoSize | Out-Host
}
$skipped = @($planSteps | Where-Object { -not $_.Run } | ForEach-Object { $_.Id })
if ($skipped.Count) { Write-Host " Omitidos: $($skipped -join ', ')" -ForegroundColor DarkGray }
if ($script:failedSteps.Count -eq 0) {
    Remove-Item -Recurse -Force -Path $script:logRoot -ErrorAction SilentlyContinue
} else {
    Write-Host " Logs y scratch conservados en: $($script:logRoot)" -ForegroundColor Yellow
}

if ($script:failedSteps.Count -eq 0) {
    $testStep = $planSteps | Where-Object { $_.Id -eq "tests" -and $_.Run }
    $scope = if ($testStep) { "los cuadrantes $($testStep.Data.Quadrants -join ', ')" } else { "ningun cuadrante de la suite" }
    Write-Host "`n [TODO CORRECTO] Todas las verificaciones del plan y $scope pasaron exitosamente." -ForegroundColor Green
    if ($Mode -in @("Full", "Fast")) {
        Write-Host " El codigo esta listo para produccion y es seguro hacer commit / push.`n" -ForegroundColor Green
    } else {
        Write-Host " Antes de push: .\scripts\verify.ps1 -Fast (la matriz completa la corre el CI).`n" -ForegroundColor Green
    }
    exit 0
}
Write-Host "`n [FALLOS DETECTADOS] Los siguientes pasos fallaron:" -ForegroundColor Red
foreach ($step in $script:failedSteps) {
    Write-Host "  - $step" -ForegroundColor Red
}
Write-Host "`n Por favor corrige los errores anteriores antes de enviar a produccion.`n" -ForegroundColor Red
exit 1
