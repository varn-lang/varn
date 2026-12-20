# Spec: MIR, el IR tipado entre el compilador y el backend

Estado: fases 0 a 6 cerradas en la rama `mir`. Base: `cf37564e4`. Medidas: [auditoria-jit.md](auditoria-jit.md).

## 1. Problema

El JIT no recibe el SSA del compilador, sino una proyección hecha después de emitir el bytecode (`vn-compiler/src/ssa/portable`, `SsaProto`). Esa proyección tiene tres defectos:

1. **Aplana los tipos.** `BackendTy` (clase, elemento, nulabilidad) se reduce a `SlotKind`, diez clases de registro, más `ArrayStorage`.
2. **Esconde el trabajo.** `ArrayGetIndex { object, index }` incluye nulidad, comprobación de almacenamiento, límites y carga. Ningún pass puede sacar del bucle lo que no ve.
3. **Obliga al JIT a optimizar.** `vn-jit/src/clif/from_ssa` tiene rangos, inducción, hoisting, versionado y vistas (~1 900 líneas) atados a Cranelift.

Además, "qué efectos tiene esta instrucción" se responde en cuatro sitios que pueden discrepar: `dce::is_pure`, `licm::is_transparent`, `view_invalidation::keeps_views` y `range_versioning::version_op_ok`.

## 2. Objetivo

El backend recibe un IR en el que **cada comprobación, carga y llamada es una instrucción tipada con efectos declarados**, ya optimizada. El backend solo traduce, asigna registros y emite.

Promesa verificable: Varn no entrega al backend ninguna comprobación ni conversión que el tipo estático permita eliminar. No se promete igualar a un compilador con vectorización.

### Fuera de alcance

El intérprete y el bytecode, el GC, los generadores sin frame, JSON/CSV y el cambio de backend.

## 3. Diseño

```
TIR → SSA alto → [passes de alto nivel] ─┬→ bytecode (intérprete)
                                         └→ lowering → MIR → [passes MIR] → backend
```

- Los passes actuales sobre SSA alto (`const_fold`, `monomorphize`, `escape`, `fixed_fields`, `generator`, `await_split`) se quedan.
- `MirProto` **sustituye** a `SsaProto`: datos en `vn-types/src/mir`, lowering y passes en `vn-compiler/src/mir`. No conviven.
- Se conservan `ip`, registros del intérprete, `secondary_entries` (OSR, resume, catch) y los puntos de resume.

### 3.1 Tipos

```
MirTy = Int(IntKind) | Float(FloatKind) | Bool | Char
      | Ref { shape: RefShape, nullable: bool }
      | Ptr(Elem)          // derivado, nunca raíz de GC
      | Len
      | Boxed              // solo lo que el tipo estático no determina

RefShape = Instance(LayoutId) | Array(ArrayStorage) | Str | Bytes
         | Map | Set | Closure(ShapeId) | Any
```

`LayoutId` indexa una tabla local del proto, descrita con nombres portables y offsets (Ley 2).

### 3.2 Instrucciones

| Familia | Instrucciones |
|---|---|
| Comprobación | `NullCheck`, `BoundsCheck`, `StorageGuard`, `ShapeGuard`, `AddOv`/`SubOv`/`MulOv`, `DivCheck` |
| Memoria | `ArrayData`, `ArrayLen`, `Load`, `Store`, `WriteBarrier` |
| Asignación | `Alloc`, `InitField` |
| Control de runtime | `Safepoint`, `CallDirect`, `CallVirtual`, `CallClosure`, `CallHelper` |
| Representación | `Box`, `Unbox` |

Una comprobación que falla salta a un bloque frío explícito, compartido por función.

### 3.3 Efectos

Una sola tabla, `MirOp::effects()`, con `match` exhaustivo (Ley 7):

```
Effects { reads: MemSet, writes: MemSet, may_gc, may_throw, may_resize }
MemSet ⊂ { Globals, Fields(LayoutId), Elements(ArrayStorage), ArrayHeader, Captured }
```

Todos los passes la consultan. Sustituye a los cuatro predicados de la sección 1.

### 3.4 Invariantes del verificador

Se ejecuta tras cada pass en builds de prueba y con `VN_CLIF_VERIFY`.

