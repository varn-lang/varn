# Plan: aprovechar Cranelift a fondo

Estado: ejecutado el 2026-12-12 hasta donde las mediciones lo justifican; el resultado de cada punto está en la sección "Resultado". Inventario hecho sobre el código (Cranelift 0.136.2).

## Resultado

| Punto | Estado | Evidencia |
| --- | --- | --- |
| 0.1 `MathOp` tipado y exhaustivo | hecho | `MathOp::arity`, `apply`, `runs_direct_in_bytecode` en `vn-core`; el intérprete, los helpers y el JIT usan `apply` |
| 1.1 `Math` en línea | hecho | micro-benchmark con `round`, `min`, `max` y `sin` sobre float: 131 ms a 35 ms (3.7x); pruebas `math-jit-lowering` |
| 1.2 bloques fríos | hecho | un solo constructor `cold_block`; sin regresión en 9 benchmarks (`compare`, 31 rondas) |
| 0.2 desenrollado | hecho solo en Windows x86-64 | `RtlLookupFunctionEntry` encuentra cada función instalada; SystemV y Windows ARM64 sin probar, no implementados |
| 1.3 `readonly` y regiones de alias | medido y descartado | ver abajo |
| 2.1a estado de error en registro | medido y descartado | ver abajo |
| 2.1b `try_call` | descartado por su propio criterio | depende de 2.1a |
| 2.2 inliner de CLIF | no hecho | ver abajo |
| 2.3 tablas de salto | no hecho | ver abajo |
| 2.4 SIMD | no hecho | ver abajo |
| 2.5 registro fijo | no hecho | ver abajo |
| 2.6 llamadas relativas | no hecho | ver abajo |
| 3.1 nivel de CPU AOT | hecho | `vn build --cpu`, `CpuLevel` en `vn-core`, x86-64-v2 por defecto |
| 3.2 llamadas de cola | pendiente de decisión del dueño | cambia la semántica observable |
| 3.3 etiquetas de valores | bloqueado | requiere nombres de locales en el compilador (el depurador tampoco los tiene) |

### Correcciones a la propuesta original

- **0.2:** la justificación "un pánico atraviesa los marcos JIT" no vale para `release` ni `dist`, que usan `panic = "abort"`. El beneficio real es el recorrido de pila del sistema (volcados de fallo, depuradores, muestreo) y la base de 2.1b.
- **1.1:** el checker no admite `int` donde se pide `float`, así que las filas "int" de la tabla no existen. Tampoco se sustituye `pow` con exponente constante por multiplicaciones: la CRT puede redondear `pow(x, 2.0)` distinto de `x * x`, y el JIT debe dar el resultado del intérprete (Ley 23).
- **1.3:** `readonly` significa "nadie muta esa memoria durante toda la activación de la función, ni siquiera un helper", y no vale para objetos que la misma función construye (la carga podría subir por encima del almacenamiento inicial). Solo servirían las regiones de alias.
- **1.2:** la prueba de gobernanza propuesta no se hizo: añadir un paso a `verify.ps1` es una decisión de infraestructura aparte. `set_cold_block` solo existe ya dentro de `mark_cold`.

### Medido y descartado

- **1.3.** Se etiquetaron con regiones `Vm` y `Heap` las cargas y los almacenes de la caché en línea de campos (`props/instance_ic.rs`). Con 60 millones de iteraciones de `bench_class_fields` el resultado fue 74.4/79.7/76.7 ms antes y 77.0/75.7/75.0 ms después; con un bucle sobre un array de objetos, 71.5/69.3/69.8 ms contra 68.6/68.9/69.3 ms. Sin ganancia medible: los pases propios (`hoist.rs`, `pinned.rs`, `range_versioning.rs`) ya sacan esas cargas de los bucles antes de llegar a Cranelift. Clasificar las 257 instrucciones de memoria restantes sin ganancia demostrada solo añade riesgo de código incorrecto.
- **2.1a.** Se quitó el almacenamiento de limpieza de la bandera de error (cota superior de lo que ahorra el diseño, pues la carga y la rama no se pueden quitar): 445.6/432.6/436.7 ms con él contra 436.2/435.2/432.0 ms sin él en un bucle dominado por llamadas a helpers de cadenas. Sin diferencia medible.

