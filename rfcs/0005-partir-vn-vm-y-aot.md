# RFC 0005: partir `vn-vm` en runtime e intérprete, registro de natives por grupos y binarios AOT

- Estado: implementado salvo C4 y C5 (2026-11-28). Desvios respecto del plan: el proveedor de natives es un registro único de proceso (`install_native_provider`) y no un campo del `Engine`; los contratos `.vn` viajan con la implementación de cada crate `vn-native-*` y `build.rs` de `vn-builtins` los recorre; el AOT embebe todos los módulos alcanzables (incluido `std`) en el bundle y no necesita la imagen de `std`; `vn-machine` y `vn-aot-rt` no estaban en el plan.
- Fecha: 2026-11-28
- Continúa la Fase 0 del AOT ya integrada en `main` (ids de natives estables, grafo de módulos determinista, `JitHelpers::abi_identity`, bails reducidos).
- Alcance: refactor de arquitectura de `vn-vm`, `vn-jit`, `vn-builtins` y `vn-cli`. Ninguna sintaxis ni semántica del lenguaje cambia.

## Resumen

Hoy `vn build --target exe` copia el `vn.exe` entero (31 MB) y le añade la imagen de `std` (2,4 MB) y el programa en bytecode: 34 MB para un programa que imprime una línea. `--target native` es un prototipo que solo sabe imprimir enteros, booleanos y cadenas y falla con cualquier `import`.

Este RFC propone, por este orden de beneficio:

1. **Partir los natives pesados** (red, SQLite, compresión, UI, GPU, FFI) en crates enlazables por separado y un registro por grupos. Es lo que de verdad reduce el binario.
2. **Partir `vn-vm`** en un runtime sin intérprete (`vn-vm`) y un crate de intérprete (`vn-interp`). Es lo que permite un binario sin el bucle de opcodes.
3. **Partir `vn-jit`** en la imagen de código instalable (`vn-jit-image`) y el lowering con Cranelift (`vn-jit`), e introducir un trait de tiering. Es lo que permite un binario sin Cranelift.
4. **AOT con imágenes**: `--target exe` embebe las `CodeImage` de todos los protos y un stub mínimo las instala al arrancar.
5. **Diferido**: objeto estático con `.text` real y linker del sistema.

Importante: partir `vn-vm` por sí solo no reduce casi nada los 34 MB. El peso no está en `vn-vm`.

## Mediciones que motivan el plan (2026-11-28, Windows, build `release`)

| Caso | Mediana |
|---|---|
| `vn --version` | 32 ms |
| `vn run` de un hello | 48 ms |
| `exe` generado de un hello | 44 ms |
| `whoami` de Windows (suelo del sistema operativo) | ~29 ms |
| primera ejecución de un `exe` recién generado | ~1,9 s (probable escaneo del antivirus sobre 34 MB) |

- El arranque ya está cerca del suelo del sistema operativo. Una caché de código embebida no mejora el arranque: con `VN_JIT_CACHE=on` en caliente, desactivada y `VN_NO_JIT=1` el tiempo es el mismo (~125 ms en una carga pequeña medida desde bash, que añade ~70 ms propios y no es comparable con la tabla anterior).
- La ganancia de un binario nativo es **el tamaño**: distribución, primera ejecución y memoria. No el arranque ni la velocidad pico (el AOT comparte lowering e ICs con el JIT).
- `vn.exe` pesa 32,7 MB. `dist/std.vna` pesa 2,4 MB.
- Atribución de tamaño: **sin medir**. Los rlibs más grandes en `target/release/deps` son `ash`, `cranelift_codegen`, `windows`, `naga`, `vn_lsp` y `gen_lsp_types`, lo que apunta a UI/GPU (wgpu), Cranelift y el LSP. El paso A0 la mide de verdad. El intento de instalar `cargo-bloat` fue bloqueado por el clasificador de permisos; usar un mapa del linker (`/MAP`) o pedir permiso para instalarlo.

## Estado actual (verificado en el código)

### El AOT de juguete

`crates/vn-jit/src/aot/{mod,emit,link}.rs` (660 líneas) y `crates/vn-rt/src/lib.rs` (82 líneas): emite una sola función `_vn_main` desde un `FunctionProto`, solo imprime int/bool/str, falla con `LoadModule is not supported by the native backend` y exige `vn_rt.lib` junto a `vn.exe`. El smoke `build-native-links-and-runs` se salta en silencio si falta la librería.

### `--target exe`

