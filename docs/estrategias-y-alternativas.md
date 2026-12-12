# Estrategias de Varn por fase y alternativas

Mapa de qué técnica usa hoy cada fase y qué alternativa moderna existe. Se escribió leyendo el código en `3a32b2fff`. Cada afirmación marcada **[código]** se comprobó en las fuentes; las marcadas **[medido]** salen de mediciones propias con cachés vacías; las marcadas **[hipótesis]** no están demostradas. Ningún dato de este documento es evidencia de auditoría (Ley 12): sirve para decidir qué medir.

Veredicto de cada alternativa: **Adoptar** (ganancia clara y barata), **Medir primero**, **Costoso** (cambia cimientos), **Descartado** (ya medido y rechazado).

---

## 1. Léxico y sintaxis

| Hoy | Alternativa | Veredicto |
|---|---|---|
| Escáner escrito a mano, tokens tipados, tabla de palabras clave **[código]** `vn-lexer/src/scanner`, `keywords.rs` | Generador (logos) o tablas DFA | Sin ganancia esperable: léxico no aparece en los perfiles. No tocar. |
| Parser descendente recursivo con tabla de precedencias `Prec` (precedence climbing) **[código]** `vn-parser/src/expressions/precedence.rs` | Parser incremental con árbol sin pérdida (rowan/tree-sitter) | Solo si el LSP necesita reparse incremental. Hoy no es cuello de botella. |
| AST en arenas **[código]** (contrato Ley 0) | Igual | Ya es la técnica moderna. |

## 2. Binder, tipos y checker

| Hoy | Alternativa | Veredicto |
|---|---|---|
| Binder produce `ModuleInterface` portable por nombres, sin IDs internos **[código]** | Consultas incrementales tipo salsa (memoización por consulta) | **Medir primero**: ayudaría al LSP y a recompilaciones parciales, no a `vn run` en frío. |
| Cachés de bytecode, tipos y std por hash de identidad del código fuente de los crates **[código]** `vn-toolchain` | Igual | Correcto. Ya evita recompilar. |
| Checker con genéricos instanciados y varianza **[código]** `checker_generics.rs`, `variance.rs` | Monomorfización perezosa guiada por uso | Ya hay pase `monomorphize` en el compilador **[código]**. |
| Compilación del std en paralelo con `thread::scope` **[código]** `stdlib_image.rs` | Paralelizar también módulos del usuario por grafo de imports | **Medir primero**: ganancia solo en proyectos grandes. |

## 3. TIR, SSA y optimizador

| Hoy | Alternativa | Veredicto |
|---|---|---|
| TIR tipado → SSA con dominadores, liveness e IC (inline caches) **[código]** `vn-compiler/src/ssa` | Igual | Base correcta. |
| Pases: plegado de constantes, algebraico, CSE, DCE, LICM, escape, guardas redundantes, campos fijos, monomorfizar **[código]** `vn-compiler/src/passes` | GVN completo, análisis de rangos más fuerte, desvirtualización guiada por tipos exactos | **Medir primero**. Los tipos son exactos (sin subtipado de anchura), así que la desvirtualización ya es casi gratis donde aplica. |
| Análisis de escape existe **[código]** `passes/escape.rs` | Sustitución escalar de agregados (SROA): quitar la asignación entera cuando el objeto no escapa | **Adoptar si el análisis ya prueba no-escape**: elimina asignaciones, que es lo que más pesa en `http_routing`/`json_api_payloads` **[hipótesis]**. Hay que medir cuántos sitios cubre. |
| Generadores con bloques partidos y congelado/descongelado de marcos **[código]** `ssa/suspend.rs` | Máquina de estados sin copiar el marco (RFC 0009) | Aceptado en RFC; el generador ya empata con Bun, prioridad baja. |

## 4. Bytecode e intérprete

| Hoy | Alternativa | Veredicto |
|---|---|---|
| Bytecode de registros con palabras de 16 bits **[código]** `vn-interp` | Igual | Correcto (menos instrucciones que pila). |
| Despacho por `match op` dentro de un bucle **[código]** `vn-interp/src/lib.rs:112` | Despacho enhebrado / tail calls (`become`) | **Medir primero**: el intérprete es solo 1,1–2,5x más lento que el JIT en la mayoría de benchmarks **[medido]**; ganaría poco. |
| Superinstrucciones | Fusionar secuencias frecuentes | **Medir primero**, mismo motivo. |
| Valor de 16 bytes `{tag, payload}` con cadenas cortas de hasta 14 bytes en el propio valor **[código]** `vn-types/src/vm_value` | NaN-boxing (8 bytes) | **Descartado en la práctica**: Varn tiene enteros de 64 bits y `u64` propios; NaN-boxing no los admite sin caja. El valor de 16 bytes es la decisión correcta aquí. |