### No hecho, con motivo

- **2.2** (inliner de CLIF) exige conservar el CLIF de cada destino, resolver mapas de pila del GC dentro del cuerpo insertado, OSR, la clave de la caché `.vnj` y la invalidación al recompilar el destino, y mantener exacta la traza de errores. Ya existe inlining en el TIR (`vn-tir/src/inlinable.rs`) para funciones pequeñas. Se necesita una medición que muestre cuánto cuesta hoy la llamada JIT a JIT antes de asumir ese riesgo.
- **2.3** (tablas de salto) necesita un terminador nuevo en el TIR, el SSA y el bytecode, más el intérprete. `match` aparece 3 veces en `std` y casi nunca en los benchmarks: no hay demanda que lo justifique.
- **2.4** (SIMD) necesita reconocer patrones de bucle en el SSA y una bajada vectorial con epílogo; solo se justifica con un benchmark de arrays empaquetados que hoy no existe.
- **2.5** (registro fijo) y **2.6** (llamadas relativas): ambos quitan como mucho una instrucción por llamada a helper, y la medición de 2.1a (quitar un almacenamiento y una carga por llamada no cambia nada) acota su ganancia. Cambian las firmas internas (2.5) o exigen reservar la memoria de código junto a la imagen (2.6).
- **3.2** (llamadas de cola) cambia lo que ve el usuario: la traza de un error pierde marcos y una recursión mutua sin fin deja de desbordar la pila. Es una decisión de lenguaje.
- **3.3** (etiquetas de valores) necesita primero que el compilador emita los nombres de las variables locales.

Cada punto dice qué hace hoy el JIT (con la evidencia en el código), qué capacidad de Cranelift no se usa, qué se gana, cómo se mide, qué código se borra y qué riesgo tiene (Ley 10). Ninguna ganancia está medida todavía: las cifras esperadas son hipótesis que la medición confirma o descarta antes de conservar el cambio (Ley 22).

## Inventario

| Capacidad de Cranelift | Uso actual | Evidencia |
| --- | --- | --- |
| `MemFlags` `readonly` / `can_move` | 0 usos | todas las cargas son `MemFlagsData::trusted()` (100) o `new()` (5) |
| Regiones de alias (`AliasRegion`) | 0 usos | ídem |
| Bloques fríos (`set_cold_block`) | 30 de ~40 rutas lentas; la rama de error tras cada llamada comprobada no es fría | `from_ssa/exceptions.rs:139` `check_error_branch` |
| Instrucciones de coma flotante | `fabs`, `sqrt`, `floor`, `ceil` | `from_ssa/numeric.rs:16` |
| `fmin`/`fmax`, `nearest`, `smin`/`smax`/`iabs` | 0 usos: `Math.round/min/max/pow/sin/...` y todo `Math` sobre enteros pasan por el helper genérico `intrinsic_window` (argumentos encajados en memoria, llamada comprobada con bandera de error) | `from_ssa/numeric.rs:48-58` |
| `try_call` y tablas de excepción | 0 usos: cada llamada a un helper que puede fallar escribe 0 en la bandera de error, llama, la relee y ramifica | `from_ssa/exceptions.rs:180-205` |
| Información de desenrollado (`unwind_info`) | se genera pero nunca se registra (ni `RtlAddFunctionTable` ni `__register_frame`) | ningún uso en `crates/` |
| Registro fijo (`enable_pinned_reg`) | 0 usos; `exec_ctx` viaja como parámetro y se recarga | `clif/mod.rs:55-104` |
| Llamadas directas `colocated` | solo a la propia función; los helpers se llaman por `symbol_value` absoluto + llamada indirecta; JIT→JIT siempre `call_indirect` por la caché en línea | `clif/reloc.rs:38-46`, `call/direct.rs:72`, `call/native_entry/direct.rs:125` |
| Llamadas de cola (`return_call`) | solo la entrada a sí misma | `from_ssa/self_entry.rs:52` |
| Tablas de salto (`br_table`, `cranelift_frontend::Switch`) | 0 usos; el SSA no tiene terminador de selección múltiple | `vn-types/src/ssa/mod.rs:112` `SsaTerm` |
| Inliner de CLIF (`cranelift_codegen::inline`) | 0 usos | — |
| SIMD (`I8X16`, `F64X2`...) | 0 usos | — |
| Etiquetas de valores (`ValueLabel`) | 0 usos; `SourceLoc` sí se emite por instrucción | `from_ssa/block.rs:154`, `clif/piece.rs:62` |
| Banderas de CPU en AOT | `vn-aot` compila con `baseline_isa`, sin inferir la CPU: x86-64 base (SSE2). Sin SSE4.1, `floor`/`ceil` vuelven al helper | `vn-aot/src/lib.rs:35`, `clif/floats.rs:3` |
| Operaciones de bits (`popcnt`, `clz`, `ctz`, `rotl`, `bswap`) | 1 uso interno (UTF-8) | `clif/strings.rs:45` |

