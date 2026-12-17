# Plan: coherencia de valor, mutabilidad, conversiones e iteración

Resultado de una auditoría (2026-12-17) hecha ejecutando `vn` y leyendo el checker y los tests. Cada punto dice qué hace hoy el código, por qué es incorrecto y cuál es la regla nueva. El coste de rehacer código no se tuvo en cuenta.

## Lo que ya es correcto y no cambia

- **Valor y referencia.** `str`, `struct`, records `{...}`, tuplas y enums son valores. `class`, `T[]`, `Map` y `Set` son referencias (`vn_sem::types::is_value_product`, `is_reference_object`).
- **`const`.** Fija el enlace. En un valor impide actualizar sus campos y en una referencia no.
- **Actualizar un campo de un valor.** `p.x = 5` es azúcar de `p = p with { x: 5 }` (`value_update.rs`).
- **`struct`.** No tiene constructor ni métodos que modifiquen `this`. Se transforma con `with`.
- **`as` es el cast comprobado del lenguaje.** Baja de tipo en clases, sale de `unknown` y entra y sale de `unique`. Si el valor no es del tipo destino, falla en runtime.
- **Inferencia por unión sin pérdida.** `[1, 2.5]` es `(int | float)[]` y `f(1, "a")` da `T = int | str`.
- **Interfaces nominales en el checker.** Las cumplen solo las clases y los structs que las declaran con `implements`.
- **`readonly T[]`, `ReadonlyMap` y `ReadonlySet` son vistas de solo lectura.** No garantizan que otro alias no mute el contenido.
- **`tokens.json` se genera desde `vn-core`** (`xtask/src/syntax.rs`).

## 1. Interfaces nominales también en runtime

**Hoy:**
- `class B { name: str }`, que no declara `implements Named`, no pasa como `Named` en el checker.
- Pero `(b as dynamic) as Named` funciona en runtime: `as` comprueba la forma, no la declaración.
- `is Named` se rechaza (VN3036) con el argumento de que una interfaz no tiene identidad en runtime.

**Por qué está mal:**
- El checker y el runtime aplican reglas de conformidad distintas, que es justo lo que prohíbe la Ley 23.
- El argumento de VN3036 es falso: un valor de tipo interfaz es siempre una instancia de clase o struct, y sus `implements` se conocen en runtime.

**Regla:**
- `x is I` y `x as I` comprueban la conformidad declarada, directa o heredada.
- Ninguna comprobación de forma decide si un valor cumple una interfaz.
- VN3036 deja de aplicarse a las interfaces y sigue aplicándose a los records.

**Referencia:** C#, Kotlin, Swift, Dart y Rust (`dyn Trait`) prueban la conformidad declarada.

## 2. Parámetros inmutables

**Hoy:**
- `value_update.rs` trata `SymbolKind::Parameter` igual que un `let`.
- `function f(s: S) { s.x = 9 }` compila, actualiza la copia local y la mutación se pierde.
- `xs = [0]` sobre un parámetro también compila.

**Por qué está mal:**
- Es una mutación que compila y no hace nada.
- Contradice la regla que ya rige `this` en un struct, que es el parámetro implícito y no se puede modificar.

**Regla:**
- Un parámetro es un enlace `const`.
- Reasignarlo, o actualizar campos de un parámetro de tipo valor, es un error. La pista es "devuelve un valor nuevo o usa `with`".
- Un parámetro de referencia permite mutar el objeto (`xs.push(1)`).

**Descartado:** parámetros por referencia (`inout` de Swift, `&mut` de Rust). Abrirían una segunda vía de mutación y exigirían análisis de exclusividad, punteros a lugares y restricciones en closures. Con valores funcionales, `s = step(s)` es la forma coherente.

## 3. Mutabilidad de campos

**Hoy:**
- `interface`: inmutable por defecto, `mut` lo abre y `readonly` es error (VN2002).
- `class`: mutable por defecto, `readonly` lo cierra y `mut m: int` se lee como una propiedad llamada `mut`.
- Tipo record: `{ readonly x: int }` existe, pero `p with { x: 5 }` se lo salta.
- `struct`: `readonly x` se acepta y se ignora (`s.x = 3` compila).