## 5. JIT

| Hoy | Alternativa | Veredicto |
|---|---|---|
| Cranelift, un solo nivel de optimización, compilación síncrona **[código]** `vn-jit` | Compilador de línea base rápido + nivel optimizado | **Costoso**. El 90 % del coste de compilar está en el backend de Cranelift **[medido]**; un nivel base barato atacaría exactamente eso. Es la palanca real contra la compilación cara. |
| Tiering: 1–2 llamadas con bucle, 128 sin bucle, OSR a las 1000 vueltas **[código]** `settings.rs` | Umbrales por función con estimador de beneficio | **Descartado** por ahora: el estimador probado no movió nada y los umbrales globales intercambian benchmarks **[medido]**. |
| Compilación en segundo plano | Hilo de compilación | **Descartado** **[medido dos veces]**: se compila en un hilo a partir de los mismos bytes que identifican la entrada de la caché (sin tipos nuevos). Suite completa correcta, pero el techo es −9 % en `http_routing` y −4 % en `json_api_payloads`, ±0 en el resto, con 1, 2 o 4 hilos: el límite no es el paralelismo sino ejecutar en el intérprete mientras se compila. Ningún veredicto contra Bun cambia. |
| Caché de código nativo en disco, sellada por ejecutable **[código]** | Igual | Ya cierra la mayor parte de la brecha en frío (columna "cached" cerca de Bun). |
| Binario de distribución con LTO fat y PGO entrenado con la suite **[código]** `scripts/dist-build.ps1` | Igual | Hecho. La columna de `compare` mide `release`, no el binario real: conviene medir `dist`. |

## 6. Memoria y recolección (donde más se puede ganar)

| Hoy | Alternativa | Veredicto |
|---|---|---|
| **Bump allocation** por clase de tamaño en carriles, con lista libre antes, inline en el JIT **[código]** `heap/cells/alloc.rs`, `clif/from_ssa/alloc_instance.rs` | Igual | Ya está. No falta. |
| Generacional **no móvil**: la juventud es una lista `born: Vec<HeapRef>` más conjunto recordado y aristas **[código]** `heap/young.rs` | Nursery de copia (semiespacio o evacuación): el coste del GC menor es proporcional a los **supervivientes**, no a los nacidos | **Costoso** y el más relevante. Hoy cada objeto nacido se visita al barrer. La complicación: `MapKey` hashea la dirección del objeto **[código]**, así que mover rompe los mapas. Solución de fondo: hash de identidad guardado en el objeto (cabecera), o hash por contenido para claves. Se rechazó antes por esto. |
| Mark-sweep en bloques, barrido incremental con presupuesto **[código]** `heap/cells/sweep.rs`, `minor.rs` | Bloques con bits de marca por línea (Immix): reutiliza huecos contiguos, mejor localidad | **Medir primero**. Es el camino intermedio sin mover objetos. |
| Tamaño de nursery adaptativo por supervivencia **[código]** `gc.rs` `adapt_nursery` | Igual | Ya está. |
| Memoria nueva sin reutilizar: ~49 000 fallos de página en `http_routing` **[medido]** | Reusar primero los bloques recién barridos (siguen calientes y mapeados); liberar al SO con retraso | **Adoptar tras medir**. Barato. `MIMALLOC_PURGE_DELAY` no tuvo efecto **[medido]**, así que el coste está en el propio heap, no en mimalloc. |
| Payloads fuera del carril: `Box`/`Rc`/`Arc` en `BoundMethod`, `EnumVariant`, `BigInt`, `Decimal`, `Closure`, `Class`, `Module`, `Generator`, `Task` **[código]** `heap/obj.rs`; cadenas largas con `Rc<String>` o `RuntimeString` **[código]** `heap/str.rs` | Poner el payload en la celda o en el mismo bloque | **Medir primero**: contar bytes por carril frente a mimalloc en `http_routing`. Las celdas con `Rc` obligan a ejecutar `Drop` al barrer (`STATE_NEEDS_DROP`). |
| Arrays tipados (`Int`, `u64`, empaquetados) **[código]** `vm_array.rs` | Igual | Ya está. |
| Internado de cadenas | Igual | Ya está. |
| Barrera de escritura y conjunto recordado **[código]** | Barrera con tarjetas (card marking) | **Medir primero** solo si el conjunto recordado aparece en perfiles. |