## Fase 0: cimientos

### 0.1 `Math` por su operación tipada, no por número de cable

`float_instruction` compara el `u8` de cable con `MathOp::X as u8` en guardas y termina en `_ => return None`: un comodín que oculta qué operaciones caen al helper (Leyes 7 y 16). Se decodifica primero a `MathOp` (una sola conversión, en `vn-core`) y se hace un `match` exhaustivo que decide por cada variante: instrucción, llamada directa o helper genérico. Es requisito de 1.1.

Verificación: las 476 pruebas; sin cambio de rendimiento esperado.

### 0.2 Registrar la información de desenrollado del código JIT

Cranelift ya produce el desenrollado de cada función (`CompiledCode::create_unwind_info`), pero nadie lo registra. Hoy:

- Un pánico de Rust dentro de un helper llamado desde código JIT no puede atravesar los marcos JIT de forma definida.
- Los perfiladores del sistema (ETW, VTune, `perf`) y los depuradores no pueden recorrer la pila a través del JIT; por eso `vn profile` necesitó un muestreador propio.
- No hay base para 2.1 (`try_call`).

Propuesta: al publicar código (`clif_link::register_compiled`), registrar su tabla (`RtlAddFunctionTable` en Windows, `__register_frame` en SysV y macOS) y retirarla en `retire_code`. Una sola tabla por bloque de código, con dueño único (Ley 3). Se añaden los registros a la caché `.vnj` (el desenrollado se guarda junto al código).

Ganancia: corrección y observabilidad, no velocidad (Ley 22). Verificación: un pánico provocado en un helper bajo JIT termina con el informe de Rust y no con un cierre del proceso; un perfilador externo muestra los marcos JIT con nombre (junto con 3.3).

## Fase 1: ganancias directas

### 1.1 `Math` en línea y sin encajar

Hoy solo `abs`, `sqrt`, `floor` y `ceil` sobre `float` son instrucciones. El resto paga encajar receptor y argumentos en memoria, limpiar la bandera de error, llamar a `intrinsic_window`, releer la bandera y desencajar el resultado, aunque ninguna de estas operaciones puede fallar.

| Operación | `float` | `int` |
| --- | --- | --- |
| `min`, `max` | `fmin`/`fmax` (propagan NaN y ordenan `-0 < +0`, que es la semántica de Varn; confirmarlo contra `vn-vm`) | `smin`/`smax` |
| `abs` | ya es `fabs` | `iabs` con la misma regla de desbordamiento que el intérprete (`i64::MIN`) |
| `round` | `floor(x + 0.5)` con el caso de `0.49999999999999994` y de `-0` resueltos igual que el intérprete, o `nearest` si la semántica es la del redondeo al par | identidad |
| `floor`, `ceil` | ya son instrucciones (con SSE4.1) | identidad |
| `pow` | exponente entero constante pequeño: multiplicaciones; resto: llamada directa a `f64::powf` | según la semántica de `pow` entero |
| `sin`, `cos`, `tan`, `log`, `exp` | llamada directa a la función `extern "C" fn(f64) -> f64` de Rust, sin encajar ni bandera de error | — |

La semántica de cada fila sale de la implementación del intérprete, que es la fuente de verdad (Ley 6); una prueba por fila compara intérprete y JIT en los bordes (NaN, `-0`, infinitos, `i64::MIN`).

Código borrado: la ruta de `intrinsic_window` para las operaciones de `Math` (si ninguna la usa ya, el helper entero).

