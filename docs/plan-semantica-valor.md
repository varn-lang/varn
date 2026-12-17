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
- **Un campo de `class` es inmutable por defecto y `mut` lo abre.** `struct`, records y tuplas no llevan modificador de campo: manda el enlace. `readonly` queda solo en posición de tipo.
- **`readonly T[]`, `ReadonlyMap` y `ReadonlySet` son vistas de solo lectura.** No garantizan que otro alias no mute el contenido.
- **`tokens.json` se genera desde `vn-core`** (`xtask/src/syntax.rs`).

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

## Hueco abierto, sin diseño cerrado

- **Un `struct` no puede proteger un invariante.** No tiene constructor, así que no existe un tipo de valor validado (por ejemplo, un porcentaje entre 0 y 100). Swift, Kotlin y C# lo permiten.
- Cualquier solución tiene que mantener la propiedad de que `with` no puede romper el invariante.

## Orden de ejecución

1. (hecho) Interfaces nominales en runtime.
2. (hecho) Parámetros inmutables.
3. (hecho) Mutabilidad de campos.
4. (hecho) Tuplas actualizables con `let`.
5. (hecho) `as` numérico.
6. (hecho) `for...of`.
7. (hecho) `unknown` y `Error`.
8. `JsonValue`.
9. (hecho) Mutadores `void`.
10. (hecho) Palabras suaves.

**Cómo se trabaja cada punto:**
- Cada punto es un commit atómico (Ley 9).
- Empieza con un test de integración que falla en `tests/*.test.vn` o en `tests/errors/`.
- Migra `std`, ejemplos y tests en el mismo commit (Leyes 15 y 18).
- Corrige `docs/semantica.md`, que hoy contradice al código en la conformidad de interfaces y en la mutabilidad de campos.