## 7. Concurrencia y tareas

| Hoy | Alternativa | Veredicto |
|---|---|---|
| Planificador de tareas en un hilo, `@parallel` con aislados sin memoria compartida **[código]** `exec/scheduler`, `task/` | Igual | Modelo correcto (sin carreras, como Erlang/Dart isolates). |
| Generadores y async por máquina de estados (pendiente RFC 0009) | Igual | Ver §3. |

## 8. Herramientas y distribución

| Hoy | Alternativa | Veredicto |
|---|---|---|
| Serialización `postcard`, hash `xxh3`, `sha2` **[código]** `Cargo.toml` | Igual | Adecuado. |
| `xtask compare` mide `release` con cachés vacías por runtime **[código]** | Medir también el binario `dist` con PGO | **Adoptar**: refleja lo que se entrega. |
| Mediciones en máquina ruidosa (la velocidad cambia hasta 2x entre estados de energía) **[medido]** | Contadores de hardware o medir instrucciones en lugar de tiempo | **Adoptar para A/B finos**: menos ruido que el reloj. |

---

## Corregido tras escribir este documento

- **Upvalues como `Rc<RefCell>` fuera del heap** (commit `8135690c8`): sostenían ciclos de cierres y el GC menor los conservaba todos (20 millones de iteraciones: 5 552 MB; ahora 295 MB). Ya son `HeapObj::Upvalue`.
- **`young_cells` y `young_lazies` siguen el mismo patrón** que tenía `young_upvalues`: listas laterales que se recorren como raíces en cada GC menor sin comprobar que su dueño siga vivo **[código]**, y los `Rc` de tareas, generadores, clases, módulos y cierres siguen fuera del ciclo de vida del heap. No he medido si fugan; es el siguiente candidato.

## Dónde creo que se pierde algo

1. **Memoria joven.** El coste de un GC menor crece con lo que nació, no con lo que sobrevive, y la memoria reciclada vuelve dispersa por la lista libre. Es la hipótesis principal para `http_routing` y `json_api_payloads` **[hipótesis]**.
2. **Compilación de Cranelift.** Es el coste dominante en frío y no hay nivel barato.
3. **Asignaciones que el análisis de escape podría eliminar.** Falta medir qué fracción de los sitios de asignación cubre hoy.

## Orden propuesto

1. Medir: bytes por carril frente a mimalloc, fallos de página por bloque nuevo o reciclado, sitios de asignación sin escape.
2. Reusar primero bloques recién barridos.
3. Sustitución escalar donde el escape lo permita.
4. Immix (bits de marca por línea) si el barrido sigue pesando.
5. Nursery de copia con hash de identidad, solo si lo anterior no basta.
6. Nivel base del JIT, solo si la compilación en frío sigue dominando.

## Medido y decidido después de escribir este documento

- **Hilo que prepara bloques** (`f4d2ef67e`): adoptado. `http_routing` -9,1 %, `json_api_payloads` -7,0 %, `csv_pipeline` -5,6 %.
- **Nivel base de JIT**: descartado. El nivel más barato de Cranelift compila 14,5 ms menos en `http_routing` pero ejecuta 23 ms más lento; las 16 funciones son calientes y se recompilarían.
- **`opt_level=none` solo para funciones sin bucles**: descartado. Mediana -2 % en 15 benchmarks, dentro del ruido (±3 %).
- **Nursery distinto**: descartado. Uno menor empeora `http_routing` y `gc_alloc`; uno mayor mejora `http_routing` -6,5 % pero empeora `json_pure` +17 %.
- **Barrido joven en otro hilo**: inviable. Suelta `Rc` (no `Send`, contadores compartidos con objetos vivos) y muta las listas libres del asignador.
- **Escape / sustitución escalar para `http_routing`**: sin objeto. El 41 % de las asignaciones son `Map`, se guardan en objetos retenidos, y crear mapas ya está a la par de Bun.
- **Marcado por tarjetas**: pospuesto. Exige pasar el índice por unos 35 puntos de barrera (intérprete y JIT); un sitio olvidado corrompe el heap. Solo gana ~10 % en reescrituras de arrays viejos de millones de elementos.
- **Tareas dentro del ciclo de vida del heap**: pospuesto. Coste medido ~6 % solo en bucles que crean cientos de miles de tareas.