Medición: micro-benchmark de bucle con `Math.min/max/round` sobre `int` y `float`, y los benchmarks de `compare.ps1` que usan `Math`; A/B alternado.

### 1.2 Rutas lentas y de error como bloques fríos

La rama de error que sigue a cada llamada comprobada (`check_error_branch`) y unas diez rutas lentas (en `fields/compact.rs`, `generic.rs`, `from_ssa/bytes.rs`, `arrays.rs`, `strings.rs`) no están marcadas como frías: comparten la disposición del código caliente y el asignador de registros las trata como igual de probables.

Propuesta: toda ruta de fallo, error, fallo de caché o crecimiento se crea con un constructor único (`cold_block(b)`) que la marca; se prohíbe crearlas a mano. Una prueba de gobernanza busca bloques de error sin marcar.

Medición: `compare.ps1` completo; espero poco y repartido, el mérito principal es estructural (un solo camino).

### 1.3 Decirle a Cranelift qué memoria es inmutable y qué no se pisa

Hoy todas las cargas son `trusted()`: Cranelift supone que cualquier almacenamiento puede cambiarlas, así que no las deduplica entre almacenamientos ni las saca de los bucles. Ejemplo en cada acceso a campo por caché en línea (`props/instance_ic.rs:30-80`): se recargan el tipo de celda, el identificador de clase de la instancia, la base de la caché del cierre y la entrada de la caché, aunque el identificador de clase de una instancia no cambia en toda su vida.

Propuesta:

1. Una tabla única en `vn-jit-image` que declara, para cada desplazamiento de layout que el JIT lee, si es inmutable tras la construcción y a qué región pertenece. Las cargas se emiten solo a través de esa tabla (`layout.load(b, Field::InstanceClassId, base)`), nunca con `MemFlagsData` a mano (Leyes 6 y 16).
2. Inmutables (`readonly` y, cuando la carga está protegida por una guarda que domina, `can_move`): identificador de clase de una instancia, tipo de celda, `proto` de un cierre, base de las cachés en línea de un cierre, longitud de un array de tamaño fijo, literales del cierre. Mutables y fuera de la tabla: longitud de arrays crecientes, punto de entrada nativo y época de un `proto`, todo lo de `exec_ctx` relativo a marcos.
3. Tres regiones de alias: `Heap` (campos y elementos de objetos de usuario), `Vm` (metadatos de cierres, `proto`, cachés en línea) y `Ctx` (`exec_ctx`). Un almacenamiento en un campo deja de invalidar los metadatos de la VM.

Riesgo: marcar inmutable algo que muta produce código incorrecto sin aviso. Por eso la clasificación vive en un solo sitio, cada entrada inmutable cita la razón de que no cambie, y la verificación incluye `VN_GC_STRESS=64`, `VN_GC_VERIFY=1` y `VN_JIT_CACHE=verify`. Los pases propios a nivel SSA (`hoist.rs`, `pinned.rs`, `range_versioning.rs`) se mantienen: actúan antes y con información de Varn. Se mide cuántas cargas elimina Cranelift con esta información; si un pase propio queda sin efecto, se borra.

Medición: benchmarks con acceso a campos dentro de bucles (`class_fields`, `dto`, `matrix`, `new_retained`) y conteo de cargas en el CLIF optimizado (`VN_CLIF_PRINT_IR`) antes y después.

## Fase 2: estructurales

### 2.1 Errores sin bandera en memoria

Cada llamada comprobada hoy cuesta, además de la llamada: un almacenamiento de 0 en `exec_ctx`, una carga y una rama. Dos diseños, en este orden:

- **2.1a Estado en registro.** Los helpers que pueden fallar devuelven su estado en el registro de retorno (el resultado sigue en `exec_ctx` como hoy). Desaparecen el almacenamiento previo y la carga posterior; queda una rama sobre un registro. Funciona igual con `WindowsFastcall` y SysV porque el retorno es un solo `i64`. Se borran la bandera `jit_error_flag` y todo lo que la limpia y la lee.
- **2.1b `try_call` con tablas de excepción.** Coste cero en la ruta sin error: el helper que falla lanza con un desenrollador propio que recorre los marcos JIT por los punteros de marco (ya se conservan: `preserve_frame_pointers`) y salta al manejador de la tabla. Requiere 0.2, un trampolín en ensamblador para restaurar registros (lo que hace `wasmtime` con `resume_to_exception_handler`) y que ningún marco de Rust quede entre el helper y el JIT sin desenrollar.

