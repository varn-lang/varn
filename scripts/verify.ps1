<#
.SYNOPSIS
    Script de pre-verificación local de Varn para validar cambios antes de commit/push.

.DESCRIPTION
    Cada modo es un plan sobre el mismo catálogo de pasos: formateo (cargo fmt),
    clippy, auditoría de tamaño, compilación de `vn`, bundle std, corpus de
    errores, ejemplos, lint y formato del código Varn, bails del JIT, capas del
    workspace, runtime enlazable sin intérprete, suite de integración
    (`vn test "tests/*.test.vn"` por cuadrantes) y benchmark. El plan se imprime
    al inicio (qué corre, qué se omite y por qué) y al final un resumen con el
    tiempo de cada paso.

    Cuadrantes de la suite: Q1 dev-checkout + JIT, Q2 dev-checkout sin JIT,
    Q3 @embedded + JIT, Q4 @embedded sin JIT, GC estrés 256 + verificador y Q5
    caché JIT tibia de Q1 verificada byte a byte (VN_JIT_CACHE=verify). Cuando
    corre más de uno, Q1-Q4 y GC van en paralelo con Start-Job, cada uno con su
    propio VN_HOME/VN_CACHE_DIR, y Q5 después sobre la caché de Q1.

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
    Puerta previa al push: corre solo el camino que se distribuye (std @embedded
    con JIT) y omite el benchmark. La matriz completa la corre el CI en cada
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
    Máximo de cuadrantes en paralelo. 0 = automático (número de cuadrantes,
    acotado por $env:NUMBER_OF_PROCESSORS).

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

$stdBundle = Join-Path $RootDir "dist\std.vnb"
$VnTestCmd = "test"
$VnTestPattern = Join-Path $RootDir "tests\*.test.vn"
$script:vnBin = $null
$script:failedSteps = @()
$script:stepWarned = $false

$Quadrants = [ordered]@{
    Q1 = @{ Name = "1/4: [dev-checkout] + [JIT Habilitado]"; Env = @{} }
    Q2 = @{ Name = "2/4: [dev-checkout] + [Interprete Pure (VN_NO_JIT=1)]"; Env = @{ "VN_NO_JIT" = "1" } }
    Q3 = @{ Name = "3/4: [@embedded std] + [JIT Habilitado]"; Env = @{ "VN_STD" = "@embedded"; "VN_STD_BUNDLE" = $stdBundle } }
    Q4 = @{ Name = "4/4: [@embedded std] + [Interprete Pure (VN_NO_JIT=1)]"; Env = @{ "VN_STD" = "@embedded"; "VN_STD_BUNDLE" = $stdBundle; "VN_NO_JIT" = "1" } }
    GC = @{ Name = "GC: [estres GC 256] + [verificador de invariantes]"; Env = @{ "VN_GC_STRESS" = "256"; "VN_GC_VERIFY" = "1" } }
    Q5 = @{ Name = "5: [cache JIT] + [VN_JIT_CACHE=verify]"; Env = @{ "VN_JIT_CACHE" = "verify" } }
}
$FullMatrix = @("Q1", "Q2", "Q3", "Q4", "GC", "Q5")