1. Todo uso está dominado por su definición y los tipos cuadran en cada instrucción.
2. Un `Ptr` o `Len` no vive a través de una instrucción con `may_gc` o `may_resize`; se vuelve a derivar.
3. Un `Load`/`Store` indexado tiene un `BoundsCheck` que lo domina, o la prueba del pass que lo quitó.
4. Toda `Ref` viva en un `Safepoint` o llamada está en el stack map.
5. Determinismo: mismo fuente, mismos bytes de MIR (Ley 4).

### 3.5 Passes

En este orden, hasta punto fijo: simplificación de CFG, inlining, GVN, eliminación de redundancias (`NullCheck`, `StorageGuard`, `ShapeGuard`), rangos y eliminación de `BoundsCheck`/desbordamiento, LICM, reducción de fuerza, versionado de bucles, DCE.

## 4. Fases

Cada fase deja un solo camino. La 1 cambia el contenedor sin cambiar el comportamiento; las siguientes descomponen una familia de instrucciones por commit y borran en ese commit la lógica equivalente del JIT.

| # | Entrega | Se borra | Aceptación |
|---|---|---|---|
| 0 | Instrumentos: `vn inspect mir`, instrucciones por bucle, corregir el "% compilado" del perfil en recursión | — | Línea base registrada |
| 1 | `MirProto` con tipos completos, tabla de efectos y verificador; ops aún de alto nivel | `SsaProto`, `portable/`, los cuatro predicados | Bytecode idéntico; suite verde; sin regresión |
| 2 | Arrays, bytes y campos descompuestos | Los emisores compuestos de `from_ssa` | Sin regresión; el MIR muestra cada comprobación |
| 3 | Passes de redundancia, rangos, LICM y versionado sobre MIR | `ranges`, `induction`, `hoist`, `range_versioning`, `versions`, `views`, `view_invalidation`, `pinned`, `branch_facts` | `matrix`: mejora medida de `execute` y ninguna comprobación de límites en el bucle interno |
| 4 | Llamadas, asignación y caminos fríos en MIR | Lógica de llamada duplicada; `convert` y `jit_note_slow_call` en línea | Llamadas, asignaciones y caminos fríos visibles en `vn inspect mir`; lógica de llamada duplicada borrada; sin regresión fuera del ruido |
| 5 | Llamadas de interfaz en línea en `from_tir` y campos en registros dentro de bucles (MIR) | — (el inlining de `from_tir` se conserva) | `class_fields` y `polymorphism` con mejora medida |
| 6 | Construcción de cadenas y `push` en línea | `jit_build_str`, `jit_array_push` | `gc_alloc`, `dto`: mejora medida; si no la hay, no entra (Ley 22) |

### Verificación de cada commit

- `vn test "tests/*.test.vn"` con y sin JIT, `VN_GC_STRESS=64`, `VN_JIT_SYNC=1 VN_JIT_TIER=1 VN_JIT_OSR=2` y `VN_JIT_CACHE=verify`.
- Benchmarks con binarios alternados; ninguno empeora más de un 2 % sin explicación.
- Al cerrar cada fase, `verify.ps1` completo.
- Archivos de menos de 400 líneas.

## 5. Coste y riesgos

- **Tamaño:** toca la mayor parte de `from_ssa` (~10 800 líneas). Es el refactor más grande del backend.
- **Formatos:** cambian la caché de código, los artefactos y la std sellada; se sube su versión.
- **Compilación:** un IR más explícito es más largo y hay un nivel más. Se mide en cada fase; el límite es no superar el tiempo de compilación de la línea base.
- **GC:** un `Ptr` mal tratado corrompe memoria. El invariante 2 se implementa en la fase 1, antes de que exista el primer `Ptr`.

## 6. Preguntas a resolver en la fase 0

1. ¿Qué operaciones mueven o redimensionan memoria que hoy asume `views`?
2. ¿Qué parte de las ICs (formas no conocidas estáticamente) queda como `CallHelper`?
3. ¿El lowering se hace al compilar y se serializa el MIR, o se serializa el SSA alto y se baja en el hilo del JIT?
4. ¿Cuánto del versionado actual sigue siendo necesario tras la eliminación de rangos?

## 7. Referencia en otros compiladores

Go, Dart, .NET (RyuJIT), Swift (SIL) y Rust (MIR) representan las comprobaciones de límites o de nulidad como operaciones propias del IR y las eliminan con passes. Se adopta eso, sin copiar sus modelos de objetos.

## 8. Independiente de esta spec

`sealed_element` clona un `TypeDesc` en cada operación de `Map`/`Set` (`vn-vm/src/heap/structs.rs:122`). Se arregla aparte, ya.

