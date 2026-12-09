# Plan: modelo de objetos

Objetivo: que cada palabra del lenguaje signifique una sola cosa y que la
superficie sea la de TypeScript donde Varn no gana nada alejándose.

## Modelo

| | Estructural, sin nombre | Nominal |
| --- | --- | --- |
| Valor (igualdad por contenido, hashable) | record `{ a: 1 }` / `{ a: int }`, tupla `[1, "x"]` / `[int, str]` | `struct` |
| Referencia (identidad) | | `class`, `T[]`, `Map`, `Set` |
| Contrato | `interface` | |

- `type` es solo un alias: da nombre a una expresión de tipo y nunca crea
  identidad nominal.
- `interface` es el único tipo abstracto. Una clase la cumple solo si la
  implementa; un record la cumple si tiene al menos sus campos. `type X = { ... }`
  es exacto: sus valores tienen exactamente esos campos. No se fusionan dos
  declaraciones con el mismo nombre (VN4002).
- `{ ... }` en un valor es un literal de struct o de clase cuando el tipo esperado
  es nominal, y un record en cualquier otro caso. En un tipo es siempre un record.
- `[a, b]` en un valor es una tupla cuando el tipo esperado es una tupla, cuando
  es el sujeto de un `match`, cuando se destructura por posición sin resto
  (`const [a, b] = [x, y]`, `[a, b] = [x, y]`) o cuando se compara con una tupla,
  y un array en cualquier otro caso. Un tipo esperado de array gana siempre.
  `[A, B]` en un tipo es siempre una tupla; `T[]` es el array.
- Un patrón `[a, b]` o `{ a }` toma su forma del tipo que destructura.

## Por qué

- `#{}` y `#[]` venían de la propuesta de Records y Tuples de JavaScript, que
  necesitaba `#` porque `{}` ya era un objeto mutable por referencia. En Varn un
  `{}` sin tipo nominal esperado era un error, así que `#` no distinguía nada.
- Comparación (Ley 21): Swift separa tupla y struct, y struct y protocol; Rust
  separa struct y trait; C# separa record, tipo anónimo e interface; Go usa
  `type X struct` frente a `type X interface`. Ninguno usa la misma palabra para
  datos y contrato. TypeScript solapa `type` e `interface` por herencia de
  JavaScript (declaration merging); Varn no lo hereda (Ley 23).
- Verificado antes de empezar: las claves de `Map` con tupla o record son
  estructurales en todos los caminos, y un record se copia al asignarse, al
  guardarse en un array y al pasarse como argumento. No hace falta cambiar su
  semántica, solo su escritura.

## Pasos

Un commit por paso, cada uno con el corpus migrado y la suite en verde.

1. Records sin `#`: `{ ... }` en tipos, valores y patrones. `#{` se rechaza con
   un `ForeignForm`. Se borran `is_hash` y `RecordRequiresHash`.
2. Tuplas sin `#`: `[A, B]` en tipos, tupla contextual en valores, patrones que
   siguen al tipo destructurado. `#[` se rechaza con un `ForeignForm`. Se borra la
   distinción sintáctica entre patrón de array y de tupla.
3. `interface`: cerrado sin pista. La fusión de declaraciones ya se rechazaba
   (VN4002). La pista hacia `type X = { ... }` para una interfaz con solo campos y
   sin `implements` se descartó: esa interfaz no es redundante, es el contrato
   abierto "cualquier record con al menos estos campos", y el alias exacto
   rechazaría a quien pasa un record más ancho (`regalloc-interference.test.vn`
   lo demostró al migrarla). Se reparó en el camino que un alias genérico no
   tomaba los defaults de sus parámetros.
4. `interface` estático (fase 2.2 de `plan-contratos-checker-backend.md`):
   abierto, pendiente de decidir si se mantiene su criterio de cierre. Medido el
   2026-12-08: 237 accesos por nombre (195 campos, 42 llamadas).
   - Una tabla en el punto de conversión no es viable: `Dog[]` se ve como
     `ReadonlyArray<Named>` sin copiarse y `T extends Named` acepta records, así
     que no hay un punto donde envolver el valor.
   - Una tabla por tipo en ejecución sí es viable, pero se construye por nombre
     la primera vez, como la caché en línea actual. Solo aporta en sitios que
     desbordan la caché.
   - Reparado en el camino: un sitio se daba por megamórfico a la quinta forma
     con una caché de 8.
   - Lo que queda por ganar: con 16 o 64 formas un acceso cuesta entre 5 y 9
     veces uno monomórfico. Una caché global (forma, miembro) lo cubriría.

## Hecho cuando

- No existe `is_hash` ni `RecordRequiresHash`, y ni el corpus ni `std` contienen
  `#{` o `#[`.
- Ningún acceso a una interfaz se resuelve por nombre en runtime.

## Encontrado en el camino

- Un `match` baja su caso de agotamiento (`no_match_arm`,
  `vn-emit/src/body/stmt_match.rs`) como una llamada a `MatchError` tipada
  `Dynamic(Runtime)`, aunque el último brazo sea `_`. Repro:
  `const y = match (3) { 1 => 2, _ => 0 }` da 2 nodos `runtime` en `tir:check`,
  dentro o fuera de un cierre. No depende de records ni de tuplas. Pertenece a la
  bajada de `match`.
- El resto de un patrón de array (`const [a, ...rest] = xs`) se lee con
  `tail_read` (`vn-emit/src/body/pattern_bind.rs`), que llama a `slice` por
  nombre. Entra en el paso 4.