Criterio: 2.1b solo se hace si, con 2.1a medido, la rama restante sigue apareciendo en los perfiles de `vn profile` de los benchmarks con muchas llamadas a helpers (`json_pure`, `str_ops`, `http_routing`). 2.1b añade `unsafe` y ensamblador; la Ley 10 no lo prohíbe para el runtime, pero lo justifica solo una ganancia medida.

### 2.2 Inlining de llamadas monomórficas en el JIT

Toda llamada JIT→JIT pasa por la caché en línea con `call_indirect`, empuja un marco de la VM (`call/native_entry/frames.rs`) y comprueba la profundidad. Cranelift trae un inliner de CLIF (`cranelift_codegen::inline`, `Context::inline`) que hoy no se usa.

Propuesta: cuando la caché de una llamada es monomórfica y el destino es pequeño y ya compilado, se conserva su CLIF y se inserta en el llamador detrás de una guarda (identidad del cierre y época); si la guarda falla se toma la llamada normal. El marco de la VM se materializa solo en la ruta lenta o de error, con la información de pila (`SourceLoc` del llamado) necesaria para que la traza de un error siga siendo exacta.

Interacciones que el diseño debe resolver antes de implementarse: mapas de pila del GC dentro del cuerpo insertado, OSR, la caché `.vnj` (la clave incluye las funciones insertadas) y la invalidación cuando el destino se recompila.

Medición: `fib`, `generator`, `http_routing`, `collection_pipeline`; es el punto con más ganancia potencial y más coste.

### 2.3 Selección múltiple con tablas de salto

El SSA solo tiene `Branch`: un `match` sobre un entero o un discriminante de enum baja como cadena de comparaciones. Propuesta: un terminador `SsaTerm::Switch { value, cases, default }` generado desde el `match` sobre enteros y enums, y bajado con `cranelift_frontend::Switch`, que elige tabla de salto o búsqueda binaria según la densidad. Si el bytecode tampoco tiene salto por tabla, se añade el opcode para que el intérprete gane lo mismo (una sola representación de la selección múltiple, Ley 8).

Medición: micro-benchmark de `match` con 8 a 32 brazos; `http_routing` si su enrutado usa `match`.

### 2.4 SIMD en bucles de arrays empaquetados

Hay arrays empaquetados (`byte[]`, numéricos) y reconocimiento de variables de inducción (`from_ssa/induction.rs`), pero ninguna instrucción vectorial. Propuesta: reconocer en el SSA los patrones de bucle de recorrido completo sin efectos (rellenar, copiar, comparar, reducir con suma, mínimo o máximo sobre `int` y `float`) y bajarlos a bucles vectoriales (`I8X16`, `I64X2`, `F64X2`; `AVX2` cuando la CPU lo tenga) con epílogo escalar. La suma de `float` vectorizada cambia el orden de las sumas y por tanto el resultado: solo se vectoriza la reducción de `float` si la semántica de Varn lo permite, y por defecto no lo permite.

Medición: micro-benchmarks de `fill`, `copy`, `indexOf` y reducciones sobre `byte[]` e `int[]`.

### 2.5 `exec_ctx` en un registro fijo

`exec_ctx` se pasa como parámetro y se vuelve a cargar en muchas rutas (`heap::exec_ctx`). Con `enable_pinned_reg`, Cranelift reserva `r15` (x86-64) o `x21` (AArch64) y `get_pinned_reg` lo lee sin moverlo. Ambos registros son preservados por el llamado en SysV y Win64, así que los helpers de Rust no lo pisan. Se borra el parámetro de todas las firmas internas.

Riesgo: un registro menos para el asignador. Medición: A/B alternado de `compare.ps1` completo; se conserva solo si no hay regresión fuera del ruido y simplifica las firmas.

### 2.6 Llamadas a helpers con desplazamiento relativo