## 9. Avance

| Hecho | Commit |
|---|---|
| `sealed_element` comparte el descriptor (`word_freq` ~39 → ~32 ms) | `perf(vn-vm)` |
| Fase 0: el "% compilado" del perfil cuenta los prólogos (`fib` 52 → 100 %) | `fix(vn-jit-image)` |
| Fase 1: tabla única de efectos, `SsaOp::effects()`; bytecode y código máquina idénticos | `refactor(ssa)` |
| Fase 0: `vn inspect machine` informa las instrucciones por vuelta de cada bucle | `feat(vn-debug)` |
| Fase 1: `MirProto` sale de `vn_types::ssa`; lowering en `vn-compiler/src/mir` | `refactor(mir)` |
| Fase 1: cada valor lleva `MirTy` (ancho, nulabilidad, forma); bytecode y código máquina idénticos | `refactor(mir)` |
| Fase 1: verificador (rangos, definición única, dominancia, aridad) | `feat(mir)` |
| Fase 0: `vn inspect mir` | `feat(cli)` |

Las fases 0 y 1 están hechas. Pasa a la fase 2, porque necesitan las instrucciones descompuestas: `LayoutId` y la tabla de layouts, los tipos `Ptr` y `Len`, la invariante de `Ptr` a través de un GC y las reglas de tipo por instrucción.

Entre esas reglas: hoy hay aristas que pasan un valor `Boxed` a un parámetro `Text` o `Ref` no nulo sin conversión (`HttpServer.cors`, y el nivel de módulo con decoradores). La fase 2 las hace explícitas con `Unbox`.

El bucle interno de `matrix` cuesta 50 instrucciones por vuelta medidas (no ~27); es la cifra contra la que se acepta la fase 3.

La tabla de efectos describe lo que hoy hace cada emisor (`removable`, `keeps_globals`, `views`, `stores_in_place`). Pasa a los conjuntos de lectura y escritura de la sección 3.3 cuando las instrucciones se descompongan en la fase 2.

### Fases 2 y 3: accesos a arrays y bytes

Hechas juntas, porque las pasadas del traductor leían las instrucciones compuestas. `MirOp` añade `ArrayView` (datos y longitud, o cero si el valor no coincide), `ElementLoad` y `ElementStore`; el acceso cuesta una comparación y lleva su ruta lenta dentro. `mir::place_views` saca de los bucles las vistas, las cargas de globales y las longitudes invariantes, y sustituye a `pinned`, `hoist`, `bytes` y la caché de vistas.

| Programa (`execute` p50) | Cambio |
|---|--:|
| matrix, matrix_local | −33 a −37 % |
| gpu_matmul | −11 % |
| class_fields, dto_local, array_ops | −7 % |
| http_routing | +1,5 % (dentro del margen) |

La suite de integración no detecta que una función deje de compilar: con `ArrayView` rechazado pasaba en las seis configuraciones mientras `matrix` corría interpretado. Cada cambio del traductor se comprueba además con `vn inspect machine` sobre los benchmarks y los tests (cero rechazos).

Las pasadas de rango, pasos acotados y versionado ya se calculan en `vn-compiler/src/mir/ranges` y viajan en `MirProto.facts`. El reenvío de lecturas de campo es `mir::forward_fields` (`MirOp::Forward`); al moverlo se vio que el anterior devolvía el valor viejo cuando la escritura llegaba por otro alias de la instancia.

Medido y descartado: sacar aritmética invariante de los bucles en el MIR no cambia el código, porque Cranelift ya lo hace.

El bucle interno de `matrix` queda en 23 instrucciones, no en 12. Sobra el tráfico a pila que introducen las entradas OSR (cada stub añade una segunda definición a las variables del bucle) y la suma comprobada: Cranelift funde la bandera con el salto en `uadd`, `umul` y `smul`, pero no en `sadd` ni `ssub`.

Campos: en una instancia de tipo estático la base es una suma constante, así que `GetFixedField` ya es la operación primitiva y no se descompone. El caché de base del traductor solo servía a objetos no estáticos, no cambiaba ningún benchmark y se borró.

### Fase 2: cerrada

El verificador exige la representación correcta en cada arista y en los operandos tipados, y que ninguna vista se use después de una instrucción que la invalide (invariante 2). Sin violaciones en los 735 archivos `.vn` del repositorio. No hacen falta `Box`/`Unbox` en las aristas: en este backend `Str`, `Ref` y `Boxed` comparten representación y ninguna arista cambia de representación.

