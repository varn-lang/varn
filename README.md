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

- **Static from end to end.** The checker's type flows into the typed IR, the bytecode and the JIT. `unknown` exists, but only at explicit, cast-guarded boundaries.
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
irm https://varn.twwk.cc/install.ps1 | iex
```

```bash
# Linux
curl -fsSL https://varn.twwk.cc/install.sh | sh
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
_Generated by `scripts/verify.ps1` on 2026-12-18 from commit `ee3e8b156`. Median of 10 runs (3 warmup), release build._

Varn is the fastest runtime in **2 of 15** comparable workloads (steady-state time, i.e. process time minus runtime startup).

| Benchmark | Varn (ms) | Bun (ms) | Node (ms) | Varn vs. best rival |
|---|--:|--:|--:|---|
| `class_fields` | 3.6 | 2.4 | 11.0 | tied [0.34-1.33x] |
| `collection_pipeline` | 19.3 | 20.8 | 28.1 | tied [0.90-1.19x] |
| `csv_etl` | 15.2 | 14.7 | 24.6 | tied [0.91-1.02x] |
| `csv_pipeline` | 56.2 | 60.6 | 76.9 | tied [0.84-1.11x] |
| `dto` | `14.1` | 16.2 | 27.7 | 1.15x faster [1.09-1.23] |
| `fib` | 29.6 | 30.5 | 53.0 | tied [0.79-1.09x] |
| `gc_alloc` | `25.3` | 39.9 | 34.9 | 1.41x faster [1.26-1.74] |
| `generator` | 10.3 | `4.8` | 9.5 | 2.13x slower [1.49-2.70] |
| `http_routing` | 148.0 | `104.6` | 129.7 | 1.41x slower [1.35-1.47] |
| `import_encoding` | 0.5 | `0.0` | 11.1 | — |
| `import_time` | 0.9 | `0.0` | `0.0` | — |
| `json_api_payloads` | 22.9 | `12.2` | 16.9 | 1.85x slower [1.30-2.27] |
| `json_native` | 20.3 | 19.9 | 21.1 | tied [0.57-1.21x] |
| `json_pure` | 210.7 | 207.0 | 239.6 | tied [0.87-1.04x] |
| `matrix` | 11.3 | `6.3` | 9.8 | 1.79x slower [1.45-2.50] |
| `new_retained` | 8.1 | 10.0 | 19.2 | tied [0.99-1.37x] |
| `str_ops` | 44.6 | 68.4 | 49.6 | tied [0.81-1.53x] |

**Test hardware**

| | |
|---|---|
| CPU | Intel(R) Core(TM) Ultra 7 255H |
| Cores | 16 cores / 16 threads |
| Memory | 31 GB |
| OS | Microsoft Windows 10.0.26300 |
| Runtimes | Varn `0.2.0`, Bun `1.4.4`, Node `v26.13.0` |

Times are medians of process time minus runtime startup; Varn compiles on every run, without its persisted machine-code cache, as Bun and Node do. The fastest time in each row is highlighted. A row only counts when every runtime prints the same checksum; rows that do not are listed as `output mismatch` and carry no timings. A tie means the difference is under 5% or the middle halves of the two sets of runs overlap. Methodology and caveats: [`tests/benchmarks/README.md`](tests/benchmarks/README.md).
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
