# RFC 0006: nursery por bloques y cards para objetos viejos

- Estado: draft
- Autor: carlos-burelo
- Fecha: 2026-12-02

## Resumen

El minor GC deja de barrer celda por celda a través de `born: Vec<HeapRef>` y de reescanear enteros los contenedores viejos: el nursery vive en bloques propios que se barren con bitmaps, y los contenedores viejos marcan cards sucias en vez de entrar completos al conjunto recordado.

## Motivación

Medido con `VN_GC_TRACE=1` sobre `tests/benchmarks/gc` (perfil release, 2026-12-02):

| minor GC | celdas nacidas | mark | sweep | total |
|---|---|---|---|---|
| w3 #2 | 5.59M | 12.6 ms | 41.3 ms | 54.0 ms |
| w5 #2 | 2.45M | 1.6 ms | 8.6 ms | 10.2 ms |

El sweep es el 77-85 % del minor GC y cuesta unos 8 ns por celda muerta. El mark es casi irrelevante. Auditado sobre el código:

1. `heap/minor.rs: sweep_young` recorre `born` y por cada celda muerta ejecuta `CellSpace::release` (clase, estado, `old_bytes`, flags, free-list, cola de reutilizables): lee y escribe cada celda muerta.
2. El JIT empuja a `born` leyendo el layout interno de `Vec<HeapRef>` (`VEC_PTR_OFF`, `VEC_LEN_OFF`, `VEC_CAP_OFF` en `vn-jit/.../alloc_instance.rs` y `build_object.rs`). `Vec` no garantiza ese layout; `YoungGen::probe_born_layout` lo comprueba en runtime. Es una dependencia de representación (Ley 2 en espíritu, Ley 14).
3. `heap/young.rs: remembers_whole` es verdadero para todo salvo `Map` y `Set`. Un `Node[]` viejo de 4M elementos con una sola escritura joven se reescanea entero en cada minor y sigue recordado mientras apunte a algo joven. `w5` (ventana de 500k) es ese patrón.
4. `edges` no deduplica: escrituras repetidas al mismo par llenan `EDGE_CAP` (65 536) y degradan a "remembered whole". Hay dos mecanismos (`edges` y `remembered`) para un solo hecho: qué viejos apuntan a jóvenes.

## Diseño

### A. Nursery por bloques

- Cada size-class tiene dos lanes: la joven (la que lee el JIT) y la vieja (la que usa `alloc_old`). Los bloques de la lane joven se llaman bloques de nursery. `SIZE_CLASS_STRIDE` y los offsets de `vn_types::cell` se actualizan en el mismo commit.
- Cada bloque lleva un bitmap `minor_marks` junto al `marks` mayor. `mark_young` marca en el bitmap, no en la cabecera, y el sweep de un bloque lee palabras de 64 celdas.
- La promoción sigue siendo en sitio (el nursery copiante sigue descartado: `MapKey` hashea por dirección). Tras un minor:
  - un bloque de nursery sin supervivientes y sin celdas `NEEDS_DROP`/`SIDE_TABLE` se resetea en O(1) (bump al inicio, free-list vacía);
  - uno con supervivientes se recorre solo por los bits muertos; las celdas muertas sin drop pasan a la free-list sin pasar por `release`, y el bloque se une a la cola de reutilizables ya existente;
  - las celdas con `SIDE_TABLE` o `NEEDS_DROP` siguen el camino de `release`.
- `born: Vec<HeapRef>` desaparece. El conteo para `limit_cells` pasa a un contador de bytes de la lane joven. `probe_born_layout` y `VEC_*_OFF` se borran si ya no tienen otro uso.

### B. Cards para contenedores viejos

- `Array` de referencias y `Object` grandes tienen una tabla de cards (una por chunk de 512 elementos o campos). La barrera marca la card y empuja el contenedor a `remembered` una sola vez.
- El minor reescanea solo las cards sucias y las limpia si ya no apuntan a nada joven.
- `Map` y `Set` usan el mismo mecanismo con la card por bucket-range, y `edges`, `EDGE_CAP`, `seed_edges` y `remembers_whole` se eliminan.
- La barrera sigue siendo código Rust: los helpers del JIT la llaman, así que el JIT no cambia por esta parte.

