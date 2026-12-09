# Plan: contratos entre checker, TIR y backend

Objetivo: corregir de raíz las fronteras entre fases, sin importar coste ni plazo.
Cada fase se da por terminada cuando el camino antiguo está borrado (Ley 8).

## Diagnóstico

Medido sobre `10eacbe18` con `vn inspect phases -p tir:check` en 537 archivos de
`tests/*.test.vn` y `std/**/*.vn`. No se auditó el interior del checker.

Lo que se conserva: dependencias en un solo sentido, `vn-compiler` sin AST ni
checker, TIR con `ty` y `res` en cada nodo, SSA, despacho casi todo estático
(69.408 estáticos, 384 por nombre).

### P1. `BackendTy` no expresa todos los tipos

11.568 de 161.955 nodos (7,1 %) son `BackendTy::Dynamic(DynReason)`.

| Razón | Nodos | Por nombre |
| --- | ---: | ---: |
| function type | 3189 | 0 |
| task | 2502 | 0 |
| declared | 1086 | 19 |
| class object | 986 | 10 |
| object type | 836 | 40 |
| union | 767 | 2 |
| runtime | 657 | 0 |
| type parameter | 538 | 7 |
| interface | 327 | 234 |
| generator | 270 | 0 |
| task handle | 233 | 0 |
| range | 144 | 0 |
| boxed | 29 | 0 |
| unrecorded | 4 | 32 |
| core member | 0 | 40 |

Función, task, task handle, class object, generador y range suman 7324 nodos (63 %)
y son tipos que el checker conoce. El backend decide según la razón, así que
`DynReason` es un segundo sistema de tipos dentro del comodín.

### P2. La salida del checker son tablas laterales

`vn-emit` recibe el AST original más `expr_table`, `call_mappings`,
`annotation_types`, `declared_types`, `ty_table` y `Desugarings`
(`vn-sem/src/output.rs`).

- Unas tablas se indexan por `AstId` y otras por posición en el texto (`u32`):
  `extension_calls`, `extension_members`, `extension_set_members`,
  `inherited_getters`, `inherited_fields`, `spread_methods`, `declared_types`.
- `vn-emit` vuelve a bajar tipos a partir de ellas y rellena huecos con
  `Dynamic(Unrecorded)` en vez de fallar. Viola la Ley 6.
- Cada característica nueva añade un mapa.

### P3. La representación se deriva en varios vocabularios

`BackendTy`, `SlotKind`, `SlotClass`, `ScalarRepr`, `ArrayStorage`, `TypeDesc`.
`SlotClass::of_kind` manda `Bool`, `Char` y `Str` a la misma clase que `Dynamic`
(`vn-types/src/register_meta.rs`).

### P4. Dos ejecutores

El intérprete ejecuta bytecode y el JIT compila desde `PortableSsa`. La semántica
de cada operación se implementa dos veces. Falta decidir si se mantiene.

## Principio de diseño

El checker entrega un árbol en el que cada decisión ya está escrita. La fase
siguiente no consulta tablas, no vuelve a derivar tipos y no puede encontrar
huecos.

Referencia (Ley 21): Roslyn produce un bound tree, Rust baja HIR a THIR y MIR,
Swift pasa de un AST tipado a SIL. Se adopta la idea común. No cambia la sintaxis.

## Fases

### Fase 0. Medición y trinquete

- `scripts/dyn-ratchet.ps1` pasa `tir:check` por `tests/*.test.vn` y `std` y lo
  compara con `scripts/dyn-ratchet.allow`, una línea por archivo y razón.
- La comparación es exacta: subir falla, y bajar también hasta que la línea base
  se actualice con `-Update`, para que lo ganado no se pierda.
- `verify.ps1` lo corre como paso `dyn-ratchet`.
- Línea base de rendimiento con `tests/benchmarks/scripts/compare.ps1`.

Hecho cuando: la tabla de P1 se reproduce con un comando.

### Fase 1. `BackendTy` completo

Orden, un tipo por vez: función (unificando `Dynamic(Callable)` con `Fn(SigId)`),
task, task handle, generador, range, class object.

Por cada uno: variante nueva en `vn-tir/src/ty`, bajada en `vn-emit/src/ty/lower.rs`,
forma portable, verificador, `from_tir` (`describe.rs`, `checked_values.rs`),
`register_meta.rs` y borrado de la razón.

#### 1.1 Función

Causa: `vn-emit/src/ty/lower.rs` baja `TypeKind::Fn` a `Dynamic(Callable)` y
descarta la firma. `Fn(SigId)` solo aparece en funciones enlazadas y de
namespaces, porque las firmas viven en `TirModule::signatures`, fuera de
`TyTable`, y `lower_type` no puede crearlas. `portable.rs` además trata `Fn` como
no portable.

