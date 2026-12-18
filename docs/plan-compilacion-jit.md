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

## Fase 3: compilar en un hilo de fondo (hecha)

El hilo de ejecución sigue interpretando mientras un pool compila, e instala el código en
la siguiente entrada u OSR que lo consulta.

- **Snapshot.** El worker recibe el proto serializado con postcard (la misma forma que ya
  era la clave de la caché), las constantes como bits (`VmValue` es `Copy`; lo que apunta
  al heap se resuelve con relocs al instalar), los helpers y el tipo de compilación. No se
  introduce un `ProtoSnapshot` aparte: los bytes del proto ya son esa forma inmutable.
- **Cola.** `vn-tier/src/background.rs`: `núcleos/4` hilos, entre 1 y 4, orden FIFO.
- **Handle.** El proto guarda un `Rc<dyn PendingCompile>`; si cambia la época o el proto
  muere, el handle se suelta y el resultado se descarta. No hay tabla global.
- **Síncrono.** `VN_JIT_SYNC=1` compila en el hilo de ejecución; `verify` lo corre como
  cuadrante QY. Las entradas de reanudación (`CompileKind::Resume`) compilan siempre en
  síncrono.
- **Caché.** El worker persiste cada imagen al terminarla.
- **Medida.** `compile in run` pasa a ser el tiempo que el hilo de ejecución gasta
  compilando e instalando.

**Desviaciones.** La cola no tiene prioridad por calentamiento ni tamaño configurable. Los
pasos (a)–(c) van en un solo commit: por separado, (a) y (b) no tenían consumidor. El paso
(d) no cambia umbrales: `VN_JIT_OSR` en 50, 100 y 300 queda dentro del ruido.

**Resultados** (pared p50 frente a la línea base previa al plan): `http_routing` −10 a
−12 %, `json_api_payloads` −9 %, `task_spawn` −9 %; `matrix` +1 a +2 ms; el resto, ruido.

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
