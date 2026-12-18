# Plan: la compilación JIT sale del camino caliente

Objetivo fijado por el dueño (2026-12-18): el coste de compilar en cada corrida debe ser el
mínimo posible, y todo lo que se pueda resolver antes de ejecutar se resuelve antes.
Sin atajos: se ejecutan las tres fases.

## Dónde se pierde hoy (medido, release, caché JIT apagada)

| Benchmark | Compilación / tiempo de corrida | Cranelift dentro de eso |
| --- | --- | --- |
| `http_routing` | ~26 ms (Cranelift 21,1 ms, 98 KiB de código) | ~80 % |
| `json_api_payloads`, `matrix` | 20–30 % | 75–85 % |

Detalle de `matrix` (`run`, dos bucles):

| Compilación | Cranelift | Bloques / instrucciones |
| --- | --- | --- |
| OSR del bucle 1 | 1,4–1,5 ms | 37 / 616 |
| OSR del bucle 2 (incluye todo el resto) | 1,8–2,4 ms | 164 / 1330 |
| Wrapper de cada OSR | 40–60 µs | 1 / 6 |

Descartado por medición (no volver a probar sin evidencia nueva): flags de Cranelift
(`opt_level`, regalloc, `VN_CLIF_OPT`), `hashbrown` en vez de SipHash, doble lowering
Native→Framed (no ocurre en estos benchmarks), coste de wrapper y host thunk (< 3 %).

Causas estructurales:

1. Cada bucle caliente dispara su propia compilación OSR; la segunda repite trabajo.
2. Toda compilación ocurre síncrona en el hilo de ejecución.
3. El IR por función es grande: `get`/`set`/`push` de arrays expanden discriminante,
   brazo no adoptado y brazos boxed en línea, también en caminos fríos.

## Fase 1: una compilación por función con todos los bucles (hecha)

**Diseño.** La función se compila una vez como imagen `CompileKind::Loops`: un despachador lee
el `ip` pedido (`JitState::osr_ip`) y salta a la cabecera de bucle correspondiente. La región
emitida es la unión de los bucles exteriores; el código lineal entre ellos vuelve al intérprete
por las salidas `LoopExit`. La imagen de llamada (`Call`) es aparte: la activación `Native` no
tiene homes desde donde entrar a mitad. Las entradas `Resume` se compilan por `ip`.

**Medido y descartado.** Quitar el recorte de región (compilar la función entera) multiplicó por
cuatro la compilación del `<module>` de `bench_generator` (1194 bloques).

**Resultado.** `matrix` pasa de 2 compilaciones de `run` a 1 y el bucle triple mejora (~8,6 ms a
~8 ms), pero el tiempo de pared queda empatado o ~1 ms peor: la segunda compilación repetía poco
trabajo. El coste de compilación restante lo atacan las fases 2 y 3.

## Fase 2: IR más pequeño

**Diseño.** Los brazos fríos salen de línea.

1. `emit_get`/`emit_set`/`emit_push` (`from_ssa/arrays/access.rs`): el camino especializado
   por `SsaValue.elem` queda en línea; los brazos boxed y no adoptado pasan a una llamada
   a un helper único por operación (`jit_array_get_slow`, etc.), en bloque `cold`.
2. Igual criterio para el resto de expansiones con brazo raro (conversiones, `CallNativeOp`
   con ruta genérica).
3. Medida previa obligatoria: contar instrucciones y bloques por categoría de operación en
   `run` de `matrix`, `Router.dispatch` de `http_routing` y `<module>` de
   `json_api_payloads`, para atacar lo que pesa y no lo que parece.
4. Se mide en dos ejes: tiempo de Cranelift por función y tiempo de estado estable. Si el
   estado estable empeora más del 2 % en `matrix` o `fib`, el brazo vuelve a línea.

**Criterio de aceptación.** Instrucciones emitidas y `backend_time_ns` bajan de forma
medible en los tres benchmarks que pierden; ningún benchmark en empate o ganado empeora
fuera de su banda (`PRACTICAL_BAND = 0.05`).

## Fase 3: compilar en un hilo de fondo

**Diseño.** El intérprete sigue ejecutando mientras Cranelift compila; al terminar, la
función se publica y la siguiente entrada u OSR la usa.

1. **Separar el contenido inmutable del estado mutable del proto.** Hoy `FunctionProto`
   mezcla bytecode, SSA y constantes con `Cell`/`RefCell`/`Rc` (cachés, contadores,
   `jit_entry`). Se define `ProtoSnapshot: Send + Sync` con lo que el JIT lee (SSA portable,
   constantes serializables, `import_layouts`, `param_kinds`, `register_meta`) y se deja
   el estado mutable solo en el hilo propietario.
2. **Constantes.** `constants: &[VmValue]` contiene valores del heap. El snapshot lleva
   una forma portable (índices y literales); lo que requiera dirección del heap se resuelve
   con relocs (`AbsSym`) al instalar, en el hilo propietario, como ya hace
   `vn_jit_image::install`.
3. **Cola de compilación.** Un pool de hilos (tamaño `min(núcleos/4, 4)`, configurable) con
   cola de prioridad por contador de calentamiento. `lower()` es puro sobre el snapshot y
   devuelve `CodeImage`; `install` sigue en el hilo de ejecución.
4. **Publicación.** El hilo de ejecución sondea la cola de resultados en las mismas
   entradas donde hoy decide compilar (`hot_jit_fn`, `request_osr`) e instala sin bloquear.
   Mientras no hay código, sigue en el intérprete.
5. **Épocas y retiro.** El resultado lleva la época con que se pidió; si cambió, se
   descarta. `retire_code` no cambia.
6. **Determinismo.** El código generado depende solo del snapshot, no del orden de
   llegada. Los tests con JIT usan un modo `VN_JIT_SYNC=1` (compilación síncrona, hoy)
   y la suite corre en ambos.
7. **Procesos cortos.** Si el programa termina antes de que la cola drene, se descarta sin
   esperar. Con la caché persistente activa, los resultados se guardan al terminar cada uno.

**Criterio de aceptación.** `compile in run` en el hilo de ejecución baja a ~0 en
`http_routing`, `json_api_payloads` y `matrix`; el tiempo de pared baja o empata; sin
condiciones de carrera (suite repetida, GC stress, `VN_JIT_SYNC=1` y asíncrono dan la
misma salida).

**Riesgos.** Es el cambio mayor: toca el modelo de propiedad del proto. Se hace en pasos
que compilan y pasan tests cada uno: (a) snapshot + `lower` sobre snapshot, aún síncrono;
(b) cola y pool; (c) publicación asíncrona; (d) ajuste de umbrales de calentamiento, que
cambian cuando la compilación deja de bloquear.

## Orden y compromisos

1. Fase 1 → medir → commit.
2. Fase 2 → medir → commit.
3. Fase 3 en sus cuatro pasos, un commit por paso.
4. Tras cada fase: `verify -Fast`; al cierre, `verify` completo y README regenerado.

Reglas: sin trailers de co-autor; scratch en `%TEMP%` y purga al terminar; pre-alpha, así
que se rediseña en vez de dejar casos pendientes; se mide con corridas alternadas y se
reporta también lo que no mejora.

## Meta

Hoy Varn pierde 4 de 15 (`generator`, `http_routing`, `json_api_payloads`, `matrix`). Tras
las tres fases, esos cuatro se vuelven a medir con `xtask compare`; lo que siga perdiendo
se diagnostica con su causa real (GC del nursery en `http_routing`, reconstrucción de
frames en `generator`) y entra como plan propio.