Pasos, un commit cada uno:

1. Hecho. Las firmas viven en `TyTable`, deduplicadas e inmutables, y
   `TirModule::signatures` no existe.
2. Hecho. `Fn` tiene forma portable entre módulos.
3. Hecho. `lower_type` baja `TypeKind::Fn` a `Fn(SigId)`, los métodos de las
   formas llevan su firma y el verificador compara funciones estructuralmente.
   "function type" pasó de 3189 a 128 nodos.
4. Hecho. Declaraciones, decoradores, método heredado y constructor de variante
   llevan su tipo. Las funciones nativas no necesitaron tabla propia: el checker
   ya registra su tipo; el respaldo de `native_global_ty` queda como
   `Unrecorded` y se elimina en la fase 2.
5. Hecho. `DynReason::Callable` no existe y `unrecorded` no subió.

#### 1.2 Range

Hecho. `BackendTy::Range(TyId)` sustituye a `Dynamic(Range)`; "range" pasó de 144
nodos a cero.

#### 1.3 TaskHandle

Hecho. `BackendTy::TaskHandle(TyId)` sustituye a `Dynamic(TaskHandle)`; "task
handle" pasó de 233 nodos a cero.

#### 1.4 Task

Hecho. `BackendTy::Task(TyId)` sustituye a `Dynamic(Awaitable)`; "task" pasó de
2502 nodos a cero. `TirFunction::body_return_ty` es la única definición de lo que
retorna el cuerpo de una función `async`. Al tipar la tarea salió que los métodos
de extensión perdían `async` y `*` (corregido aparte).

Los métodos, `get` y `set` de extensión llevan la firma que registra el binder,
y un setter sin getter se puede asignar.

#### 1.5 Generator y AsyncGenerator

Hecho. `BackendTy::Generator` y `BackendTy::AsyncGenerator` sustituyen a
`Dynamic(Yields)`; "generator" quedó en cero. El cuerpo de un generador no tiene
tipo de retorno: su `return` se descarta en runtime.

El checker rechaza `return <valor>` dentro de un generador (`VN3041`); `return`
solo detiene la iteración. Comparación: C#, Dart y Kotlin lo prohíben; Python lo
entrega en `StopIteration`, que Varn no tiene.

#### 1.6 ClassObject

Hecho. `BackendTy::ClassObject(TyId)` sustituye a `Dynamic(ClassObject)`. Sigue en
la clase de registro dinámica: un valor de clase no siempre es un objeto del heap,
y tratarlo como referencia provoca un fallo de segmentación.

La fase 1 está completa.

### Fase 2. Clasificar las razones restantes

Para `declared`, `object type`, `union`, `runtime`, `type parameter`, `interface`,
`boxed`, `core member`, `spread`, `index signature`, `host boundary`,
`awaitable` y `unrecorded`, decidir caso por caso:

- tipo estático que falta (se añade variante),
- valor realmente dinámico en una frontera (se queda, con nombre propio),
- hueco del compilador (se corrige y se convierte en error interno).

`unrecorded` desaparece siempre. El acceso a un miembro de `interface` es una
frontera real y se queda (2.2).

Hecho cuando: cada razón que quede describe una frontera real del lenguaje.

#### 2.1 Huecos medidos como `unrecorded`

Parcial. No queda ninguna expresión `unrecorded`, pero la medición no contaba
declaraciones: al contarlas quedan 2014 (globales, parámetros, locales,
retornos y campos). Huecos de expresiones ya cerrados: Eran tres
huecos: los miembros abstractos no tenían slot de vtable; una superclase
importada que ningún tipo nombraba dejaba al hijo sin la vtable heredada (se
ejecutaba el método equivocado); `this` de una extensión sobre un record no
llevaba tipo. La VM reserva ahora la vtable que calcula el TIR.

La vtable de una clase importada se sigue derivando aparte en
`foreign_collect.rs`; se unifica en la fase 3.

El corpus ya no produce ningún `unrecorded`, la auditoría por posiciones quedó
sin posiciones silenciosas y el tipo `Error` ya no llega al emisor desde la
suite ni los ejemplos (venía de un spread que llenaba parámetros fijos y de un
parámetro de tipo rellenado con el `Error` de su llamador).

El LSP ya solo baja a TIR un documento sin errores. Se sondearon los casos que
parecían legítimos (constructor sobre padre nativo, `super` nativo, global
nativo como valor, desestructuración): el único que producía `unrecorded` era
la posición sobre `str`, ya corregido.

Hecho. `DynReason::Unrecorded` no existe: cada reserva de `vn-emit` es una
búsqueda que no puede fallar. Las sondas encontraron firmas sin registrar en los
métodos y accesores `static` de enums y clases.