`crates/vn-cli/src/commands/build.rs::build_exe` + `crates/vn-cli/src/standalone.rs`: copia `current_exe`, añade imagen de `std`, el grafo serializado (postcard) y un trailer de 20 bytes con `MAGIC_VEXE`. Al arrancar, `standalone::detect()` lee el trailer y ejecuta con `CapabilitySet::allow_all()` (a decidir, ver decisiones).

### Cómo baja hoy el JIT

- `vn-vm/src/jit/tiering.rs`: `hot_jit_fn`, `compile_jit`, `osr_jit_fn`. Umbrales `tier_loop`=1 y `tier_straight`=128.
- `vn-vm/src/jit/code_cache.rs::compile` es el único punto por el que pasa toda compilación. Clave: `fingerprint(postcard(proto) + helpers.abi_identity() + osr)`. Hay una caché de disco (`CodeStore`) en `vn-cli/src/code_store.rs`.
- `vn-jit/src/clif/lower.rs`: `CodeImage` (serializable con serde; `code`, `call_relocs` rel32 intra-imagen, `abs_relocs: (offset, AbsSym)`, `natives`, `safepoints`, `locations`, `activation`, `frameless`). `install()` hace mmap, copia, parchea y marca ejecutable. Hoy está bajo `#[cfg(feature = "clif")]` junto con Cranelift.
- `AbsSym` (`clif/reloc.rs`): `Helper(ordinal)`, `Literal(i)`, `Shape(i)`, `Native(i)`, `Epoch`. Se materializan con `movabs` y un reloc `Abs8` parcheado en `install`. `Resolver::resolve` calcula el valor.
- El lowering necesita constantes resueltas (`resolve_constants(proto, heap)` en `vn-vm/src/exec/calls/mod.rs`, pura salvo por un `Heap`) y shapes (`FunctionProto::resolved_shape`, derivado de forma determinista de la pool). Por tanto compilar un proto no exige ejecutar el programa: basta un `Heap` efímero.
- Los módulos de `std` **no** van en el grafo del programa (un programa que importa `std:io` produce un `.vnc` de 1 KB). Se cargan en runtime desde la imagen de `std`. Un AOT que cubra `std` debe recorrer `import_layouts` y compilar los protos alcanzables.
- Async y generadores: `osr_jit_fn` compila **una imagen completa por punto de reanudación** de forma perezosa (`ssa.is_resume_entry`). Un AOT debe enumerarlas.
- Los gates de tiering que quedan: `SIZE_GATE_WORDS = 8192` (política del tier JIT, `vn-jit/src/clif/lower.rs::gate_reason`). `scripts/jit-bails.allow` solo permite `large-module-compiles.test.vn|<module>`.

### Dependencias de `vn-vm` (≈35 k líneas, un crate)

**Estado/runtime (se queda abajo)**
- Valores y montón: `heap/*` (~4,5 k), `value.rs`, `strbuf.rs`, `heap_array.rs`, `heap_str_alloc.rs`, `task/*`, `gc_report.rs`, `gc_trace.rs`.
- Frames: `frame*.rs`, `closure.rs`, `generator.rs`, `globals/`, `linker.rs`.
- `ExecCtx`: `exec/ctx*.rs` (`ctx_gc`, `ctx_modules`, `ctx_tasks`).
- Semántica compartida: `exec/{arith,compare,props,calls,class,collections,conform,contract,convert,exceptions,frame_ctrl,strings,...}`.
- Host: `exec/host/*` (impl `NativeCtx for ExecCtx`).
- Planificador: `exec/scheduler/*`.
- JIT del lado runtime: `exec/jit_helpers/*` (~120 `extern "C"`), `jit/{table_build,frame_layout,call_layout}.rs`, `clif_link.rs`, `arch/*` (setjmp).
- Herramientas: `cpu_profile/*`, `alloc_profile.rs`, `profile.rs`.

**Intérprete (sube a `vn-interp`)**
- `exec/dispatch/*` (≈7,8 k líneas por `wc`), con el bucle `run_until_inner_raw` y los `ops_*`.
- `debug.rs::check_break`, el conteo de opcodes y los campos `debug_*` de `ExecCtx`.
- Mezclados en `dispatch` pero que **no** son intérprete: `frame_entry.rs` (90), `jit_frame.rs` (188) y `returns.rs` (61, con `complete_return`). Son el protocolo de frames del JIT (setjmp/longjmp, `jit_error_flag`, OSR) y pertenecen al runtime. El intérprete solo debe aportar la rama `Entry::Interpret`.

### Aristas runtime→intérprete que impiden partir

