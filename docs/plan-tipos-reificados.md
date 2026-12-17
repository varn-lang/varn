# Plan: ningún tipo se borra

Garantía fijada por el dueño (2026-12-10): Varn no borra tipos en ningún momento.
Todo valor responde por su tipo exacto en ejecución, también tras pasar por `unknown`.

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

La consecuencia no es solo de consulta. Un `str[]` vacío que pasa por `unknown`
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

## Por dónde seguir (anotado el 2026-12-10)

La fase 3, antes que los casos sueltos que quedan de la 2: es lo que más se nota
al usar el lenguaje, porque `x is Box<int>` se rechaza aunque la instancia ya
lleva sus argumentos. Las variantes de un enum genérico todavía no los llevan.

## Fases

Cada una cierra con el corpus, `compare.ps1` antes y después, y sus tests.

1. **Contenedores con tipo exacto. Hecha**, salvo lo que depende de la fase 2.
2. Argumentos de tipo en código genérico.
   - **Los de una clase: hechos.** La instancia se sella al construirse con los
     argumentos de cada clase genérica de su cadena, y sus métodos los leen de
     `this`.
   - **Los de una función, propia o importada: hechos.** Cada función genérica tiene un
     parámetro oculto tras los declarados; la llamada le pasa una ficha que el
     código no puede fabricar. Quien llama sin pasarla (callback, `|>`) deja `T`
     sin reclamar, nunca equivocado.
   - **Los de un método de clase, propio o importado: hechos.** Instancia,
     estático, `super` y override. La entrada de la vtable dice si el método los
     recibe, y su cuerpo los combina con los de la clase.
   - **Destino conocido solo al ejecutar: hecho.** Interfaz, unión, función o
     método usados como valor y `lib.f()` tras `import * as lib`. La ficha va
     tras los parámetros declarados en la firma que ve quien llama; si la
     implementación tiene menos parámetros, `T` queda desconocido, y si tiene
     opcionales de más, ahí se lee `null`.
   - Faltan: métodos de enum y de extensión, funciones o métodos con `rest` o
     decorador, una genérica pasada como callback (`map(identity)`), closures,
     structs construidos con literal o `with` y variantes de un enum genérico.
3. Instanciaciones nominales (`Box<int>`, `Maybe<int>`). Hoy `as Box<int>` y
   `as Box<unknown>` se rechazan y el nombre a secas entrega argumentos
   desconocidos, que no admiten escrituras. Con la instancia llevando sus
   argumentos, esas pruebas pasan a ser respondibles.
4. Escalares: anchos fijos y `unique`.
5. Closures, tareas, generadores y rangos.
6. Borrar lo que existe solo por el borrado: `TypeDesc::Erased`, los rechazos
   VN3036 por argumentos y parámetros de tipo, `indistinguishable_width` y el
   rechazo de `unique` bajo `is`.

## Pendiente de la fase 1

- Un tipo que se conoce entero al compilar es una constante del bytecode, que
  la VM resuelve al cargar la función; sellar es escribirlo en la cabecera, en
  línea en el JIT. Siguen pagando una llamada nativa los tipos que nombran una
  clase o un enum, los que dependen de un `T` y los contenedores anidados.
- Sellar una instancia genérica le quita al optimizador la posibilidad de no
  reservarla: un millón de `new Box<int>` sin escape pasa de unos 18 a 34 ms.
- El mensaje de un `as` fallido dice `got 'Array'` en vez del tipo que lleva.

## Defecto abierto: la identidad de un tipo recursivo depende de la posición

Un contenedor que nace con un tipo recursivo y se prueba contra el mismo tipo
desenrollado una vez tiene dos identidades distintas, así que `as` lo rechaza:

```varn
type Folder = { label: str; kids: Folder[] }
const leaf: Folder[] = []
const a: Folder = { label: "a", kids: leaf }
const u: unknown = a
print((u as Folder).label)
```

Falla con `type mismatch: expected '{ label: str, kids: { label: str, kids: Folder[] }[] }', got 'object'`.
El mismo dato decodificado con `Json.parse<Folder>` pasa, porque su identidad se calcula
bajo el alcance del propio tipo. La identidad de un tipo recursivo tiene que ser una
sola, la del alias, y no la de su desarrollo hasta la profundidad en que se mire
(`Canon::of` en `crates/vn-vm/src/exec/reified.rs`, rama `TypeDesc::Enclosing`).
Es la fase 3 de este plan.
