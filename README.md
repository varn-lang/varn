# Varn

**High-level syntax, low-level performance.**

[![CI](https://github.com/varn-lang/varn/actions/workflows/ci.yml/badge.svg)](https://github.com/varn-lang/varn/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Version 0.2.0](https://img.shields.io/badge/version-0.2.0-orange.svg)](Cargo.toml)

Varn is a statically typed programming language with a TypeScript-like surface and its own strict semantics. Source is compiled to register bytecode and runs on a custom VM with a Cranelift JIT. The type the checker sees is the type the runtime executes: no implicit `any`, no hidden coercions, no `undefined`.

```vn
enum Shape { Circle(float), Rect(float, float) }

function area(shape: Shape): float {
    return match (shape) {
        Circle(r) => 3.14159 * r * r,
        Rect(w, h) => w * h,
    }
}

const pair: [int, str] = [1, "a"]
const point: { x: int, y: int } = { x: 10, y: 20 }

print(area(Shape.Rect(2.0, 3.0)))   // 6.0
print(pair[0] + point.x + point.y)  // 31
```

> **Status:** pre-1.0 (`0.2.0`). APIs are unstable by design: a breaking change is accepted when it brings a measurable gain in correctness, determinism or simplicity.

## Why Varn

- **Static from end to end.** The checker's type flows into the typed IR, the bytecode and the JIT. `dynamic` exists, but only at explicit, cast-guarded boundaries.
- **TypeScript's syntax, Varn's semantics.** Records are `{ x: 1 }` and compare by value; a `struct` is a named value, a `class` a reference, an `interface` a contract. Tuples are `[a, b]` against a tuple type and compare by value; otherwise `[x]` is an array. Parentheses only group. No magic trailing comma, no unit `()`.
- **Explicit nulls and errors.** `T?`, `?.`, `??` and flow-sensitive narrowing. Typed `try`/`catch`/`finally`, plus a `try` operator over `Result`, `Option` and nullables.
- **Dependencies get no authority you did not give them.** A package cannot touch files, the network, the environment, processes, FFI or windows unless your `vn.toml` grants it; this is checked when compiling, with nothing to annotate.
- **Controlled low level.** Deno-style host permissions for the whole process (`--sandbox`, `--allow-read/write/net/env/ffi/ui`), real tasks, `@parallel` functions that run in their own worker, and `Regex` as a language type.

## Features

- **Types:** fixed-width primitives (`int`, `float`, `str`, `bool`, ...), unions, tuples, records, enums with payloads, exhaustive `match` with guards, generics with variance.
- **Objects:** classes, inheritance, abstract classes, primary constructors, immutable `struct`s with structural equality, interfaces, extensions, and the `@pure` decorator.
- **Concurrency:** `async`/`await`, generators and async generators, `Task`, `TaskGroup`, channels, and `@parallel` functions that run on OS threads.
- **Standard library:** `fs`, `http`, `ws`, `net`, `sqlite`, `crypto`, `encoding` (JSON, CSV, TOML, msgpack, ...), `time`, `task`, `signals`, `test`, `gpu`, `ui`.
- **Tooling:** language server (LSP), debug adapter (DAP), formatter, package manager, phase-by-phase inspection with `vn debug`, and `vn test`.

## Getting started

Install a prebuilt release (checksum-verified):

```powershell
# Windows
irm https://raw.githubusercontent.com/varn-lang/varn/main/scripts/install-release.ps1 | iex
```

```bash
# Linux
curl -fsSL https://raw.githubusercontent.com/varn-lang/varn/main/scripts/install.sh | sh
```

Or build from source. You need [Rust](https://rustup.rs); the exact toolchain is pinned in `rust-toolchain.toml` and rustup installs it automatically.

```bash
git clone https://github.com/varn-lang/varn
cd varn
cargo build --profile quick --bin vn
```

Create `hello.vn`:

```vn
const name: str = "Varn"
print(`Hello, ${name}!`)
```

Then run, check and inspect it:

```bash
./target/quick/vn run hello.vn
./target/quick/vn check hello.vn
./target/quick/vn inspect phases -p bytecode hello.vn
```

See the [getting started guide](https://varn.twwk.cc/guias/primeros-pasos/) and the [installation guide](https://varn.twwk.cc/guias/instalacion/) for build profiles and platform notes.

## The `vn` CLI

`run`, `check`, `eval`, `repl`, `bench`, `debug`, `build`, `test`, `task`, `fmt`, `lint`, `pkg`, `init`, `doctor`, `cache`, `lsp`, `completions`, `explain`, `dap`, `seal`.

The full reference, including environment variables (`VN_*`, `VN_NO_JIT`, `VN_STD`, `VN_CACHE_DIR`), is in the [CLI guide](https://varn.twwk.cc/guias/cli/).

## How it works

```text
text → tokens → AST → check → typed TIR → SSA → passes → bytecode → VM ⇄ JIT (Cranelift)
```

The compiler is a Cargo workspace of 24 crates (`vn-lexer`, `vn-parser`, `vn-checker`, `vn-emit`, `vn-compiler`, `vn-vm`, `vn-jit`, `vn-builtins`, `vn-lsp`, ...). Each phase produces an immutable artifact consumed by the next, and dependencies flow in a single direction. Compilation is deterministic: the same source always yields the same bytecode.

Read more in the [architecture overview](https://varn.twwk.cc/arquitectura/architecture/).

## Performance

How Varn compares with Bun and Node on the same workloads. The table below is regenerated by `scripts/verify.ps1` (full run) or by hand with `scripts/update-readme-benchmarks.ps1`, so it always reflects the latest measurement.

<!-- BENCHMARKS:START -->
_Generated by `scripts/verify.ps1` on 2026-11-28 from commit `a2f44f95c`. Median of 7 runs (2 warmup), release build._

Varn is the fastest runtime in **10 of 14** comparable workloads (steady-state time, i.e. process time minus runtime startup).

| Benchmark | Varn (ms) | Bun (ms) | Node (ms) | Varn vs. best rival |
|---|--:|--:|--:|---|
| `class_fields` | `0.0` | 6.6 | 18.3 | — |
| `collection_pipeline` | `11.3` | 31.3 | 60.5 | 2.77x faster |
| `csv_etl` | `18.7` | 23.6 | 35.9 | 1.26x faster |
| `csv_pipeline` | 134.3 | `104.5` | 129.0 | 1.28x slower |
| `dto` | `12.1` | 28.7 | 42.1 | 2.37x faster |
| `fib` | `34.0` | 38.2 | 84.2 | 1.12x faster |
| `gc_alloc` | `25.8` | 57.3 | 75.0 | 2.22x faster |
| `generator` | `10.1` | 12.5 | 14.7 | 1.24x faster |
| `http_routing` | 176.5 | `105.7` | 133.6 | 1.67x slower |
| `json_api_payloads` | `13.3` | 21.7 | 40.1 | 1.63x faster |
| `json_native` | 35.4 | `30.5` | 37.5 | 1.16x slower |
| `json_pure` | 298.8 | 295.0 | 325.9 | tie (within noise) |
| `matrix` | `7.3` | 10.3 | 28.0 | 1.41x faster |
| `new_retained` | `5.9` | 18.5 | 28.8 | 3.14x faster |
| `str_ops` | `75.2` | 114.7 | 85.9 | 1.14x faster |

**Test hardware**

| | |
|---|---|
| CPU | Intel(R) Core(TM) Ultra 7 255H |
| Cores | 16 cores / 16 threads |
| Memory | 31 GB |
| OS | Microsoft Windows 10.0.26300 |
| Runtimes | Varn `0.1.0`, Bun `1.4.4`, Node `v26.13.0` |

Times are steady-state medians (process time minus runtime startup); the fastest time in each row is highlighted. A row only counts when every runtime prints the same checksum; rows that do not are listed as `output mismatch` and carry no timings. A tie means the steady-state difference is under 5% or inside the run-to-run range. Methodology and caveats: [`tests/benchmarks/README.md`](tests/benchmarks/README.md).
<!-- BENCHMARKS:END -->

## Documentation

The documentation site is currently written in Spanish; an English version is planned.

| To | Read |
|---|---|
| Learn the language | [Language guide](https://varn.twwk.cc/lenguaje/indice/) and [grammar](https://varn.twwk.cc/lenguaje/grammar/) |
| Use the CLI | [CLI reference](https://varn.twwk.cc/guias/cli/), [phase inspection](https://varn.twwk.cc/guias/inspeccion/) |
| Use the standard library | [Standard library](https://varn.twwk.cc/lenguaje/standard-library/), [std architecture](https://varn.twwk.cc/arquitectura/stdlib-architecture/) |
| Understand the compiler and runtime | [Architecture](https://varn.twwk.cc/arquitectura/indice/) |
| See what is next | [Roadmap](https://varn.twwk.cc/guias/roadmap/) |

If a document contradicts the code, the code wins.

## Contributing

Contributions are welcome. Start with [`CONTRIBUTING.md`](CONTRIBUTING.md), and see [`GOVERNANCE.md`](GOVERNANCE.md) and [`SECURITY.md`](SECURITY.md) for how decisions are made and how to report vulnerabilities.

The canonical test is the integration suite, `vn test "tests/*.test.vn"`, not `cargo test`:

```powershell
.\scripts\verify.ps1 -Quick   # iteration: quick build + one quadrant
.\scripts\verify.ps1 -Fast    # before committing: fmt + clippy + release + 5 quadrants
```

The quadrants run the suite against the `std/` tree with JIT and interpreter (`VN_NO_JIT=1`), against the sealed binary that is shipped (`vn seal`), under GC stress and with JIT cache verification.

## License

Apache-2.0. See [`LICENSE`](LICENSE).
