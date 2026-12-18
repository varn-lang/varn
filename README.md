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
_Generated by `scripts/verify.ps1` on 2026-12-18 from commit `13c5787d0`. Median of 10 runs (3 warmup), release build._

Varn is the fastest runtime in **4 of 15** comparable workloads (steady-state time, i.e. process time minus runtime startup).

| Benchmark | Varn (ms) | Bun (ms) | Node (ms) | Varn vs. best rival |
|---|--:|--:|--:|---|
| `class_fields` | 4.4 | `1.3` | 9.2 | 3.33x slower [1.96-7.14] |
| `collection_pipeline` | `19.2` | 21.9 | 27.2 | 1.14x faster [1.02-1.21] |
| `csv_etl` | 15.5 | 19.2 | 23.3 | tied [0.87-1.50x] |
| `csv_pipeline` | 51.8 | 59.0 | 70.4 | tied [0.89-1.19x] |
| `dto` | `12.4` | 16.4 | 24.6 | 1.28x faster [1.08-1.73] |
| `fib` | 30.0 | 31.4 | 52.6 | tied [0.88-1.10x] |
| `gc_alloc` | `25.7` | 41.2 | 43.2 | 1.58x faster [1.47-1.78] |
| `generator` | 15.4 | 6.3 | 19.5 | tied [0.12-1.36x] |
| `http_routing` | 126.6 | `103.5` | 127.3 | 1.22x slower [1.18-1.27] |
| `import_encoding` | 5.1 | `0.0` | `0.0` | — |
| `import_time` | 2.9 | `0.0` | 5.5 | — |
| `json_api_payloads` | 18.7 | 13.7 | 26.2 | tied [0.51-1.22x] |
| `json_native` | 19.0 | 20.3 | 22.9 | tied [0.96-1.11x] |
| `json_pure` | 209.3 | 212.8 | 242.4 | tied [0.99-1.04x] |
| `matrix` | 11.3 | `6.4` | 10.7 | 1.82x slower [1.19-2.50] |
| `new_retained` | 8.3 | 11.5 | 16.4 | tied [0.85-1.82x] |
| `str_ops` | `44.2` | 68.1 | 50.7 | 1.14x faster [1.02-1.17] |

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