#### 2.2 Interfaz

Hecho sin cambiar el despacho. Un record cumple una `interface` por tener sus
campos y una vista `ReadonlyArray<Named>` no copia el array, así que la posición
de un miembro no se conoce al compilar ni hay un punto de conversión donde fijar
una tabla. Una tabla por tipo en ejecución se construiría por nombre, igual que la
caché en línea, que ya resuelve cada sitio una vez por forma.

Medido el 2026-12-08: 237 accesos (195 campos, 42 llamadas). Hasta 8 formas por
sitio el coste es el de un acceso monomórfico; con 16 o 64 formas es entre 5 y 9
veces mayor.

### Fase 3. Árbol tipado como salida del checker

**Decisión: son dos niveles, un árbol tipado (HIR) y el TIR.**

- El HIR es la salida del checker. Habla en tipos del checker, conserva la forma
  del lenguaje y lleva escritas la resolución de cada nombre, las coerciones, los
  argumentos ya ordenados y el plan de cada desazucarado. Lo consumen `vn-emit`,
  el LSP y el linter.
- El TIR sigue siendo el IR del backend, en `BackendTy` y sin identidades del
  checker (Ley 2). `vn-emit` queda como una bajada pura HIR → TIR: desazucara,
  pero no evalúa ni busca tipos, como ya exige la matriz de fases.
- Se descarta que el checker emita TIR: mezclaría en un nivel las reglas del
  lenguaje con las necesidades del backend, y el LSP no puede trabajar sobre un
  árbol ya desazucarado.
- El HIR es exhaustivo por construcción: no existe un nodo "sin tipo". Un hueco
  es un error de compilación de Rust en el checker, no un `Unrecorded` en
  `vn-emit`. Un programa con errores usa un nodo de error explícito.
- Antes de definir sus nodos se audita el interior del checker.

- Migrar por construcciones: literales, nombres, llamadas, miembros, asignación,
  patrones, clases, módulos. Cada migración borra sus tablas.
- El LSP consume el mismo árbol; `expr_types` por posición se sustituye.

Hecho cuando: `Desugarings`, `expr_table`, `call_mappings` y `expr_types` no
existen, y `vn-emit` no recibe el AST, las anotaciones ni `BindResult`.

### Fase 4. Una sola derivación de representación

- Una función de `BackendTy` a representación; registros, layout de campos,
  arrays y descriptores salen de ella.
- `bool` y `char` dejan la clase dinámica; `str` pasa a referencia.

Hecho cuando: no hay dos sitios que decidan la representación de un tipo, y
`compare.ps1` no muestra regresión.

### Fase 5. Ejecutores

**Decisión: se mantienen intérprete y JIT, con la semántica definida una vez.**

- El intérprete es el que da arranque, depuración y plataformas sin JIT. Quitarlo
  ataría el lenguaje a la compilación nativa.
- Hoy cada operación se implementa en `vn-interp` y en `vn-jit`. La semántica de
  cada una pasa a una sola función del runtime que ambos llaman; el JIT solo
  expande en línea el camino rápido.
- La paridad se comprueba por diferencia en cada operación (intérprete contra
  JIT), no solo por la suite.
- El bytecode sigue derivándose del mismo SSA que compila el JIT.

Hecho cuando: ninguna regla semántica vive dos veces y hay prueba diferencial.

## Reglas de ejecución

- Commits atómicos directamente en `main`, sin ramas ni worktrees.
- En cada commit: compilar, `vn test` y el trinquete. `verify.ps1` solo al final
  del trabajo y antes de un push.
- Fases 1 y 2 en orden. La 3 y la 4 tienen diseño escrito antes de tocar código.

## Pendientes fuera de este plan

- `CellTable::write()` es una función segura que entrega `&mut` desde `&self`; el
  mismo patrón está en `ObjData::shape`/`set_shape` y conviene auditar
  `ExecCtx::globals_mut`.
- Reducción de `unsafe` en `jit_frame.rs` y en los helpers del JIT.
- Caché global (forma, miembro) para sitios con más de `IC_WAYS` formas. No se ha
  medido que un programa real llegue ahí.
- Un `match` baja su caso de agotamiento (`no_match_arm`,
  `vn-emit/src/body/stmt_match.rs`) como una llamada a `MatchError` tipada
  `Dynamic(Runtime)`, aunque el último brazo sea `_`. Repro:
  `const y = match (3) { 1 => 2, _ => 0 }` da 2 nodos `runtime` en `tir:check`.
- El resto de un patrón de array (`const [a, ...rest] = xs`) se lee con
  `tail_read` (`vn-emit/src/body/pattern_bind.rs`), que llama a `slice` por
  nombre.
