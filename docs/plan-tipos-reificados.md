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

## Cimiento de la palabra `tag` (hecho)

El identificador de tipo viaja en los bits libres de `VmValue.tag` (desplazado 32
bits). `bits_eq` y el hash lo ignoran, los comparadores del JIT lo enmascaran y
un único punto del compilador (`widen_for`) estampa cuando un valor de tipo
estático estrecho pasa a `unknown`, unión, interfaz o `T` en caja. Los strings
`unique` se copian a un string de heap sin compartir para poder llevarlo.

## Fases

Cada una cierra con el corpus, `compare.ps1` antes y después, y sus tests.

1. **Contenedores con tipo exacto. Hecha**, salvo lo que depende de la fase 2.
2. Argumentos de tipo en código genérico.
   - **Los de una clase: hechos.** La instancia se sella al construirse con los
     argumentos de cada clase genérica de su cadena, y sus métodos los leen de
     `this`.
   - **Los de una función, propia o importada: hechos.** Cada función genérica tiene un
     parámetro oculto tras los declarados; la llamada le pasa una ficha que el
     código no puede fabricar. Quien llama sin pasarla (una función dinámica sin
     firma conocida) deja `T` sin reclamar, nunca equivocado; un callback y un
     `|>` la reciben ya atada.
   - **Los de un método de clase, propio o importado: hechos.** Instancia,
     estático, `super` y override. La entrada de la vtable dice si el método los
     recibe, y su cuerpo los combina con los de la clase.
   - **Destino conocido solo al ejecutar: hecho.** Interfaz, unión, función o
     método usados como valor y `lib.f()` tras `import * as lib`. La ficha va
     tras los parámetros declarados en la firma que ve quien llama; si la
     implementación tiene menos parámetros, `T` queda desconocido, y si tiene
     opcionales de más, ahí se lee `null`.
   - **Métodos de enum y de extensión: hechos.** Métodos, getters, setters y
     operadores de extensión reciben, tras los suyos, los argumentos que el
     receptor fija a los parámetros de la extensión; un método de extensión
     usado como valor los lleva atados desde que se toma.
   - **Funciones y métodos con `rest`: hecho.** La ficha va tras el array
     `rest`; el prototipo lo marca (`type_args`) y los cuatro empaquetadores
     (VM, intérprete, método, spread) la apartan antes de reunir los
     sobrantes. Quien llama sin ficha deja `T` sin reclamar.
   - **Una genérica pasada como callback: hecha.** El checker anota, por
     expresión, los argumentos con que se instanció contra el tipo esperado
     (`value_type_args`) y el emisor envuelve la referencia en una closure que
     añade la ficha (`map(identity)`, `const f: (a: int) => int = id`).
   - **Closures: hechas.** Una closure lee los argumentos de cada función que la
     encierra (los captura como `$types@N`) y los suyos propios; el runtime
     los une con `merge-type-args`, que reubica cada ámbito de función
     (`function_scope`). Alcanza a funciones locales, flechas y anidamiento.
   - **Structs con literal o `with`: hechos.** `New` sella la instancia con los
     argumentos del tipo declarado.
   - **Decoradores de usuario: no pueden reenviar la ficha**, porque el
     decorador sustituye la función por un valor arbitrario que no la conoce.
     Probar o convertir contra un parámetro de tipo propio de una función o
     método así es el error VN3045 del checker, con su posición, y no una
     respuesta que miente; el parámetro de la clase sí llega, porque viaja con
     el receptor. `@parallel` ya rechaza una función genérica (VN2013): el
     worker recibe una lista fija de valores.
3. **Instanciaciones nominales: hechas**, también las variantes de un enum
   genérico (`Maybe<int>`). `x is Box<int>`,
   `as Box<int>` y `catch (e: Failure<int>)` comparan los argumentos sellados en
   la instancia con la varianza declarada de cada parámetro; los resultados de
   clases genéricas nativas (`channel<int>()`) se sellan al volver. El nombre a
   secas comprueba solo la clase. La identidad de un tipo recursivo es una sola.
   Lo que `Json.parse<Box<int>>` decodifica se sella con los argumentos de su clase
   y los de sus ancestros (`heritage` en `TypeDesc::Class`).