Los helpers se llaman cargando su dirección absoluta (`symbol_value` con `colocated: false`) y llamando por registro. Si la memoria de código JIT se reserva a menos de 2 GiB de la imagen de `vn.exe`, las llamadas pueden ser `call rel32` (`colocated: true`): una instrucción menos y un registro libre por llamada. Requiere reservar la memoria de código con una dirección sugerida cercana a la imagen y comprobar el rango al reubicar (la caché `.vnj` ya reubica por símbolo).

Medición: tamaño del código y benchmarks con muchos helpers. Prioridad baja.

## Fase 3: plataforma y herramientas

### 3.1 Nivel de CPU para AOT

`vn build` compila con x86-64 base. Sin SSE4.1, `floor` y `ceil` vuelven al helper y no hay `popcnt` ni `lzcnt`. Propuesta: `vn build --cpu <baseline|x86-64-v2|x86-64-v3|native>`, con `x86-64-v2` por defecto (SSE4.2 y POPCNT, presentes en toda CPU x86-64 desde 2009) y el nivel guardado en el programa, que comprueba al arrancar que la CPU lo cumple y falla con un mensaje claro si no. En AArch64 el equivalente es la versión de la arquitectura. La decisión del valor por defecto es del dueño.

### 3.2 Llamadas de cola generales

Hoy solo la entrada a sí misma usa `return_call`. Con `CallConv::Tail` ya presente, `return f(x)` hacia otra función JIT podría ser `return_call_indirect`. Cambia la semántica observable: la traza de un error pierde los marcos intermedios y una recursión mutua sin límite deja de desbordar la pila. **Requiere decisión del dueño** sobre si Varn garantiza llamadas de cola (Swift y Kotlin no; Scheme y Lua sí; Kotlin lo ofrece explícito con `tailrec`). Si se garantiza, debe valer también en el intérprete.

### 3.3 Información para depuradores y perfiladores

`SourceLoc` ya se emite por instrucción. Faltan las etiquetas de valores (`set_val_label`), que dicen en qué registro o ranura vive cada variable local, y la publicación de símbolos del código JIT para herramientas externas (`perf` map o `jitdump` en Linux, ETW en Windows). Es requisito del depurador de la extensión (que además necesita los nombres de las variables locales en el compilador) y complementa 0.2.

## Descartado, con motivo

- **`regalloc_algorithm`, `opt_level` y otros ajustes del CLIF**: medidos antes y rechazados con datos.
- **JIT en segundo plano, nivel base y umbrales de tiering**: medidos antes y rechazados con datos.
- **Trampas por señal para comprobaciones de nulo o de límites** (`trapz` con manejador de excepciones vectorizado): cambia ramas casi siempre bien predichas por un manejador global con `unsafe`; no hay medición que lo justifique.
- **Caché incremental de Cranelift** (`incremental-cache`): la caché `.vnj` ya guarda funciones completas por contenido.
- **`enable_nan_canonicalization`**: Varn no promete bits concretos de NaN y la canonicalización cuesta en cada operación.
- **Mitigaciones de Spectre para montículo y tablas**: solo aplican a las instrucciones de memoria de Wasm, que Varn no usa.
- **Operaciones de bits** (`popcnt`, `clz`, `ctz`, `rotl`, `bswap`): Cranelift las tiene, pero Varn no tiene superficie en el lenguaje que las pida. Añadirla es una decisión de diseño del lenguaje (Leyes 20 y 21), no del backend.

## Orden y verificación

Orden: 0.1, 1.1, 1.2, 0.2, 1.3, 2.1a, 2.3, 2.5, 2.2, 2.4, 2.1b (según criterio), 2.6, 3.x según decisiones.

Cada punto es un commit atómico (o varios si toca más de una cosa) y se verifica con:

1. Las 476 pruebas en los modos por defecto, `VN_NO_JIT=1`, `VN_GC_VERIFY=1`, `VN_JIT_OSR=1`, `VN_JIT_CACHE=verify` y `VN_GC_STRESS=64`, cada uno con un `VN_CACHE_DIR` nuevo.
2. `cargo fmt --all` y `cargo clippy --workspace --all-targets` sin avisos.
3. Medición A/B alternada sobre binarios `dist` sellados, con cachés purgadas, contra la versión anterior y contra Bun. Se conserva si gana, o si no degrada y corrige una violación de arquitectura (Ley 22).
