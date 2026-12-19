# Auditoría: valores boxeados, comprobaciones y llamadas a helpers

Medida el 2026-12-19 sobre `cf37564e4`, Windows x86-64, 31 programas de `tests/benchmarks/vn`.

## Conclusión

1. En la mayoría de los benchmarks el tiempo no está en el código compilado, sino en el runtime en Rust. Cambiar de backend no lo toca.
2. Los helpers de Varn a Rust pesan en tres sitios: construir cadenas, `push` de arrays y reanudar generadores.
3. Los valores boxeados no aparecen en los bucles numéricos calientes.
4. Las comprobaciones sí cuestan en `matrix`: se repiten en cada iteración aunque son invariantes del bucle.

## Método y límites

- Estático: `vn inspect clif` y `vn inspect machine` de cada programa.
- Dinámico: `vn profile` (build `profiling`) y `vn bench -v`, con y sin `VN_JIT_SYNC=1`.
- Las categorías salen de las ~40 funciones que lista el perfil, así que no suman 100.
- No hay contador de helpers ejecutados: el peso dinámico es el `self%` del perfil.
- No se comparó el código máquina con el de Bun. Las ganancias no están estimadas; el `self%` es su techo.
- **Defecto del instrumento:** `fib` da 99,9 % de `self` en `fib` y solo 52 % "en código compilado" (igual `multiple`). No se investigó la causa; esa columna no es fiable para recursión.

## 1. Dónde va el tiempo (% de muestras)

| Benchmark | Compilado | Intérprete | GC | Memoria y copias | Serialización | Cadenas |
|---|--:|--:|--:|--:|--:|--:|
| math | 99 | 0 | 0 | 0 | 0 | 0 |
| class_fields | 94 | 5 | 0 | 0 | 0 | 0 |
| array_ops | 81 | 7 | 0 | 10 | 0 | 0 |
| matrix | 66 | 30 | 0 | 1 | 0 | 0 |
| polymorphism | 57 | 3 | 32 | 4 | 0 | 0 |
| sort_objects | 38 | 1 | 2 | 12 | 0 | 2 |
| collection_pipeline | 33 | 25 | 0 | 18 | 3 | 5 |
| http_routing | 22 | 4 | 17 | 12 | 2 | 11 |
| dto | 16 | 18 | 0 | 39 | 1 | 10 |
| generator | 14 | 9 | 0 | 3 | 0 | 0 |
| str_ops | 11 | 13 | 2 | 15 | 2 | 37 |
| gc_alloc | 7 | 2 | 0 | 58 | 2 | 22 |
| json_native | 7 | 4 | 0 | 23 | 38 | 9 |
| word_freq | 5 | 4 | 2 | 12 | 0 | 16 |
| csv_etl | 2 | 10 | 0 | 18 | 20 | 8 |
| json_api_payloads | 1 | 14 | 0 | 18 | 27 | 14 |
| json_pure | 1 | 0 | 14 | 14 | 43 | 9 |

`generator`: además, 58 % en la maquinaria de generadores.

## 2. Valores boxeados

- Las instrucciones de CLIF que mueven un valor de 128 bits son el 7–14 % del total. Es un recuento estático e incluye caminos fríos.
- `matrix`, `fib`, `math` y `class_fields` operan en sus bucles con `int` y `float` crudos, y los campos se leen como escalares (`Rect.area` son dos cargas y un `vmulsd`).
- Los valores boxeados siguen en la frontera con los helpers: el resultado vuelve por memoria (`ctx+0x2d8/0x2e0`) y se comprueba su tag.

No se midió cuántas operaciones boxeadas se ejecutan.

## 3. Comprobaciones