**Por qué está mal:**
- Son el mismo concepto con dos palabras y valores por defecto opuestos.
- En un tipo de valor, la mutabilidad de un campo no significa nada: actualizar el campo es reemplazar el valor entero, así que manda el enlace.

**Regla:**
- **Tipos de valor** (`struct`, records, tuplas): ningún modificador de campo. Su mutabilidad es la del enlace (`let` o `const`). `readonly` y `mut` en sus campos son error.
- **`class` e `interface`**: inmutable por defecto, y `mut` lo abre.
  - Un campo inmutable se asigna una vez, en el constructor de la clase que lo declara.
  - `readonly` como modificador de campo pasa a `ForeignForm`, con la pista "quita `mut`".
- **Conformidad:**
  - Un campo `mut` cumple un miembro inmutable, que es covariante.
  - Uno inmutable no cumple un miembro `mut`.
  - Un getter cumple un miembro inmutable, y un getter con setter cumple uno `mut`.
- `readonly` queda solo en posición de tipo, para las vistas (`readonly T[]`).

**Referencia:** Kotlin (`val`/`var`), Rust (inmutable por defecto), Swift (la mutabilidad de un struct es la del enlace).

## 4. Tuplas actualizables con `let`

**Hoy:** `let r = { n: 1 }; r.n = 2` compila, pero `let t: [int, int] = [1, 2]; t[0] = 5` da "tuples are immutable".

**Por qué está mal:** los dos son valores estructurales y reciben reglas distintas.

**Regla:**
- `t[0] = 5` sobre un `let` es azúcar de reemplazar la tupla, igual que en un record.
- El índice tiene que ser un literal dentro de rango, como en la lectura.
- Con `const` sigue siendo error (`tuple-is-immutable.vn` usa `const`).

## 5. `as` numérico: exacto hacia enteros, sin desbordar hacia floats

**Hoy:**
- `300 as u8` lanza `IntegerOverflow`.
- `7.5 as int` trunca a `7`.
- `9007199254740993 as float` redondea.
- `1e300 as f32` da `Infinity`.

**Por qué está mal:** el mismo operador tiene cuatro políticas, tres de ellas con pérdida silenciosa, en un lenguaje donde `as` es el cast comprobado.

**Regla:**
- Hacia un tipo entero, el valor tiene que representarse exactamente: sin parte fraccionaria, sin `NaN` y dentro de rango. Si no, falla.
- Hacia un tipo float, se redondea al más cercano (IEEE 754), pero un resultado infinito a partir de un valor finito falla. Es la misma regla que ya rige los literales `f32`.
- Truncar se escribe `Math.trunc(x) as int`. Envolver y saturar se piden por nombre, igual que en la aritmética (`wrappingAdd`, `saturatingAdd`).
- No se añade `as?`: `x is T ? x : null` ya lo expresa para tipos. Para anchos numéricos, que `is` no distingue, el sondeo sin excepción es `T.tryFrom(x): T?`.

**Referencia:** Swift (`Int(x)` lanza, `Int(exactly:)`), Rust (`as` silencioso es un error reconocido; `TryFrom`), Kotlin.

## 6. Un solo protocolo de iteración: `for...of`

**Hoy:**
- `for (x in ...)` da valores sobre arrays, `Set` y `str`.
- Da pares `[k, v]` sobre `Map`.
- Da **nombres de campo como `str`** sobre instancias y records.
- `for...of` se rechaza. `k in m` es la pertenencia de clave en un `Map`.

**Por qué está mal:**
- Son tres semánticas bajo una misma forma.
- Recorrer nombres de campo es reflexión por nombre en el bucle del lenguaje.
- `in` significa "claves" en `k in m` y "valores" en el bucle.

**Regla:**
- `for (const x of it)` recorre los valores de un iterable, y es la única forma.
  - `Map` da entradas `[k, v]`, con `keys()` y `values()` disponibles.
  - Rangos: `for (const i of 0..n)`.
- Las instancias y los records no son iterables. Sus nombres de campo se piden a `std:reflect`.
- `for (... in ...)` pasa a `ForeignForm::ForIn`, con la pista "usa `of`".
- `in` conserva un solo sentido: pertenencia de clave.

**Referencia:** la forma de TS (`of` para valores, `in` para claves), y además la coherencia interna con `k in m`.

