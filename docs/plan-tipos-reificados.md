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

1. **Contenedores con tipo exacto. Hecha**, salvo lo que depende de la fase 2.
2. Argumentos de tipo en código genérico.
   - **Los de una clase: hechos.** La instancia se sella al construirse con los
     argumentos de cada clase genérica de su cadena, y sus métodos los leen de
     `this`.
   - **Los de una función, propia o importada: hechos.** Cada función genérica tiene un
     parámetro oculto tras los declarados; la llamada le pasa una ficha que el
     código no puede fabricar. Quien llama sin conocerla (función usada como
     valor, callback, `|>`) deja `T` sin reclamar, nunca equivocado.
   - Faltan: métodos genéricos (y `lib.f()` tras `import * as lib`), funciones con `rest` o
     decorador, valores de función con instanciación conocida, closures, structs
     construidos con literal o `with` y variantes de un enum genérico.
3. Instanciaciones nominales (`Box<int>`, `Maybe<int>`). Hoy `as Box<int>` y
   `as Box<dynamic>` se rechazan y el nombre a secas entrega argumentos
   desconocidos, que no admiten escrituras. Con la instancia llevando sus
   argumentos, esas pruebas pasan a ser respondibles.
4. Escalares: anchos fijos y `unique`.
5. Closures, tareas, generadores y rangos.
6. Borrar lo que existe solo por el borrado: `TypeDesc::Erased`, los rechazos
   VN3036 por argumentos y parámetros de tipo, `indistinguishable_width` y el
   rechazo de `unique` bajo `is`.

## Pendiente de la fase 1

- El sellado es una llamada nativa por nacimiento: `http_routing` pasa de unos
  160 a unos 205 ms (+30 %); el resto de la batería queda dentro del ruido. Se
  quita con una instrucción propia que el JIT resuelva en línea.
- Sellar una instancia genérica cuesta otra llamada nativa y le quita al
  optimizador la posibilidad de no reservarla: un millón de `new Box<int>` en un
  bucle pasa de unos 25-35 a 60-65 ms. La misma instrucción lo resuelve.
- Llamar a una función genérica construye la ficha con otra llamada nativa,
  use o no `T`: un millón de llamadas pasa de unos 17 a 46 ms. La misma
  instrucción lo resuelve.
- El mensaje de un `as` fallido dice `got 'Array'` en vez del tipo que lleva.