| Sitio | Qué se ve | Juicio |
|---|---|---|
| `fib` | desbordamiento, profundidad y pila | Necesarias y baratas |
| `matrix`, bucle interno | por iteración: nulidad de cada array, `cmp` del tipo de almacenamiento (`== 1`), índice calculado con `imul` por 150, y variables recargadas de la pila; unas 27 instrucciones | **Sobra la mayoría**: son invariantes y no se sacan del bucle |
| `class_fields` | `seto; test; jne` en vez de `jo`; punteros recargados de la pila; safepoint en cada vuelta | Margen pequeño |
| `matrix`, antes del bucle | carga y derrama `jit_array_get_fast` cuatro veces sin usarlo ahí | Código muerto |
| `Map`/`Set` (`word_freq`) | `sealed_element` llama a `heap.type_desc`, que **clona el `TypeDesc`** en cada operación con un valor escalar (`heap/structs.rs:122`, `exec/reified.rs:131`) | **Defecto claro**: 9,2 % + 3,6 % del benchmark |

## 4. Llamadas a helpers

Sitios estáticos más frecuentes en el código máquina:

| Helper | Sitios | Camino |
|---|--:|---|
| `convert` | 1020 | Frío: se llama solo si falla la comprobación de tag |
| `jit_note_slow_call` | 507 | Instrumentación de perfil presente en el código de producción |
| `jit_call_leave` | 316 | Camino indirecto de llamada |
| `add`, `mul`, `sub` | 139 | Frío: el reintento tras un desbordamiento |

Peso dinámico (`self%` de los `jit_*`):

| Benchmark | Total | Principal |
|---|--:|---|
| generator | 28,0 | `jit_generator_leave` 19,7 |
| gc_alloc | 17,7 | `jit_build_str` 15,7 |
| dto_local | 11,0 | `jit_build_str` 8,7 |
| dto | 8,7 | `jit_build_str` 6,9 |
| word_freq | 7,2 | `jit_str_concat` 4,5 |
| str_ops | 7,1 | `jit_build_str` 4,1 |
| http_routing | 6,7 | `jit_array_get_fast` 3,0 |
| new_retained | 6,0 | `jit_array_push` 5,9 |
| resto | ≤ 5,7 | |

En `sort_objects`, `call_compiled_direct` (llamada de Rust a un comparador compilado) tiene 15,5 % de `self`.

## 5. Tamaño del código y compilación

- `http_routing` (240 líneas) genera 39 784 instrucciones en 29 funciones, unas 165 por línea.
- Compilarlas cuesta 25–37 ms de una ejecución de ~150 ms.
- Buena parte son caminos fríos repetidos en línea (las filas de `convert` y `jit_note_slow_call`). No se midió qué fracción del tiempo de compilación son.

## 6. Espera al compilador

Con compilación en segundo plano se interpretan entre 5 y 17 veces más instrucciones que con `VN_JIT_SYNC=1`, pero el tiempo total cambia poco: `sort_objects` 274 → 259 ms, `http_routing` empeora 149 → 166 ms. No es un frente prioritario.

## 7. Qué hacer, por orden

1. `sealed_element`: dejar de clonar `TypeDesc`. Cambio pequeño.
2. `jit_build_str` y concatenación: el helper más caro en cinco benchmarks.
3. Sacar del bucle las comprobaciones de array y reducir `k * n` a una suma (`matrix`).
4. Generadores sin frame (ya diseñado en `plan-ejecucion-restante.md`).
5. Mover `convert` y la instrumentación de llamadas lentas a un bloque frío compartido por función.
6. `jit_array_push` y la llamada Rust → comparador (`new_retained`, `sort_objects`).

Fuera del JIT, y con más peso que casi todo lo anterior en sus benchmarks: parseo y escritura de JSON y CSV, y el GC en `polymorphism`, `http_routing` y `json_pure`.

## Sobre el backend

Los puntos 1, 2, 4 y 6 son runtime o contrato con el runtime: LLVM no los cambiaría. El punto 3 es donde un backend con más optimizaciones ayudaría, y también se puede resolver en el SSA de Varn.
