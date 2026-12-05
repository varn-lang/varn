# RFC 0009: generadores como máquina de estados

- Estado: accepted
- Autor: carlos-burelo
- Fecha: 2026-12-04

## Resumen

El compilador baja cada `function*` a una función de reanudación sobre un objeto de estado tipado, y desaparece la copia de frames en `yield`.

## Motivación

Un millón de `yield` cuesta unos 52 ns por valor; en Bun, 18 ns. El perfil reparte el coste entre `jit_generator_leave`, `park_generator`, `freeze_into`, `thaw_from`, `enter_generator` y la búsqueda del punto de entrada JIT en cada reanudación. La función medida tiene muy pocos registros, así que el coste está en la maquinaria de suspensión y no solo en los datos copiados.

El pase `passes/state_machine` no construye una máquina de estados: parte bloques y calcula un `state_size` que la VM nunca lee.

## Diseño

La sintaxis y la semántica no cambian.

1. **Estado explícito en SSA.** Todo valor vivo a través de algún `yield`, incluidos los parámetros de bloque, recibe un slot de estado con su clase (`Gpr`, `Fpr`, `Ref`, `Dyn`). Se escribe al definirse y se lee antes de cada uso. Ningún valor SSA cruza una suspensión, así que no hace falta reconstruir SSA.
2. **Suspender es retornar.** `yield v` guarda el número de estado y retorna `v`.
3. **Reanudar es llamar.** La entrada de la función salta según el estado a la continuación correspondiente y recibe la señal de cierre como argumento.
4. **Handlers.** Cada continuación vuelve a abrir los `try` que la envolvían antes de seguir.
5. **Capturas.** Una variable capturada por un closure vive en una celda cuya referencia ocupa un slot de estado.
6. **Objeto generador.** Contiene closure, número de estado y slots. El GC lo traza por las clases de su layout.

El CFG resultante puede ser irreducible, porque una continuación puede caer dentro de un bucle. Antes de implementar hay que revisar cada análisis que asume reducibilidad: `licm`, dominadores, `loop_hoist` del JIT y el verificador SSA.

Las funciones `async` que no son generadoras siguen suspendiendo frames. En un `async function*`, tanto `yield` como `await` son suspensiones de la máquina de estados.

## Ganancia y verificación

- Menos de 20 ns por `yield` en el micro de un millón de valores, medido alternando ejecuciones antes y después.
- `next()` pasa a ser una llamada directa, candidata a inlining.
- La suite completa en la matriz de `verify.ps1`, con estrés de GC, y tests de integración nuevos: `yield` dentro de `try`/`finally`, cierre anticipado de un bucle, variables capturadas modificadas entre dos `yield`, `yield*`, y excepciones lanzadas después de reanudar.

## Qué se borra

`jit_generator_enter`, `jit_generator_leave`, `jit_yield`, `entered_generators`, la rama de generadores síncronos de `freeze_into`/`thaw_from`, las entradas OSR `Resume` de generadores y el pase `state_machine` actual junto con `state_size`.

## Plan de commits

1. Slots de estado en SSA, bytecode e intérprete, con su verificador.
2. Lo mismo en el JIT y en AOT.
3. Cambio de los generadores al nuevo camino y borrado del anterior en el mismo commit.

Los pasos 1 y 2 añaden operaciones sin productor; no se publican sin el 3.

## Alternativas

- **Optimizar `freeze_into`/`thaw_from`.** Reduce el coste pero mantiene la maquinaria por reanudación.
- **Un `FrameStore` por generador.** Los upvalues abiertos direccionan la pila del contexto, así que intercambiar pilas los rompe.

C# y Kotlin compilan generadores y corrutinas a máquinas de estados, y Dart lo hace en su compilador nativo. Se adopta esa forma porque es estática y no necesita soporte de suspensión en la VM.

## Decisión sobre `async function*`

Entran en este cambio, en el mismo esfuerzo que los síncronos. Su `await` interno es también una suspensión de la máquina de estados.
