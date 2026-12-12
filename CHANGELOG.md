# Changelog

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/).
Versionado: ver [estabilidad y versionado](https://varn.twwk.cc/guias/estabilidad/).

## [Unreleased]

### Changed (incompatible)

- `vn build` compiles for `x86-64-v2` by default (SSE4.2 and POPCNT, present in every x86-64 processor since 2009) and takes `--cpu baseline|x86-64-v2|x86-64-v3`. The level travels in the program, which refuses to start on a processor that lacks it. `--cpu` other than `baseline` is an error for AArch64 targets.
- `Math.round`, `min`, `max`, `pow`, `sin`, `cos`, `tan`, `log` and `exp` on floats run in compiled code without going through the generic intrinsic path.
- A standard library module only declares: loading it runs no code. Sealing the std image rejects a `std`, `core` or `runtime` module with a top-level statement, a destructuring declaration, a user decorator, a non-trivial class heritage, or an initializer that is not a literal, a function, a literal aggregate, `new Map`/`new Set` of those, or a struct without constructor built from literals. Values that were computed at load time are now computed where they are used: `logger` is `logger()` in `std:log`, `SEP` and `DELIMITER` are `sep()` and `delimiter()` in `std:path` (and `Path`), and `Theme` is `theme()` in `std:ui`.
- `import { X } from "std:barrel"` links to the module that declares `X`: sibling modules the program never uses are not loaded.
- `std:error` no longer registers its classes on load; the typed errors that natives throw are resolved from the loaded `std:error` module.
- The sealed std image is read lazily: the executable carries a directory with its own checksum and one checksummed block per module, plus a precomputed snapshot of the `core` interfaces; a module is read from the executable the first time it is used. The `runtime:*` declarations are part of the image with their interface already analyzed.

## [0.2.0] - 2026-12-09

### Changed (incompatible)

- A record always has every field of its type: an omitted optional field is `null` in a literal and in a decoded document (`Json.stringify` writes it), and `as` rejects an object that lacks a field instead of accepting it.
- A CSV `delimiter` must be one ASCII character other than a quote or a line break. It used to take the first byte of whatever was given.
- The `vn-shadow` launcher and `VN_SHADOW_TARGET` are gone: an editor that must not lock `vn.exe` on Windows runs the language server from its own copy, as the VS Code extension and vn-mcp do.
- The standard library travels inside the executable: `vn seal --out <exe>` replaces `vn std-bundle`, the `embed-std` feature and `VN_STD_BUNDLE`, and `@embedded` is now `@sealed`. Its location is explicit, in this order: `--std <dir|@sealed>`, `VN_STD`, `std` in `vn.toml`, the sealed image. `vn` no longer searches parent folders for a `std/` directory, and a path that is not a directory is an error.
- `vn build` only produces self-contained programs: the `.vnc` bytecode output and `--emit` are gone, and `vn run`, `vn check` and `vn bench` no longer take compiled files. Varn writes two extensions: `.vn` sources and `.vna` artifacts (cache entries and std images).
- The CLI surface is regrouped. `vn eval CODE` is `vn run -e CODE`; `vn debug` is `vn inspect phases` (with `vn inspect list` and `vn inspect natives` for `--list-phases` and `--natives`); `vn view machine|clif` is `vn inspect machine|clif`; `vn bench --profile*` is `vn profile` (`--hz`, `--out`, `--min-clif-coverage`); `vn build --format` is `--emit`; `vn pkg doctor` is `vn pkg verify`; `vn pkg clean` is gone (it duplicated `vn cache clean`); `vn run --compare-tiers` is the hidden `vn compare-tiers`. A file or `-e` is required by `run`, `bench`, `profile` and `inspect phases`, and `--max-regression` requires `--baseline`, both enforced by the parser.
- A first argument that is not a subcommand runs as a script only when it ends in `.vn` or is an existing file; otherwise it is a usage error that suggests the closest subcommand.
- `vn build` names its output kind `--format` (`bytecode` or `program`) and takes the platform separately with `--platform <triple>` (default: the machine running `vn`). `--target exe` and `--target native` are gone; the native backend that only printed integers and its `vn-rt` library are removed. A program is the `vn-aot-*` runtime for its platform with the compiled program attached; the runtime is chosen by the native modules the program uses and the program denies every permission that no `--allow-*` flag grants.
- Crates, environment variables, the manifest and the lockfile are named for the `vn` program: the crates are `vn-*` (`crates/vn-core`, `vn_core`), the variables are `VN_*` (`VN_NO_JIT`, `VN_STD`, `VN_CACHE_DIR`), the manifest is `vn.toml` and the lockfile `vn.lock`, and the language server's commands are `vn.*` with `vn` as its language id, configuration section and diagnostic source.
- `+` needs two strings or two numbers: `"n=" + n` is `VN3010`, use a template literal (`` `n=${n}` ``).
- `x as T` between unrelated types is `VN3014`. Unions, arrays, numbers and int enums keep working; a conversion out of a generic `T` goes through `dynamic`.
- `this` outside a class, enum or extension is `VN4115`.
- Interface properties need a type annotation.
- `get`/`set` accessors in object literals are a syntax error: declare a class (RFC 0001).
- Calling a value whose interface declares no call signature is `VN3003`.
- The right operand of `in` cannot be a scalar.
- Reading a property of an `int`, `float` or `bool` at runtime is an error instead of `null`.

- The manifest is `vn.toml` only, in one flat shape. `[package]` and `[project]` are gone and an unknown key is an error. `vn init` writes the flat form.
- `vn build --native` is gone: use `--target native` (`--target` is now `bytecode`, `exe` or `native`).
- `vn` is always built with the language server, the debug adapter and the package manager; the `lsp`, `dap` and `pm` features no longer exist.
- `VN_DEBUG_OPS` is replaced by `vn debug --natives`.
- A path given to `vn fmt` that does not exist is an error, and a standalone executable whose trailer cannot be read is an error instead of starting the normal CLI.
- The std image has a `templates` section per module; images built by an earlier binary are rebuilt.
- `vn pkg` installs dependencies in alphabetical order and reports an unreadable dependency manifest instead of skipping its dependencies.
- `vn fmt` and `vn test` fail on a path that does not exist, and `vn fmt` fails on a directory it cannot read.
- `vn.toml` accepts `description`, `license`, `repository`, `homepage`, `authors` and `keywords` besides the fields listed in the CLI reference; every other unknown key is an error.
- `vn debug`, `vn eval`, `vn repl` and `vn test` accept the same `--allow-*` and `--sandbox` flags as `vn run`, and a bad `--phase` spec exits with the usage code.
- A user decorator on an `async` function must return a `Task` (a sync wrapper breaks `await`): `VN4401`.
- A user decorator on an abstract member is an error (nothing to wrap; use a metadata decorator): `VN2013`.
- A builtin decorator shadowed by a same-named binding in scope is an error (builtins always win in decorator position): `VN2013`.

### Added

- Imported functions are linked at compile time. A module is compiled before the modules that import it and publishes inline packages: small self-contained exported functions (no classes, closures, `this` or mutable module state), the helpers they call, and exported constants with a literal value. An importer calls such a function directly, so the compiler can inline it, and reads such a constant as its literal. A module whose top level only assigns literals and whose imports are all linked this way is not loaded. `std` modules publish their packages in `std.vna`.
- `@decodes("<op>")` in a native contract declares the typed variant of a native function (`runtime:json`, `parse$`); a `std` function that only forwards to a native, as a `return` or as a bare call statement, is resolved to that native at the call site.
- `vn debug` renders the machine code and the Cranelift IR of a module with the source line of each instruction, and reports when the VM would compile each function; the language server adds the `vn.showMachineCode` and `vn.showClif` commands and a View Machine Code lens.
- `[fmt]` and `[test]` sections in `vn.toml` with `include`/`exclude` patterns for the files `vn fmt` and `vn test` visit; `vn bench` accepts the permission flags.
- `vn task`: run the command lines declared under `[tasks]` in `vn.toml`.
- `vn build --target exe`: a self-contained executable made of the running `vn`, the std image it uses and the compiled module graph.
- `.env` files and the `std` key of `vn.toml` come from the project of the file or directory the command receives, not from the working directory; `vn pkg` works on the project that owns the installed packages, and an invalid `vn.toml` in an ancestor directory is an error that names the file.
- `vn check` takes any number of files and directories (none: the `main` of `vn.toml`) and type-checks each one with all its dependencies without generating code; emission errors only show up in `vn run` and `vn build`.
- `.vn/.env`, the file `vn init` creates, is now read with the other `.env` files.

### Performance

- Typed `Json.parse<T>` parses straight into the declared type; JSON objects are parsed by predicting the cached shape of the previous one; floats with up to four decimals are written without `ryu`.
- `new Map`, `new Set`, `new Array` and map literals are built through native constructor operations or in place; functions imported from native modules are called by operation id.
- Frameless self-calls keep depth and stack floor in registers; call arguments are computed straight into the call window; comparisons against an immediate have their own opcodes.
- A native callback into a compiled closure goes through a host thunk, and `instanceof` answers an instance of exactly the class without walking the registry.
- `Array.sort` checks the comparator contract against each element once before sorting, not on every comparison; a comparator that rejects an element now fails before the first comparison.

### Fixed

- A `/=` where a value is expected is a regex, every letter after a regex literal is a flag, and a repeated flag is an error.
- Reserved words used as keys or values, and `null`, get the semantic tokens of an identifier and a number in the language server.
- `implements` of a generic class is checked structurally: `class C implements Box<int>` with `get(): str` is `VN4117`.
- Hovering a member of a generic class declared in another module no longer panics the language server.
- `using a = x, b = y` binds both declarators.
- A `match` guard such as `n if ok =>` no longer reads `ok =>` as an arrow function.
- `x is T` is typed `bool` and `(a, b)` takes the type of `b`; both were `dynamic`.

### Removed

- The global `console` namespace is gone: it was declared with no implementation. `print` and `debug` are the global output functions.
- The public documentation left this repo: guides, language reference and architecture now live at <https://varn.twwk.cc/> (source: `varn-lang/docs`). `docs/` keeps only `decisions/`, `dev/` and `superpowers/` (internal record).

## [0.1.0] - 2026-09-12

Primera versión etiquetada.