4. **Escalares: hecha.** Anchos fijos y `unique` responden por su tipo exacto
   (`x is u8`, `x is UserId`), también tras `unknown`. `indistinguishable_width`
   y el rechazo de `unique` bajo `is` se borraron. Un literal en una unión de
   anchos toma el primero que cabe en el orden de la declaración. Un escalar
   fijo se estampa al entrar a un parámetro genérico, a un elemento de tupla, a
   un `Map` y a un `Set`; los arreglos empaquetados lo devuelven estampado al
   leerlo.
   Un arreglo recuerda el tipo de sus elementos (`ArrayRepr::element`), que
   recibe al sellarse: `Id[]` guarda enteros pelados y los entrega con su tipo
   a quien los lee sin conocerlo.
   **Pendiente:** un `unique str` guardado en un contenedor. Un texto corto vive
   entero en la palabra y no tiene bits para su tipo, y la clave de un `Map` se
   normaliza a esa forma. Reproduccion, que hoy imprime `false`:
   `type Name = unique str; function front<T>(xs: T[]): unknown { return xs[0]; }`
   `const xs: Name[] = ["x" as Name]; print(front(xs) is Name);`
5. **Closures, tareas, generadores y rangos: hecha.** `TypeDesc::Callable`
   lleva parámetros y retorno; `TypeDesc::Handle` lleva la clase y el elemento
   de `Task`, `TaskHandle`, `Generator`, `AsyncGenerator` y `Range`. Al pasar a
   `unknown`, unión, interfaz o `T` el valor se sella con su tipo (`remember_type`)
   y `is`/`as` comparan por subtipado: parámetros contravariantes, retorno y
   elemento covariantes. Un método decorado se sella antes de entregarlo al
   decorador. El mensaje de un `is`/`as` fallido nombra el tipo que el valor
   lleva (`got '(int | str)[]'`, `got '(int) => str'`), no su clase. Una
   función que ningún tipo estático vio (la que entrega un nativo) no puede
   probar su firma: `is` dice que no y `as` la rechaza.
6. **Borrado: hecho.** `TypeDesc::Erased` ya no existe: lo que el compilador no
   puede nombrar es `unknown`, y un parámetro de tipo fuera de alcance es un
   `Param` sin dueño (`UNCLAIMED_OWNER`) que queda abierto y no se comprueba. El
   rechazo VN3036 por argumentos y parámetros de tipo, `indistinguishable_width`
   y el rechazo de `unique` bajo `is` se borraron antes; VN3036 queda solo para
   un `record`, que no tiene identidad en runtime.

## Cierre de la fase 1

- Un tipo que se conoce entero al compilar es una constante del bytecode, que
  la VM resuelve al cargar la función; sellar es escribirlo en la cabecera, en
  línea en el JIT. Una clase o un enum se nombra por su hogar (módulo y
  nombre, `ClassRef::Home`), y el heap de cada VM reparte el id de clase por
  hogar (`class_home_id`) antes de que corra la declaración, así que un tipo
  que nombra una clase también es constante: `new Box<Dog>(d)` retenido cuesta
  lo mismo que `new Box<int>(i)` (71 ms frente a 70 ms por 2 millones, y
  antes 158 ms frente a 83 ms). Las clases nativas usan el módulo que las
  declara. Solo paga la llamada nativa `type-args` un tipo que depende de un
  `T` del entorno, porque su valor es el de la llamada.
- Una instancia genérica sellada que no escapa se reemplaza por sus campos
  igual que una sin sellar (`escape.rs` trata el sello como una escritura sobre
  la propia instancia): un millón de `new Box<int>` sin escape cuesta lo mismo
  que un millón de `new Plain`.