En el MIR, `view` es la guarda de almacenamiento y `load`/`store` la comprobación de límites.

### Fase 3: passes en el MIR

Rangos, pasos acotados, hechos por rama, colocación de vistas, reenvío de campos y versionado de bucles viven en `vn-compiler/src/mir`. La guarda del bucle versionado tiene bloque propio, al que entran el preheader y la entrada OSR. Del traductor se borraron `ranges`, `induction`, `hoist`, `range_versioning`, `versions`, `views`, `view_invalidation`, `pinned` y `branch_facts`.

La aceptación original pedía ≤ 12 instrucciones en el bucle interno de `matrix`, cifra fijada sin comprobar el backend; se sustituyó por la de la tabla, que se cumple (`execute` −37 %, carga interna sin comprobación). Quedan 23 instrucciones: los volcados a pila los decide `regalloc2` y la suma con signo comprobada cuesta `seto`+`test` porque Cranelift no funde su bandera con el salto. Un parche de Cranelift para eso es trabajo aparte.

### Fase 4: cerrada

En `vn inspect mir` las llamadas se distinguen por clase (`call`, llamada directa, `callself`, `callmethod`, `invokeslot`, operación nativa), las asignaciones son `alloc` e inicializaciones de campo, y cada camino frío aritmético o de límites se ve (`checked`, `load`/`store` sin `unchecked`, `cast`).

El traductor tiene un solo camino de entrada a código compilado (`enter_compiled`), una sola caché inline de métodos, una sola llamada a closure y una sola sonda de cadenas.

`jit_note_slow_call` sigue en línea: es el diagnóstico de `vn bench -v`, cuesta el 4,3 % de las instrucciones de `http_routing` y ninguna pasada lo ejecuta en el camino caliente.

### Fase 5: cerrada

El inlining se queda en `from_tir`: ahí se conocen las clases que declaran el método; el MIR no tiene jerarquías y se construye sobre los registros e `ip` del bytecode. Una llamada de interfaz con hasta cuatro clases candidatas se guarda por clase exacta (`classguard`) y el resto de receptores llama como antes.

`class_fields` no tenía llamadas en su bucle: la mejora sale del pase MIR `promote_fields`, que carga los campos escalares antes del bucle, los escribe al salir y antes de cada suma que puede fallar.

| Benchmark | Antes | Después |
|---|---|---|
| `class_fields` (10⁶ vueltas, mínimo) | 1,36 ms | 1,16 ms |
| `class_fields` (10⁸ vueltas, mínimo) | 97 ms | 68 ms |
| `polymorphism` (mínimo) | 85 ms | 72 ms |

### Fase 6: cerrada

`push` en línea entra: en un array joven las referencias y los valores boxed se escriben sin llamar a `jit_array_push`, que queda para crecer, cambiar de representación o anotar la barrera.

| Benchmark (`execute`, mínimo) | Antes | Después |
|---|---|---|
| `gc_alloc` | 15,1 ms | 13,8 ms |
| `dto` | 6,87 ms | 6,22 ms |
| `dto_local` | 6,87 ms | 6,44 ms |

La construcción de cadenas en línea no entra (Ley 22): `jit_build_str` gasta su tiempo en formatear, copiar y reservar; la llamada en sí no aparece en el perfil, así que llevar ese trabajo a Cranelift no tiene una mejora que medir.

El cambio destapó un fallo anterior: la comprobación de objeto joven del JIT no enmascaraba las marcas del GC del byte de estado.

### Línea base (instrucciones de máquina, `vn inspect machine`)

| Programa | Funciones | Instrucciones | Bytes |
|---|--:|--:|--:|
| http_routing | 29 | 39 784 | 222 592 |
| str_ops | 15 | 19 233 | 108 704 |
| generator | 9 | 9 931 | 55 392 |
| json_api_payloads | 1 | 4 848 | 29 584 |
| polymorphism | 10 | 3 668 | 20 752 |
| dto | 3 | 2 690 | 15 360 |
| matrix | 2 | 2 738 | 15 712 |
| class_fields | 2 | 758 | 4 288 |

### Decisión sobre la pregunta 3

El MIR se genera al compilar y se serializa donde hoy va `SsaProto`: la clave de la caché y el compilador en segundo plano ya trabajan sobre esos bytes.