$Reach = @{
    BinaryHost        = "vn-cli"
    ExecutionRoots    = @("vn-runtime")
    JitBailsRoots     = @("vn-debug")
    VnFmtRoots        = @("vn-fmt")
    RtLinkRoots       = @("vn-vm", "vn-aot-min")
    JitCrates         = @("vn-jit", "vn-jit-image", "vn-tier")
    InterpreterCrates = @("vn-interp")
    JitFiles          = '^crates/vn-vm/src/(jit/|clif_link\.rs$|exec/jit_helpers/|exec/driver/jit_)'
    StdLoaderFiles    = '^crates/(vn-modules/src/(std_root|std_image|artifact)\.rs|vn-cli/src/(std_source|commands/std_bundle)\.rs|vn-builtins/src/provider_impl\.rs)$'
    GcFiles           = '^crates/vn-vm/src/(heap/|gc_|frame_store_roots\.rs$|home_trace\.rs$)'
    WorkspaceFiles    = '^(Cargo\.(toml|lock)|rust-toolchain(\.toml)?|rustfmt\.toml|clippy\.toml|\.cargo/)'
}
$GateScripts = @("error-corpus.ps1", "examples-check.ps1", "jit-bails.ps1", "jit-bails.allow", "layers.ps1", "layers.allow", "rt-link.ps1")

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
        "std-bundle" = "Bundle std para cuadrantes @embedded (vn std-bundle)"
        "corpus"     = "Corpus de errores (tests/errors)"
        "examples"   = "Ejemplos (vn check de tests/examples, examples y tests/planned)"
        "vn-lint"    = "Lint del codigo Varn (vn lint)"
        "vn-fmt"     = "Formato del codigo Varn (vn fmt --check)"
        "jit-bails"  = "Bails del JIT (funciones que el JIT deja al interprete)"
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
    $tests = if ($Quick) { @("Q1") } elseif ($Fast) { @("Q3") } else { $FullMatrix }
    $testsReason = if ($Quick) {
        "solo Q1 (-Quick): correr la matriz completa antes de commitear"
    } elseif ($Fast) {
        "solo Q3, el camino de produccion; Q1, Q2, Q4, Q5 y GC los corre el CI (sin banderas al tocar JIT, su cache o el cargador de std)"
    } else {
        "matriz completa"
    }
    return @(
        New-PlanStep "cargo-fmt" $t["cargo-fmt"] (-not $SkipLint) $(if ($SkipLint) { $lintReason } else { "todo el workspace" })
        New-PlanStep "clippy" $t["clippy"] (-not $SkipLint) $(if ($SkipLint) { $lintReason } else { "todo el workspace" })
        New-PlanStep "size-audit" $t["size-audit"] (-not $Min) $(if ($Min) { "-Min activo" } else { "todos los crates" })
        New-PlanStep "build" $t["build"] $true "perfil $BuildProfile"
        New-PlanStep "std-bundle" $t["std-bundle"] (-not $Quick) $(if ($Quick) { "Q1 no usa @embedded" } else { "cuadrantes @embedded" })
        New-PlanStep "corpus" $t["corpus"] $true "siempre"
        New-PlanStep "examples" $t["examples"] $true "siempre"
        New-PlanStep "vn-lint" $t["vn-lint"] $true "siempre"
        New-PlanStep "vn-fmt" $t["vn-fmt"] $true "siempre"
        New-PlanStep "jit-bails" $t["jit-bails"] (-not $Quick) $(if ($Quick) { $quickReason } else { "suite y benchmarks" })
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

    $needsBundle = @($picked | Where-Object { $Quadrants[$_].Env.ContainsKey("VN_STD") }).Count -gt 0
    $binarySteps = @($corpusWhy, $examplesWhy, $vnLintWhy, $vnFmtWhy, $bailsWhy) | Where-Object { $_ }
    $needsBinary = ($binarySteps.Count -gt 0) -or ($picked.Count -gt 0)

    $steps += New-PlanStep "build" $t["build"] $needsBinary $(if ($needsBinary) { "perfil quick: lo necesitan los pasos sobre vn" } else { "ningun paso necesita el binario" })
    $steps += New-PlanStep "std-bundle" $t["std-bundle"] $needsBundle $(if ($needsBundle) { "cuadrantes @embedded" } else { "ningun cuadrante @embedded" })
    $steps += New-PlanStep "corpus" $t["corpus"] ([bool]$corpusWhy) $(if ($corpusWhy) { $corpusWhy } else { "sin cambios en el cierre de ejecucion, std ni tests/errors" })
    $steps += New-PlanStep "examples" $t["examples"] ([bool]$examplesWhy) $(if ($examplesWhy) { $examplesWhy } else { "sin cambios en el cierre de ejecucion, std ni ejemplos" })
    $steps += New-PlanStep "vn-lint" $t["vn-lint"] ([bool]$vnLintWhy) $(if ($vnLintWhy) { $vnLintWhy } else { "sin cambios en el cierre de ejecucion ni en codigo .vn" })
    $steps += New-PlanStep "vn-fmt" $t["vn-fmt"] ([bool]$vnFmtWhy) $(if ($vnFmtWhy) { $vnFmtWhy } else { "sin cambios en vn-fmt ni en codigo .vn" })
    $steps += New-PlanStep "jit-bails" $t["jit-bails"] ([bool]$bailsWhy) $(if ($bailsWhy) { $bailsWhy } else { "sin cambios en el JIT, el compilador SSA, std ni la suite" })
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

function Invoke-CargoFmt($data) {
    if ($data -and $data.Files) {
        $graph = $script:graph
        $byEdition = $data.Files | Group-Object { (Get-CrateOf $graph $_).Edition }
        $code = 0
        foreach ($g in $byEdition) {
            rustfmt --check --edition $g.Name @($g.Group)
            if ($LASTEXITCODE -ne 0) { $code = $LASTEXITCODE }
        }
    } else {
        cargo fmt --all -- --check
        $code = $LASTEXITCODE
    }
    if ($code -ne 0) {
        Write-WarningMsg "El codigo tiene diferencias de formateo con cargo fmt. Puedes ejecutar 'cargo fmt --all' para estandarizar."
    } else {
        Write-Success "Formato de codigo correcto."
    }
}

function Invoke-Clippy($data) {
    $scope = if ($data -and $data.Packages) { @($data.Packages | ForEach-Object { "-p"; $_ }) } else { @("--workspace") }
    cargo clippy @scope --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) {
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
    cargo build --profile $BuildProfile --bin vn
    if ($LASTEXITCODE -ne 0) {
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

function Invoke-StdBundle {
    & $script:vnBin std-bundle --std-dir "std" --out $stdBundle
    if ($LASTEXITCODE -ne 0) {
        Write-Failure "No se pudo compilar el bundle std."
        Add-Failure "vn std-bundle"
    } else {
        Write-Success "Bundle std listo."
    }
}

function Invoke-Gate([scriptblock]$command, $failure, $failureName, $success, [switch]$EchoOutput) {
    $out = & $command 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) {
        Write-Failure $failure
        Write-Host $out -ForegroundColor Red
        Add-Failure $failureName
    } elseif ($EchoOutput) {
        Write-Success $out.Trim()
    } else {
        Write-Success $success
    }
}

function Invoke-Corpus {
    Invoke-Gate { & (Join-Path $PSScriptRoot "error-corpus.ps1") -VnBin $script:vnBin } "Corpus de errores en rojo." "Corpus de errores (tests/errors)" "Corpus de errores: todas las fixtures conformes."
}

function Invoke-Examples {
    Invoke-Gate { & (Join-Path $PSScriptRoot "examples-check.ps1") -VnBin $script:vnBin } "Hay ejemplos que no compilan." "Ejemplos (tests/examples, examples, tests/planned)" "Ejemplos: todos compilan."
}

function Invoke-VnLint {
    Invoke-Gate { & $script:vnBin lint --deny-warnings } "El linter encontro problemas en el codigo Varn." "Lint del codigo Varn" "Lint del codigo Varn: sin avisos."
}

function Invoke-VnFmt {
    Invoke-Gate { & $script:vnBin fmt --check } "Hay codigo Varn sin formatear (o que el formateador no puede procesar)." "Formato del codigo Varn" "Formato del codigo Varn: todo conforme a vn fmt."
}

function Invoke-JitBails {
    Invoke-Gate { & (Join-Path $PSScriptRoot "jit-bails.ps1") -VnBin $script:vnBin } "El JIT rechazo funciones que debia compilar." "Bails del JIT" "Bails del JIT: solo los previstos (scripts/jit-bails.allow)."
}

function Invoke-Layers {
    Invoke-Gate { & (Join-Path $PSScriptRoot "layers.ps1") } "Hay dependencias fuera del contrato de capas." "Capas del workspace" "Capas del workspace: solo las dependencias previstas (scripts/layers.allow)."
}

function Invoke-RtLink {
    Invoke-Gate { & (Join-Path $PSScriptRoot "rt-link.ps1") } "El runtime ya no enlaza sin interprete o excede su presupuesto." "Runtime sin interprete" "" -EchoOutput
}

function Run-Quadrant($name, $envVars, $targets, $clean) {
    Write-Host "`n--- Ejecutando Cuadrante: $name ---" -ForegroundColor Yellow
    $prevVars = @{}
    foreach ($k in $envVars.Keys) {
        $prevVars[$k] = [System.Environment]::GetEnvironmentVariable($k, "Process")
        [System.Environment]::SetEnvironmentVariable($k, $envVars[$k], "Process")
    }
    if ($clean) {
        & $script:vnBin cache clean | Out-Null
    }
    $code = 0
    foreach ($target in $targets) {
        $proc = Start-Process -FilePath $script:vnBin -ArgumentList @($VnTestCmd, $target) -NoNewWindow -PassThru -Wait
        if ($proc.ExitCode -ne 0) { $code = $proc.ExitCode }
    }
    foreach ($k in $envVars.Keys) {
        [System.Environment]::SetEnvironmentVariable($k, $prevVars[$k], "Process")
    }
    if ($code -ne 0) {
        Write-Failure "Cuadrante fallido: $name (Exit Code: $code)"
        return $false
    }
    Write-Success "Cuadrante superado: $name"
    return $true
}

function Get-MaxParallelism($count) {
    if ($NoParallel) { return 1 }
    if ($Jobs -gt 0) { return [Math]::Max(1, [Math]::Min($Jobs, $count)) }
    $cpu = 4
    try { $cpu = [Math]::Max(1, [int]$env:NUMBER_OF_PROCESSORS) } catch { $cpu = 4 }
    return [Math]::Min($cpu, $count)
}

function Run-QuadrantsParallel($specs, $targets, $scratchRoot) {
    $failedNames = @()
    $maxPar = Get-MaxParallelism $specs.Count
    if ($maxPar -le 1) {
        foreach ($s in $specs) {
            $ok = Run-Quadrant $s.Name $s.Env $targets $CleanCache
            if (-not $ok) { $failedNames += $s.Name }
        }
        return [PSCustomObject]@{ Failed = $failedNames; ScratchUsed = $false }
    }
    New-Item -ItemType Directory -Force -Path $scratchRoot | Out-Null

    $worker = {
        param($vnBin, $testCmd, $targets, $envList, $workDir, $homeDir, $cacheDir)
        $envVars = @{}
        foreach ($kv in $envList) {
            $eq = $kv.IndexOf("=")
            if ($eq -gt 0) { $envVars[$kv.Substring(0, $eq)] = $kv.Substring($eq + 1) }
        }
        foreach ($k in @("VN_STD", "VN_STD_BUNDLE", "VN_NO_JIT", "VN_JIT_CACHE", "VN_GC_STRESS", "VN_GC_VERIFY", "VN_HOME", "VN_CACHE_DIR")) {
            if (-not $envVars.ContainsKey($k)) {
                [System.Environment]::SetEnvironmentVariable($k, $null, "Process")
            }
        }
        foreach ($k in $envVars.Keys) {
            [System.Environment]::SetEnvironmentVariable($k, $envVars[$k], "Process")
        }
        [System.Environment]::SetEnvironmentVariable("VN_HOME", $homeDir, "Process")
        [System.Environment]::SetEnvironmentVariable("VN_CACHE_DIR", $cacheDir, "Process")
        New-Item -ItemType Directory -Force -Path $workDir | Out-Null
        New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
        Set-Location $workDir
        $code = 0
        $out = ""
        foreach ($target in $targets) {
            $out += & $vnBin $testCmd $target 2>&1 | Out-String
            if ($LASTEXITCODE -ne 0) { $code = $LASTEXITCODE }
        }
        [PSCustomObject]@{ ExitCode = $code; Output = $out }
    }

    Write-Host "Lanzando $($specs.Count) cuadrantes en paralelo (max $maxPar a la vez, scratch: $scratchRoot)..." -ForegroundColor Yellow
    $next = 0
    $tag = 0
    while ($next -lt $specs.Count) {
        $batch = @()
        $n = [Math]::Min($maxPar, ($specs.Count - $next))
        for ($i = 0; $i -lt $n; $i++) {
            $s = $specs[$next]; $next++; $tag++
            $envList = @($s.Env.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" })
            $workDir = Join-Path $scratchRoot "q$tag-work"
            $homeDir = Join-Path $scratchRoot "q$tag-home"
            $cacheDir = Join-Path $homeDir "cache"
            $job = Start-Job -ScriptBlock $worker -ArgumentList @($script:vnBin, $VnTestCmd, $targets, $envList, $workDir, $homeDir, $cacheDir) -Name "verify-q$tag"
            $batch += [PSCustomObject]@{ Job = $job; Spec = $s; Tag = $tag }
            Write-Host "  [job $($job.Id)] $($s.Name)" -ForegroundColor DarkCyan
        }
        Wait-Job -Job ($batch | ForEach-Object { $_.Job }) -Timeout 1200 | Out-Null
        foreach ($b in $batch) {
            $logPath = Join-Path $scratchRoot "q$($b.Tag).log"
            if ($b.Job.State -eq "Running") {
                Stop-Job -Job $b.Job | Out-Null
                Write-Failure "Cuadrante agotado por tiempo (20 min): $($b.Spec.Name)"
                $failedNames += $b.Spec.Name
            } else {
                $r = Receive-Job -Job $b.Job -ErrorAction SilentlyContinue
                if ($r -is [array]) { $r = $r[-1] }
                $text = if ($r -and $r.Output) { [string]$r.Output } else { "" }
                $reason = $b.Job.ChildJobs[0].JobStateInfo.Reason
                if ($reason) { $text += "`n[Job $($b.Job.State)]: $reason" }
                $text | Out-File -FilePath $logPath -Encoding utf8
                $code = if ($r -and $null -ne $r.ExitCode) { [int]$r.ExitCode } else { 1 }
                if ($code -ne 0) {
                    Write-Failure "Cuadrante fallido: $($b.Spec.Name) (Exit Code: $code) -- log: $logPath"
                    Write-Host $text
                    $failedNames += $b.Spec.Name
                } else {
                    Write-Success "Cuadrante superado: $($b.Spec.Name) (log: $logPath)"
                }
            }
            Remove-Job -Job $b.Job -Force
        }
    }
    return [PSCustomObject]@{ Failed = $failedNames; ScratchUsed = $true }
}

function Invoke-Tests($data) {
    $ids = @($data.Quadrants)
    $targets = @($data.Targets)
    $specs = @($ids | Where-Object { $_ -ne "Q5" } | ForEach-Object { $Quadrants[$_] })
    $scratchRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("vn-verify-" + (Get-Date -Format "yyyyMMdd-HHmmss") + "-$PID")
    $result = Run-QuadrantsParallel $specs $targets $scratchRoot
    foreach ($f in $result.Failed) { Add-Failure $f }
    if ($ids -contains "Q5") {
        $q5Env = $Quadrants.Q5.Env.Clone()
        if ($result.ScratchUsed) {
            $q5Env["VN_CACHE_DIR"] = Join-Path $scratchRoot "q1-home\cache"
        }
        $ok = Run-Quadrant $Quadrants.Q5.Name $q5Env $targets $false
        if (-not $ok) { Add-Failure $Quadrants.Q5.Name }
    }
    if ($result.ScratchUsed) {
        if ($result.Failed.Count -eq 0 -and $script:failedSteps.Count -eq 0) {
            Remove-Item -Recurse -Force -Path $scratchRoot -ErrorAction SilentlyContinue
        } else {
            Write-WarningMsg "Scratch de verificacion conservado en: $scratchRoot"
        }
    }
}

function Invoke-Bench {
    $proc = Start-Process -FilePath $script:vnBin -ArgumentList @("bench", "tests/benchmarks/vn/bench_fib.vn", "-v") -NoNewWindow -PassThru -Wait
    if ($proc.ExitCode -ne 0) {
        Write-Failure "El benchmark de estabilidad reporto errores."
        Add-Failure "Benchmark de Estabilidad"
    } else {
        Write-Success "Benchmark de estabilidad completado satisfactoriamente."
    }
}

function Invoke-ReadmeBench {
    try {
        & (Join-Path $PSScriptRoot "update-readme-benchmarks.ps1")
        Write-Success "README.md actualizado con las metricas actuales."
    } catch {
        Write-WarningMsg "No se pudo actualizar la tabla del README: $($_.Exception.Message)"
    }
}

$StepActions = @{
    "cargo-fmt"  = { param($d) Invoke-CargoFmt $d }
    "clippy"     = { param($d) Invoke-Clippy $d }
    "size-audit" = { param($d) Invoke-SizeAudit $d }
    "build"      = { param($d) Invoke-Build }
    "std-bundle" = { param($d) Invoke-StdBundle }
    "corpus"     = { param($d) Invoke-Corpus }
    "examples"   = { param($d) Invoke-Examples }
    "vn-lint"    = { param($d) Invoke-VnLint }
    "vn-fmt"     = { param($d) Invoke-VnFmt }
    "jit-bails"  = { param($d) Invoke-JitBails }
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

$toRun = @($planSteps | Where-Object { $_.Run })
$timings = @()
$index = 0
foreach ($step in $toRun) {
    $index++
    Write-StepHeader "$index/$($toRun.Count): $($step.Title)"
    $before = $script:failedSteps.Count
    $script:stepWarned = $false
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    & $StepActions[$step.Id] $step.Data | Out-Host
    $sw.Stop()
    $status = if ($script:failedSteps.Count -gt $before) { "FAIL" } elseif ($script:stepWarned) { "WARN" } else { "PASS" }
    $timings += [PSCustomObject]@{ Paso = $step.Id; Estado = $status; Segundos = [Math]::Round($sw.Elapsed.TotalSeconds, 1) }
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