## Ganancia y verificación

- Objetivo del sweep: menos de 2 ns por celda muerta sin drop. Se mide con `VN_GC_TRACE=1` en `w3` y `w5` (columna `young_sweep`), contra un worktree base con el `vn.exe` copiado junto a `std`.
- Objetivo de cards: un benchmark nuevo con un array viejo de 4M referencias y una escritura joven por minor. El tiempo de minor debe dejar de crecer con el tamaño del array. Hoy es O(n).
- Sin regresión fuera del ruido (Ley 22) en `compare.ps1` y `http_routing`, con mediana de 15 corridas intercaladas.
- Corrección: `verify.ps1` completo, con el cuadrante GC de estrés 256 y el verificador de invariantes. `verify.rs` gana comprobaciones de bitmaps y cards.

### Perfil de `sweep_young`

Perfil quick, 5 ejecuciones. La traza ya separa las fases: `young_sweep` domina el minor (w3 29.6 de 47.0 ms; w5 22.9 de 30.0 ms) y `old_sweep` es despreciable (0.01 ms). Con una sonda temporal (no commiteada) que recorre `born` leyendo solo cabeceras antes del sweep:

| ns por celda nacida | w3 | w5 |
|---|---|---|
| lectura de cabeceras, primera pasada | 1.6-1.8 | 1.7-2.1 |
| lectura de cabeceras, segunda pasada | 1.6-1.8 | 1.7-2.1 |
| sweep real a continuación | 3.9-4.4 | 3.9-5.0 |

Recorrer las celdas cuesta unos 1.7 ns y la segunda pasada no es más barata que la primera, así que ese recorrido es un suelo para cualquier sweep por celda. El resto, unos 2.5 ns, es la lógica de `release`. Bajar claramente de 2 ns exige no visitar las celdas muertas: el reset de bloque del diseño A. `w5` promueve 2 celdas en su segundo minor, el caso en el que casi todos los bloques de nursery quedarían enteramente muertos. Falta medir qué fracción de bloques queda así en cargas con supervivientes dispersos.

## Qué se borra

`born`, `probe_born_layout`, `born_len_byte_offset`, `VEC_PTR_OFF`/`VEC_LEN_OFF`/`VEC_CAP_OFF` (si nadie más los usa), `edges`, `EDGE_CAP`, `seed_edges`, `remembers_whole`, y el `MINOR_MARK` en la cabecera.

## Alternativas

- **Nursery copiante:** descartado, `MapKey` hashea por dirección y mover objetos obligaría a rehashear.
- **Solo acelerar `release` sin cambiar el layout:** no basta. La etapa 0 quitó `forget_identity`, un segundo camino redundante con `record_dead` + `forget_swept`, y el sweep no cambió (perfil quick, 15 corridas intercaladas, mediana de la suma por ejecución: `w5` 23.4 ms antes y después; `w3` 29.0 y 30.4 ms, dentro del ruido). La inferencia, aún sin perfilar, es que el coste es tocar cada celda muerta; para evitarlo hace falta el reset por bloque del diseño A.
- **Marcado incremental o concurrente del major:** otro proyecto; no resuelve el coste medido en el minor.

## Preguntas abiertas

- ¿El JIT puede hacer el bump inline sobre la lane joven sin la rama de "bloque lleno" actual, o conviene mantener la llamada al helper al agotar el bloque?
- Tamaño de card: 512 elementos es un punto de partida, hay que medir 128/256/512 en el benchmark nuevo.
- Los bloques de nursery con supervivientes quedan mezclados con celdas ya viejas: ¿se re-clasifican como bloques viejos tras dos minors, o se mantienen en la lane joven hasta que se vacíen?
