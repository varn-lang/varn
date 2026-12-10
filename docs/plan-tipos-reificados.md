# Plan: ningún tipo se borra

Garantía fijada por el dueño (2026-12-10): Varn no borra tipos en ningún momento.
Todo valor responde por su tipo exacto en ejecución, también tras pasar por `dynamic`.

## Dónde se borra hoy (medido)

| Valor | Responde en ejecución |
| --- | --- |
| `u8`, `i8`..`u32` | `int` |
| `f32` | `float` |
| `type UserId = unique int` | `int` |
| `Box<int>`, `Box<str>` | `Box` |
| `Maybe<int>` | `Maybe` |
| `str[]` vacío | también es `int[]` |
| `Map<str, int>` vacío | también es `Map<int, str>` |
| `(x: int) => int` | `function` |

La consecuencia no es solo de consulta. Un `str[]` vacío que pasa por `dynamic`
responde que es `int[]`, admite `push(1)` y queda con un `int` dentro.

## Diseño

1. **Tabla de tipos de ejecución.** Cada tipo (constructor y argumentos) tiene un
   identificador internado, asignado en el enlazado y determinista.
2. **Escalares.** El identificador viaja en los bits libres de la palabra `tag` de
   `VmValue` (la clase ocupa los 8 bajos). Se escribe al meter en caja un valor de
   ancho fijo o `unique`. Igualdad y hash lo ignoran donde la semántica lo pida.
3. **Contenedores.** `Array`, `Map` y `Set` llevan el identificador de sus
   elementos desde que nacen, y toda escritura por una vista sin tipo lo comprueba.
4. **Objetos nominales.** Instancias y variantes llevan el de su instanciación;
   closures el de su firma; `Task`, `Generator` y `Range` el de su elemento.
5. **Código genérico.** Recibe los identificadores de sus parámetros como
   argumentos ocultos.

### Argumentos ocultos o monomorfización

| | Argumentos ocultos (C#, Dart) | Monomorfización (Rust, C++) |
| --- | --- | --- |
| Código | una copia | una por instanciación |
| Métodos genéricos virtuales | sí | no sin programa cerrado (Rust los prohíbe) |
| `import()` dinámico | sin cambios | exige instanciar en ejecución |
| Campos y arrays de `T` | en caja hasta especializar | sin caja |

Recomendación: argumentos ocultos, y especializar después los casos calientes como
optimización. La monomorfización obligaría a quitar métodos genéricos virtuales.

## Fases

Cada una cierra con el corpus, `compare.ps1` antes y después, y sus tests.

1. Contenedores con tipo de elemento. Cierra el agujero de `push`.
2. Escalares: anchos fijos y `unique`.
3. Instanciaciones nominales y argumentos ocultos.
4. Closures, tareas, generadores y rangos.
5. Borrar lo que existe solo por el borrado: los rechazos VN3036 por argumentos y
   parámetros de tipo, `indistinguishable_width`, el rechazo de `unique` bajo `is`
   y el recorrido de elementos de `ShapeTest`, que pasa a comparar identificadores.

Las fases 1 y 2 no dependen de la decisión sobre el código genérico.