## 7. `unknown` como tipo superior, y `Error` interno

**Hoy:**
- El tipo superior se llama `dynamic`: todo entra y nada sale sin cast.
- `unknown` se rechaza con una pista hacia `dynamic`.
- Cuando la inferencia falla, el checker devuelve ese mismo tipo (`if ([])` informa `dynamic[]`).

**Por qué está mal:**
- En Dart y C#, `dynamic` significa despacho sin comprobar, lo contrario de lo que hace Varn.
- La semántica de Varn es exactamente la de `unknown` en TS.
- Usar el tipo superior como resultado de una inferencia fallida mezcla dos hechos (Ley 6).

**Regla:**
- `dynamic` pasa a llamarse `unknown`. `dynamic` pasa a `ForeignForm`, con la pista hacia `unknown`.
- Una inferencia fallida produce un tipo `Error` interno: unifica con todo, no se imprime y suprime los diagnósticos en cascada. Ningún mensaje muestra un tipo que el usuario no escribió.
- `[]` sin tipo esperado es VN3030 en cualquier posición.

## 8. Datos sin tipo inmutables: `JsonValue`

**Hoy:**
- `Json.parse<dynamic>` produce colecciones mutables sin tipo, que toman el tipo del primer cast.
- Después de `d as (int | str)[]`, `d as int[]` falla aunque los datos valen para ambos.

**Por qué está mal:**
- El cast es un efecto secundario: cambia el tipo del objeto para todos sus alias.
- El resultado depende del orden de los casts.

**Regla:**
- `Json.parse(text): JsonValue`, un enum inmutable (`Null`, `Bool`, `Number`, `Str`, `Array`, `Object`) que se recorre con `match`.
- `Json.parse<T>(text): T` valida y construye colecciones nuevas con su tipo exacto.
- Desaparece el sellado por cast.

**Referencia:** `serde_json::Value`, `Codable` de Swift, `JsonElement` de kotlinx.serialization.

## 9. Mutadores de colecciones devuelven `void`

**Hoy:** `xs.sort()` y `xs.reverse()` mutan y devuelven el mismo array, así que `const s = xs.sort()` es un alias del original.

**Regla:**
- Un método o muta y devuelve `void`, o devuelve un valor nuevo y no muta.
- Las operaciones que sacan un elemento (`pop`, `shift`, `remove`) devuelven el elemento o `null`.
- Las versiones que copian son `toSorted()`, `toReversed()` y `toSpliced()`.

## 10. Un solo mecanismo de palabras suaves

**Hoy:**
- Hay dos mecanismos: `ContextualKeyword`, que es un identificador comparado por texto, y 26 palabras clave que `TokenKind::can_be_identifier()` acepta como identificador (`await`, `is`, `as`, `type`, `mut`, `of`...).
- `tokens.json` llama "keywords" a palabras que no son reservadas.

**Regla:**
- Cada palabra tiene una sola categoría en la tabla de `vn-core`: reservada, suave o foránea.
- El lexer, el parser y `tokens.json` leen esa categoría.
- Test: toda reservada se rechaza como identificador, y toda suave se acepta.

## Hueco abierto, sin diseño cerrado

- **Un `struct` no puede proteger un invariante.** No tiene constructor, así que no existe un tipo de valor validado (por ejemplo, un porcentaje entre 0 y 100). Swift, Kotlin y C# lo permiten.
- Cualquier solución tiene que mantener la propiedad de que `with` no puede romper el invariante.

## Orden de ejecución

1. Interfaces nominales en runtime.
2. Parámetros inmutables.
3. Mutabilidad de campos.
4. Tuplas actualizables con `let`.
5. `as` numérico.
6. `for...of`.
7. `unknown` y `Error`.
8. `JsonValue`.
9. Mutadores `void`.
10. Palabras suaves.

**Cómo se trabaja cada punto:**
- Cada punto es un commit atómico (Ley 9).
- Empieza con un test de integración que falla en `tests/*.test.vn` o en `tests/errors/`.
- Migra `std`, ejemplos y tests en el mismo commit (Leyes 15 y 18).
- Corrige `docs/semantica.md`, que hoy contradice al código en la conformidad de interfaces y en `for...in`.