| # | Arista | Dónde |
|---|---|---|
| E1 | `run` / `run_until` / `run_until_inner` (`exec/dispatch/mod.rs:31-49`) | `exec/jit_helpers/calls_static.rs:30` (`hand_off`); `jit_helpers/suspend.rs:140` (`run_entered`, await); `jit_helpers/props.rs:79` (setter); `generator.rs:~191` (`run_generator`, que llama `jit_helpers/generators.rs:36`); `exec/host/isolates.rs:24,94,125` (`invoke`, `await_call`); `exec/ctx_modules.rs:265` (evaluar módulo); `exec/scheduler/drive.rs` (`run_task` → `ctx.run()`); `vm.rs:~70` (`Vm::run`); `exec/host/isolate_spawn.rs:109` |
| E2 | 15 `impl ExecCtx` definidos en `dispatch/reg_ops/*` pero usados por el JIT | `call_method`, `call_native_method`, `invoke_slot_slow`, `invoke_super_slot_slow`, `invoke_vm_method_fast` (method_calls/*); `exec_array_{push,length,extend}`, `exec_bytes_length`, `exec_str_length`, `exec_object_rest`, `exec_spawn` (misc_ops.rs); `exec_set_property_reg` (set_property.rs); `get_property_value` (get_property.rs); `enum_variant_template` (enum_ops.rs) |
| E3 | `clif_link::CtxGuard::enter` (thread-local `CURRENT_CTX` / `CURRENT_EPOCH`) está dentro de `run_until_inner` (`dispatch/mod.rs:45`) | pertenece al runtime |
| E4 | Protocolo de frames JIT dentro de dispatch: `frame_entry::enter` → `jit_frame::run_compiled_frame` → `complete_return`, `exceptions::dispatch_to_handler` | decide Interpret / JIT / OSR por frame |
| E5 | `debug.rs::check_break` (`dispatch/mod.rs:73`) y `debug::drive_main` (lo llama `vn-runtime/src/execute.rs:65` para **toda** ejecución, no solo depuración) | |
| E6 | Tiering: `jit/tiering.rs` lo llaman `frame_entry.rs`, `generator.rs::generator_entry` y `jit_helpers/calls_static.rs::direct_entry`; arrastra `jit/code_cache.rs` → `vn_jit::compile/lower` (Cranelift) | |

### `ExecCtx` (`exec/ctx.rs`, `#[repr(C)]`, ~50 campos)

Casi todo es estado compartido que usa el JIT (`jit_*`, `frames`, `stack`, `heap`, `globals`, `try_handlers`, `stage`, `pending_*`, `osr_request`). Solo son del intérprete `opcode_counts`, `debug_breaks`, `debug_step` y `debug_skip`. `jit/table_build.rs` usa `offset_of!` sobre `ExecCtx`; `validate_jit_safepoint_offsets` protege el layout.

### Dependencias salientes de `vn-vm` hacia `vn-builtins` (~20 sitios)

`exec/contract.rs:126`, `ctx_gc.rs:46`, `ctx_modules.rs:163-212,296`, `ctx_profiling.rs:71,99,133`, `dispatch/ops_native.rs:81`, `jit_helpers/natives.rs:16-18`, `globals/mod.rs:24`, `heap/core.rs:11` y `heap/values.rs:41` (máscara de capability por puntero a función), `jit/table_build.rs:63`, `host/mod.rs:247-248` (`net::driver`, `timer::sleep_task`), `vm.rs:179,209-236`.

`prefill_native_modules` (`vm.rs:~207`) construye **todos** los módulos nativos al arrancar. Contradice cualquier tree-shaking y es un coste de arranque.

### Registro de natives (`vn-builtins`)

- `NATIVE_MODULES` (`modules/mod.rs`) es un `static` único que referencia las ~24 tablas: impide el tree-shaking porque referencia todo de forma incondicional.
- `registry()` (`dispatch/mod.rs`) rellena huecos de una tabla de ids estable generada por `build.rs` (`NATIVE_OP_KEYS`, `native_ids.rs`; Fase 0).
- La feature `runtime` de `vn-builtins` arrastra `vn-ui` (egui, wgpu, winit), `vn-gpu`, rustls, rusqlite (bundled), mio, flate2/tar/zip y libloading.

## Diseño objetivo

```
vn-core, vn-types (+NativeProvider, NativeOpEntry)
   └── vn-jit-image   (CodeImage, Resolver, JitBuffer, install, host_abi/JitHelpers, stack_roots)   [sin Cranelift]
          ├── vn-jit  (lowering Cranelift → CodeImage)                                              [antes: feature clif]
          └── vn-vm   RUNTIME: heap, ExecCtx, scheduler, GC, jit_helpers + tabla, módulos,
                      NativeCtx, FrameDriver (trait) + NativeDriver, Tiering (trait)
                         ├── vn-interp  (exec/dispatch, debug breaks, opcode counts; impl FrameDriver)
                         ├── vn-tier    (JitTiering: Cranelift + code_cache + CtxLinker; impl Tiering)
                         └── vn-aot-rt  (stub binario: vn-vm + NativeDriver + ImageTiering + grupos nativos)
```

`vn-vm` pasa a ser el **runtime**. Los consumidores (`vn-runtime`, `vn-dap`, `vn-cli`, `vn-debug`) siguen importando `vn_vm::{Vm, ExecSettings, ...}`. El intérprete es un crate nuevo que depende de `vn-vm`. `vn-rt` (el staticlib de juguete) se borra al final.

### Trait `FrameDriver` (rompe E1, E3, E4)

```rust
pub trait FrameDriver: Sync {
    unsafe fn run_until(&self, ctx: *mut ExecCtx, depth: usize) -> VmResult<VmValue>;
}
// ExecCtx.driver: &'static dyn FrameDriver ; ExecCtx::run_until delega (una llamada indirecta).
```

- `vn-interp::OpcodeDriver` es hoy `run_until_inner_raw`, **sin cambios**: el bucle sigue fusionado con `'frame_loop`. Usa `frame_entry::enter`, `jit_frame` y `complete_return`, que pasan a ser `pub` en `vn-vm::exec::driver`.
- `vn-vm::NativeDriver` es el mismo bucle sin la rama Interpret (`Entry::Interpret` → error interno "frame sin entrada nativa"). ~150 líneas.
- Alternativa descartada: un trait `run_frame` por frame. Añadiría un prólogo y epílogo de la función gigante del `match` en cada call/ret interpretado. La indirecta por `run_until` solo se paga en cruces nativo→VM (`invoke`, callbacks, await), y su coste es ruido frente a un frame.

### Trait `Tiering` (rompe E6)

```rust
pub trait Tiering: Sync {
    fn compile(&self, closure: &VmClosure, osr: Option<OsrRequest>, s: &ExecSettings) -> Option<JitFn>;
}
```

Un `Engine { driver, tiering, natives }` vive en `ExecCtx` y se copia en `fork_for_task` e `isolate_spawn`. El camino rápido (`jit_fn()`: lectura de `proto.jit_entry` y comparación de época) se queda inline en `vn-vm`; el trait solo se invoca al cruzar el umbral. Implementaciones: `JitTiering` (Cranelift + `code_cache`, en `vn-tier`), `ImageTiering` (AOT: busca la `CodeImage` precompilada por proto/ip e instala) y `NoTiering`. `settings.no_jit` deja de ser una bandera repartida (`frame_entry.rs:55,74`, `generator.rs`) y pasa a elegir `NoTiering` en la composición. La variable de entorno se conserva (Ley 8).

### Trait `NativeProvider` (Ley 1 y 3)

Mover `NativeOpEntry` y `trait NativeProvider` a `vn-types`: `find_entry(op_id)`, `name_by_fn`, `mask_of(entry)`, `build_module(id, ctx)`, `spec_for`, `module_ids`. `vn-vm` deja de depender de `vn-builtins` y recibe `&'static dyn NativeProvider` en `Engine`.

La máscara de capability viaja con el valor: `HeapObj::NativeFn(f, _, mask)` ya la lleva, así que los lookups por puntero (`heap/core.rs:11`, `heap/values.rs:41`) violan la Ley 6. `host/mod.rs:247-248` y `vm.rs:179` (timer y net driver) salen de `vn-vm` hacia un servicio de host en `NativeCtx`.

### Cómo se corta `ExecCtx`

**No se parte el struct**: está `#[repr(C)]` y el JIT usa sus offsets (`table_build.rs`: `heap`, `jit_native_result`, `jit_error_flag`, `frames.pending`, `jit_exit`, `jit_stack_floor`, `globals`). Partirlo añade indirecciones en el camino caliente. Se corta por propiedad del comportamiento:

- El struct y casi todos sus `impl` quedan en `vn-vm`.
- Se añade `engine: &'static Engine`.
- `debug_*` pasan a `Option<Box<DebugSession>>` (solo datos, definido en `vn-vm`). `opcode_counts` se queda como `Option<Rc<…>>`.
- Las `impl` de dispatch sobre `ExecCtx` pasan a un trait de extensión local de `vn-interp` (sin churn en el cuerpo) o a funciones libres. Un `impl X for ExecCtx` solo puede vivir en el crate que define `ExecCtx`.
- Los campos de `ExecCtx` y los ~1035 items `pub(crate)` que dispatch usa pasan a `pub` con `#[doc(hidden)]`. El subconjunto real es menor; contar ~300-400 ediciones de visibilidad, descubiertas con el compilador.

### JIT por target

| Target | Engine | Tiering | Cranelift |
|---|---|---|---|
| `vn` completo | `OpcodeDriver` + `JitTiering` | umbrales actuales (`tier_loop`=1, `tier_straight`=128) | sí |
| `--no-jit` | `OpcodeDriver` + `NoTiering` | — | enlazado, sin uso |
| stub AOT | `NativeDriver` + `ImageTiering` | todas las `CodeImage` precompiladas | **no** |

Requisitos del AOT:

- **Levantar el size gate** (`gate_reason`): el AOT compila todo y el build falla si un proto no compila (sin fallback, Ley 8).
- **Async y generadores**: hay que enumerar las imágenes por punto de reanudación (`ssa.is_resume_entry`, `suspend_live`). Con N awaits eso multiplica el código N veces. Aceptable al principio (N copias, medir); imágenes multi-entrada después si el tamaño lo exige (toca el lowering).
- **Mundo cerrado**: todos los módulos van en `precompiled`; sin `import()` en disco; `try_handlers` vacío (el JIT maneja try/catch nativo; `dispatch_to_handler` sigue como camino de unwind); sin DAP, sin breakpoints, sin profiling por opcode.
- **Partir `vn-jit`** en `vn-jit-image` y `vn-jit` y eliminar la feature `clif` y su reenvío por `vn-vm`/`vn-cli`/`vn-debug`/`vn-runtime`: la arista de crate reemplaza la bandera (Ley 8). Las features se unifican dentro de un mismo `cargo build --workspace`, así que una feature no sirve para "un stub sin Cranelift".

### Registro de natives por grupos

1. **Ids estables**: se mantienen tal cual (`vn-builtins/build.rs` los genera desde los contratos; único dueño). Un módulo no enlazado deja `by_id[id] = None` y el runtime da "módulo nativo X no enlazado". `native_op_table_hash()` fija la versión de la tabla entre compilador y stub.
2. **Grupos**: cada grupo exporta `pub static GROUP: NativeGroup { module_ids, entries }`. `vn-builtins` conserva solo `core` (types, errors, globals, capabilities) más los módulos ligeros (fs, path, process, io, json, csv, math, text, time, reflect, sys, task, testing, error, ws). Las implementaciones pesadas salen a crates propios con solo `vn-types` como dependencia:
   - `vn-native-net` (net 1440 líneas + rustls, webpki-roots, mio, socket2, httparse)
   - `vn-native-sqlite` (213 líneas, rusqlite)
   - `vn-native-compress` (127)
   - `vn-native-ui` (663, `vn-ui`)
   - `vn-native-gpu` (96, `vn-gpu`)
   - `vn-native-ffi` (572, libloading)

   Los contratos `.vn` y la generación de ids no se mueven.
3. **Registro**: el crate de composición llama `Registry::new().with(core::GROUP)...`. `vn-cli` registra todos; el stub AOT registra los requeridos. Desaparece la feature `runtime` de `vn-builtins`.
4. **Declaración por programa**: se deriva, no se escribe a mano. Los `ModuleId::Runtime(..)` del grafo y los `op_id` de `CallNativeOp` forman `required_native_modules: Vec<…>` ordenado (Ley 4) en el artefacto. `vn build` elige el stub que cubra el conjunto o falla si ninguno lo hace. Las capabilities (`--allow-*`) quedan como política ortogonal.
5. `prefill_native_modules` itera solo los módulos registrados; los no puros se construyen de forma perezosa donde ya existe el camino (`ctx_modules.rs:163-212`).

## Secuencia de pasos

Criterio común de cada paso: `main` compila y pasa `scripts\verify.ps1 -Fast` (el completo cuando se toca JIT, VM o parser), más `scripts\layers.ps1`, `scripts\jit-bails.ps1` si se toca JIT, y `xtask compare` antes y después (ruido típico ±5 ms en cargas de 10-20 ms). Cada paso es un commit atómico y reversible (Ley 9).

### Pista A: intérprete (primero invertir aristas dentro del crate, luego mover archivos)

| Paso | Qué | Tamaño y riesgo |
|---|---|---|
| A0 | Línea base: atribución de tamaño de `vn.exe` (`cargo bloat --release --crates` o mapa del linker), `cargo build --timings`, `xtask compare`, tamaño de `vn.exe` y de `hello.exe` (`--target exe`). Se pega en el mensaje del commit. | 0,5 d, sin riesgo |
| A1 | Mover E2 (15 métodos, ~1,5 k líneas) de `dispatch/reg_ops/*` a `exec/ops/`. `git mv` + `mod`. Cero cambio de codegen esperado. | ~12 archivos, 0,5-1 d, bajo |
| A2 | Mover `frame_entry`, `jit_frame`, `returns` (~340 líneas) a `exec/driver/` y hacer `pub` lo que usa el bucle. | 4 archivos, 0,5 d, bajo |
| A3 | Introducir `FrameDriver` y el campo `ExecCtx.driver`. `run`, `run_until` y `run_until_inner` delegan. `OpcodeDriver` envuelve `run_until_inner_raw`. Se inyecta en `ExecCtx::new` y `fork_for_task`. | ~10 sitios, ~150 líneas, 1 d. **Riesgo medio**: medir fib, bucles y callbacks (`array.map`) con intérprete solo |
| A4 | `Option<Box<DebugSession>>` y `Vm::drive` (mover `drive_main`); `debug.rs` queda con `check_break` solo. | ~100 líneas, 0,5 d, bajo |
| A5 | Cortar la arista a builtins (ver pista B1-B2); se puede intercalar. | — |
| A6 | Crear `vn-interp`: `git mv exec/dispatch` + `debug::check_break` + impls como trait de extensión; `Vm::new` recibe el driver; helper `vn_interp::vm(...)`; ajustar consumidores (`vn-runtime`, `vn-dap`, `vn-cli` bench/tester, `vn-debug`: ~25 sitios de import), `scripts/layers.allow` y el `Cargo.toml` del workspace. `jit_helper_table!` no cambia de ruta: `jit_helpers` se queda. | ~60 archivos, ~7,8 k líneas movidas, ~400 ediciones de visibilidad, 3-5 d. **Riesgo mayor del plan**: el bucle de compilación y el rendimiento entre crates |
| A7 | Gate de enlace: binario de prueba que enlaza solo `vn-vm` y `NativeDriver`; script `scripts\rt-link.ps1` que falla si aparecen símbolos del intérprete (`run_until_inner_raw`, ops) o si supera un presupuesto de tamaño; `layers.allow`: `vn-vm` no depende de `vn-interp`. | 150 líneas + script, 1-2 d |

Total pista A: unos 8-12 días de ingeniería. A6 es el único paso con riesgo real de rendimiento.

### Pista B: natives (independiente; ordenada por riesgo)

| Paso | Qué | Tamaño |
|---|---|---|
| B1 | Quitar los lookups por puntero (`heap/core.rs:11`, `heap/values.rs:41`, `jit_helpers/natives.rs`): la máscara viaja con la entrada y el valor. | 0,5-1 d |
| B2 | `NativeProvider` en `vn-types`; `vn-vm` deja de depender de `vn-builtins`; timer y net driver salen de `vn-vm`. | ~25 sitios, 2-3 d |
| B3 | Grupos + `Registry`; `prefill_native_modules` itera lo registrado; eliminar la feature `runtime`. | 2 d |
| B4 | Extraer `vn-native-{net,sqlite,compress,ui,gpu,ffi}`. | ~3,3 k líneas, 2-3 d |
| B5 | `required_native_modules` en el artefacto y chequeo en `vn build` y en el arranque standalone. | 1-2 d |

### Pista C: JIT y AOT (después de A6 y A7)

| Paso | Qué |
|---|---|
| C1 | Partir `vn-jit` en `vn-jit-image` y `vn-jit` (mover `CodeImage` + `install`; separar `Resolver` de `reloc.rs`, que importa tipos de Cranelift). Eliminar la feature `clif`. Riesgo medio, ~3 d. |
| C2 | `Tiering` y `vn-tier`. `NoTiering` reemplaza `settings.no_jit` en los 3-4 sitios. ~2 d. |
| C3 | AOT con imágenes en `vn build --target exe`: compilar con un `Heap` efímero y `resolve_constants` todos los protos alcanzables (módulo de entrada, protos anidados por `PoolEntry::Function`, módulos de `std` alcanzables vía `import_layouts`, entradas de reanudación de async y generadores), serializar las `CodeImage` y `required_native_modules` en el trailer; stub `vn-aot-rt` que registra una caché de código de solo lectura y un `ImageTiering` que instala la imagen en la primera entrada del proto (sin umbral). Reutiliza `standalone.rs` (`TRAILER_LEN`, `MAGIC_VEXE`). Test de determinismo: compilar dos veces y comparar bytes. 5-8 d. |
| C4 (opcional) | Stub `vn-run` sin LSP, clap, tokio ni ureq para `--target exe` ya tras C2: ganancia independiente medible sin AOT. |
| C5 (diferido) | Objeto estático con `.text` real: extender `vn-jit/src/aot/*` con `RelocStrategy::Table` (cargar cada `AbsSym` con una carga rip-relative desde una tabla `.data` por función; el boot la rellena con el mismo `Resolver`), sección `.rdata` con protos recortados y tablas, `LoadModule` resuelto de forma estática a un índice, `vn_rt_boot` que verifica `abi_identity`, y enlace con el linker del sistema invocado desde `vn-cli` (Ley 1). El diseño está probado en un parche de relocalizaciones por tabla que compilaba (no integrado). |

## Qué se borra

- `vn-rt` (staticlib de juguete), `vn-jit/src/aot/*` y `Target::Native` en `vn-cli/src/commands/build.rs` (o se reemplazan por C5), incluido el SKIP silencioso del smoke `build-native-links-and-runs`.
- Las features `clif` y `runtime` y sus stubs `#[cfg(not(feature = "clif"))]` en `vn-jit/src/lib.rs`.
- Los chequeos dispersos de `settings.no_jit`.
- Los lookups por puntero de función en la máscara de capabilities.
- Al llegar a paridad de `--target exe` con AOT, valorar borrar el camino que copia el `vn.exe` entero (decisión del dueño).

## Qué se gana (hipótesis a medir en A0, Ley 22)

- **Tamaño**: un exe que solo imprime baja de ~34 MB a ~3-6 MB tras A+B+C3 (-85 a -90 %). La hipótesis sale de que el peso está en wgpu/egui/winit, rustls, rusqlite, Cranelift y LSP. Se confirma con la atribución de A0.
- **Tiempo de build**: mejora en iteración (editar el intérprete recompila ~7,8 k líneas en vez de 35 k; editar un native pesado no toca el runtime). No se promete mejora en frío; se mide con `--timings`.
- **Rendimiento**: ninguna ganancia de velocidad pico; el AOT comparte lowering e ICs con el JIT. Riesgos:
  - `dispatch` deja de ver `arith`/`compare`/`props`/heap en el mismo crate. En `release` (thin LTO, `codegen-units = 1`) lo recupera ThinLTO. En `quick` (`lto = false`, `codegen-units = 16`) puede aparecer una regresión de micro-benchmarks interpretados que no es real en `release`. Medir con `release` o `dist`.
  - Si hay regresión: `#[inline]` selectivo en hojas calientes (acceso a `HeapObj`, `box_reg`, `unbox_into_reg`, comparaciones y aritmética rápidas), guiado por el perfil `profiling`. Nunca duplicar código.
  - Una llamada indirecta extra en cada cruce nativo→VM (A3). Se espera ≤ ruido.
  - El JIT no cambia: los helpers son `extern "C"` por puntero y viven con el runtime.
- **Primera ejecución**: menos MB reducen el coste de escaneo del antivirus (1,9 s observado con 34 MB).

## Comparación con otros lenguajes (Ley 21)

- **Rust, Go**: producen un ejecutable estático con solo lo alcanzable (enlazado con eliminación de código muerto). Varn lo imita con grupos de natives enlazables y un stub por conjunto.
- **Deno (`compile`) y Bun (`--compile`)**: copian el runtime entero más el programa, como hace hoy `--target exe`; pesan decenas de MB. Es la forma que el plan quiere superar.
- **.NET NativeAOT y GraalVM native-image**: cierran el mundo (sin carga dinámica), recortan lo no alcanzable y compilan todo antes de ejecutar. Varn adopta el mundo cerrado y el fallo de compilación si algo no compila, que además encaja con la Ley 17 (resolución estática).
- **Dart AOT y Swift**: separan el runtime del compilador. Varn separa `vn-vm` del intérprete y de Cranelift.
- Conclusión: mundo cerrado, runtime recortable por grupos y nada de fallback dinámico. La sintaxis no cambia.

## Decisiones del dueño del lenguaje (con recomendación)

1. **Quién es `vn-vm`.** Recomendado: `vn-vm` es el runtime y `vn-interp` es nuevo; evita tocar los consumidores. Alternativa: renombrar a `vn-engine` (un commit mecánico adicional).
2. **Driver completo o `run_frame`.** Recomendado: el driver completo (cero coste por frame en el intérprete).
3. **Estrategia AOT.** Recomendado: imágenes `CodeImage` más stub (C3) primero. Objeto estático (C5) solo si hace falta evitar el mmap ejecutable.
4. **Distribución de stubs.** Recomendado: tres stubs prebuilt (`min`, `net`, `full`) elegidos por `required_native_modules`; no exige toolchain en la máquina del usuario. El enlace real con tree-shaking granular queda para C5.
5. **Eliminar flags duales** (`clif`, `runtime`, `no_jit`). Recomendado: sí (Ley 8).
6. **Mundo cerrado en AOT.** Recomendado: sin `import()` en disco, sin DAP, sin breakpoints, sin profiling por opcode.
7. **Size gate.** Recomendado: el AOT lo levanta (compila todo) y el build falla si un proto no compila.
8. **Async y generadores.** Recomendado: aceptar N imágenes por proto en C3 y planear imágenes multi-entrada después si el tamaño lo exige.
9. **Qué entra en el stub `min`.** Recomendado: `core` más los módulos ligeros; net, sqlite, compress, ui, gpu y ffi son opt-in.
10. **`ExecCtx`.** Recomendado: un solo struct con `engine` (no dos tipos).
11. **LTO.** `release` en thin LTO; `dist` en fat. El stub AOT se compila con `dist`.
12. **Tolerancia de rendimiento.** Recomendado: "sin regresión fuera de ±5 ms en cargas de 10-20 ms" como gate de A3 y A6. Si A6 regresa en intérprete puro dentro del ruido, se acepta por la Ley 22 (la ganancia es estructural); si no, `#[inline]` selectivo.
13. **Capabilities de un binario AOT.** Recomendado: política embebida al compilar con las mismas flags `--allow-*` de `vn run`, que por defecto deniega; nunca `allow_all`. Hoy `standalone::run` usa `allow_all`.
14. **`--target exe` tras la paridad.** Recomendado: mantenerlo hasta que el AOT con imágenes lo iguale y entonces borrar el camino que copia el `vn.exe` entero.
15. **`eval`, `reflect` por nombre, `ffi` e imports no estáticos en AOT.** Recomendado: resolver de forma estática lo posible (Ley 20) y, si no se puede, error de compilación claro; nada de fallback dinámico.
16. **Linker (solo C5).** Recomendado: el del sistema (`link.exe` vía `vswhere`, o `lld-link` si está en PATH; `cc` en Linux y macOS); no distribuir `lld`. Primer triple: `x86_64-pc-windows-msvc`, con un baseline de CPU fijo (x86-64 v2) dentro de la identidad del objeto.

## Orden recomendado

1. **A0** (medir) antes que nada, para confirmar o corregir dónde está el peso.
2. **Pista B** (B1-B5) porque es lo que de verdad reduce el binario y es independiente de A.
3. **Pista A** (A1-A7) para tener un runtime sin intérprete.
4. **Pista C** (C1-C4) para el AOT con imágenes y el stub.
5. **C5** solo si el mmap ejecutable o el instalador resultan un problema real.

Cada paso deja `main` verde y es reversible. Si en cualquier punto la medición no confirma la hipótesis de tamaño, se detiene el plan y se rehace con los datos.

## Riesgos y preguntas abiertas

1. **Desajuste de ABI** entre el compilador y el runtime: dos builds distintos no garantizan el layout de structs `repr(Rust)`. Mitigación: `abi_identity` (ya integrado en la Fase 0) verificado al arrancar, y compilar el stub con el mismo build que `vn`.
2. **Isolates**: cada isolate crea su propio `ExecCtx` por hilo; la imagen de código debe ser de solo lectura y compartible. Auditar.
3. **Tamaño real del binario**: si el linker no descarta bien las dependencias pesadas, el binario será mayor que el esperado y habrá que partir `vn-builtins` por features además de por crates. Medir pronto.
4. **Coste de arranque** al construir shapes y constantes desde los protos recortados: puede dominar en programas grandes. Medir.
5. **CPU**: el JIT usa `cranelift_native` con el CPU del host. Un ejecutable distribuible necesita un baseline fijo dentro de la identidad.
6. **Panics y unwinding**: no hay información de unwind para el código Cranelift; los helpers son `extern "C"` y un panic aborta. Los stack traces de Varn salen de `locations`. Verificar que ninguna ruta dependa de `catch_unwind` a través de frames generados.
7. **Determinismo (Ley 4)**: Cranelift debe producir los mismos bytes dos veces; test obligatorio en C3.
8. **Medición del plan**: todo tamaño y tiempo de este documento es una hipótesis hasta A0.
