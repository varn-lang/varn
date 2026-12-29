# Semántica de Varn

Varn toma de TypeScript solo la sintaxis. Cada regla de este documento es una sola
frase que el checker, el emisor o la VM hacen cumplir, y cada una nombra el test
(`tests/*.test.vn`) o la fixture de error (`tests/errors/*.vn`) que la prueba.
Una regla sin prueba no pertenece aquí. Si el código y este documento discrepan,
manda el código (Ley 12).

## 1. Tipos y valores

- El tipo estático de una expresión es su tipo en ejecución: el checker no acepta
  lo que la VM no ejecuta (`sync-closure-is-not-a-task-closure.vn`,
  `plain-function-is-not-a-task-function.vn`).
- Un `T` no es una `Task<T>`: una tarea solo se obtiene de una función `async`
  (`tests/errors/sync-closure-is-not-a-task-closure.vn`).
- `await` solo acepta una `Task` (`tests/errors/await-of-a-plain-value.vn`).
- Un literal de struct es exacto: no admite campos que el tipo no tiene ni `...otro`
  (`struct-literal-has-unknown-field.vn`, `struct-literal-cannot-spread.vn`).
- Record `{ a: 1 }` y tupla `[1, "x"]` son valores estructurales; `struct` es un
  valor con nombre; `class`, `T[]`, `Map` y `Set` son referencias. `type` solo da
  nombre a un tipo y nunca crea identidad; `interface` es el único contrato y no
  se fusionan dos declaraciones con el mismo nombre (VN4002).
- Una `interface` es nominal, en el checker y en runtime: un struct, una clase o un
  enum la cumple solo si la declara con `implements`, directa o heredada de su
  superclase o de otra interfaz (`extends`), y `x is I` y `x as I` comprueban esa
  declaración, nunca la forma (`interfaces-are-nominal.test.vn`,
  `imported-interface-identity.test.vn`). Un record no cumple ninguna interfaz, y
  un tipo `{ ... }` es exacto (`record-and-interface-types.test.vn`).
- Un record tiene siempre todos los campos de su tipo. Omitir uno opcional en un
  literal o en un documento que se decodifica (`Json.parse<T>`) lo deja en `null`;
  `as` no completa nada y rechaza un objeto al que le falte un campo
  (`record-fields-are-complete.test.vn`).
- Un `{ ... }` es un literal de struct cuando el tipo esperado es uno, y un record en
  cualquier otro caso; en un tipo es siempre un
  record. Una clase se construye solo con `new`
  (`records-are-values.test.vn`, `record-is-not-a-map.vn`).
- Una declaración se identifica por su nombre y su módulo: dos clases homónimas de
  módulos distintos son tipos distintos, para asignar, heredar, `is` y `catch`
  (`homonymous-declarations-are-distinct.test.vn`,
  `imported-class-is-not-its-namesake.vn`).
- Tras `import * as m`, `m.X` nombra el mismo tipo que `import { X }`, también en
  una anotación, en `extends` y a través de un namespace del módulo
  (`types-of-a-whole-module-import.test.vn`).
- El nombre de una clase, solo o tras un namespace, es un valor de tipo `Class<X>`.
  `new` recibe una `Class`, nunca una instancia ni una clase abstracta, venga de
  donde venga (`new-takes-a-class-not-an-instance.vn`,
  `abstract-class-is-not-constructed-through-an-alias.vn`). Un enum es solo un
  tipo: como valor se escribe una de sus variantes (`enum-as-value.vn`). Una
  interfaz, un alias o un parámetro de tipo tampoco son valores
  (`interface-as-value.vn`, `type-alias-as-value.vn`,
  `type-parameter-as-value.vn`).
- `extends` recibe el nombre de una clase; no una constante, una interfaz, un enum
  ni un struct, que es un valor sin descendientes. Los tipos que el lenguaje
  representa por sí mismo (primitivos, `Array`, `Map`, `Set`, `Bytes`, `Task` y las
  vistas `Readonly*`) no se extienden ni se implementan: se guardan en un campo o
  se amplían con una `extension` (`class-extends-a-collection.vn`,
  `class-extends-a-constant.vn`, `class-extends-a-struct.vn`).
- Un tipo que no es genérico no admite argumentos de tipo
  (`plain-type-takes-no-type-arguments.vn`).
- Un tipo con miembros nombrados (clase, struct, interface, record, enum) se lee y
  escribe solo con `.campo`; `[]` queda para `Array`, `Map`, `str`, `Bytes`,
  `Range` y tuplas (`class-is-not-indexed-by-name.vn`,
  `record-is-not-indexed-by-name.vn`, `enum-is-not-indexed-by-name.vn`,
  `map-index-keeps-its-meaning.test.vn`).
- Un campo cuyo nombre no puede ir tras un punto (`"content-type"`) se escribe
  `o["content-type"]` con la clave literal, y es el mismo acceso que `.campo`: se
  resuelve al compilar, estrecha y se actualiza igual
  (`quoted-field-names.test.vn`, `quoted-field-of-a-constant.vn`).
- Una llamada `void` no produce un valor: no se enlaza, ni va en una plantilla, un
  array, un objeto, un spread ni un operando (`void-in-a-template.vn`,
  `void-in-an-array.vn`, `void-in-an-object.vn`, `void-is-compared.vn`,
  `void-before-nullish.vn`, `void-with-a-declared-type.vn`).
- Un método o muta y devuelve `void`, o devuelve un valor nuevo y no muta: `sort`,
  `reverse` y `fill` cambian el array y no devuelven nada, y `toSorted`, `toReversed` y
  `toSpliced` devuelven una copia (`array-regex-and-never-union.test.vn`,
  `sort-returns-nothing.vn`, `reverse-returns-nothing.vn`, `fill-returns-nothing.vn`).
- Una tupla es un valor: `t[0] = v`, `t[0] += v` y `t[0]++` la reemplazan por otra con
  ese hueco cambiado, igual que `p.x = v` en un record. El índice es un literal y la
  tupla vive en un `let` (`tuple-elements-update.test.vn`,
  `tuple-element-index-is-not-a-literal.vn`,
  `tuple-element-of-a-constant-is-assigned.vn`,
  `tuple-element-of-a-constant-is-incremented.vn`).
- Una constante, un `const` de `for` o de `for-of` y un `x++` sobre ellas no se
  reasignan (`increment-of-a-constant.vn`, `for-of-constant-is-reassigned.vn`,
  `for-constant-counter-is-incremented.vn`).
- Una variable guarda su tipo declarado; un `true | false` es un `bool`
  (`boolean-discriminant-narrows.test.vn`).
- Un alias vale en todo su alcance, también antes de declararse
  (`type-alias-before-its-declaration.test.vn`). Los nombres de su cuerpo son los del
  lugar donde se declara, no los de donde se usa
  (`homonymous-declarations-are-distinct.test.vn`).
- `type UserId = unique int` declara un tipo distinto sobre un número, `str`,
  `char`, `bool`, `bigint` o `decimal`. Se entra y se sale solo con `as`, se
  compara y ordena solo consigo mismo, y no tiene miembros ni aritmética. El
  valor lleva su tipo en ejecución: `is UserId` lo distingue de su base y de otro
  tipo `unique` (`unique-types.test.vn`, `unique-types-do-not-mix.vn`,
  `unique-type-has-no-arithmetic.vn`,
  `a-unique-type-answers-its-own-type.test.vn`).

## 2. Nulabilidad y estrechamiento

- Un valor `T?` no se usa como `T` sin comprobarlo (`optional-chain-on-never-null.vn`).
- No se asigna a través de una cadena opcional: `c?.n = 1` es un error
  (`assign-through-optional-member.vn`, `assign-through-optional-index.vn`).
- Una condición sobre un campo discriminante estrecha la unión en cada rama,
  también con `!` (`boolean-discriminant-narrows.test.vn`,
  `boolean-discriminant-excludes-the-other-arm.vn`).
- `as` hacia un tipo más estrecho comprueba el valor en ejecución y falla con un
  `TypeError` que dice qué se esperaba (`as-checks-narrowing-at-runtime.test.vn`).
- Una traza de pila conserva las llamadas más cercanas al error y las primeras del
  programa, y dice cuántas omite entre ambas (`deep-stack-traces.test.vn`).
- `throw` y `catch (e: T)` solo admiten `Error` y sus subclases
  (`throw-unknown.vn`, `catch-annotation-is-not-an-error.vn`).
- Entra la primera cláusula que coincide; si ninguna coincide, el error sigue
  subiendo. Una cláusula que las anteriores ya cubren es un error, y la que no
  tiene tipo va al final (`catch-subclass-after-its-parent.vn`,
  `catch-same-class-twice.vn`, `catch-all-before-a-typed-clause.vn`).
- Todo valor entra en un `unknown`; un `unknown` no entra en ningún otro tipo sin un
  cast, tampoco dentro de un array, un record, un `with` o un retorno genérico
  (`unknown-element-in-a-typed-array.vn`, `unknown-field-in-a-typed-record.vn`,
  `unknown-with-value.vn`, `unknown-returned-as-a-type-parameter.vn`).
- Un `unknown` no indexa, no limita un rango, no se expande, no se espera con
  `await` ni se libera con `using` sin un cast (`unknown-array-index.vn`,
  `unknown-range-bound.vn`, `unknown-array-spread.vn`, `unknown-await.vn`,
  `unknown-using.vn`).
- Un `unknown` no se destructura, no se construye con `new` ni se lanza sin un cast
  (`unknown-destructure.vn`, `unknown-new.vn`).
- Un `is` entre tipos que no comparten ningún valor es un error
  (`is-between-unrelated-classes.vn`, `is-between-unrelated-primitives.vn`).

- Un literal de array toma el tipo que se espera de él cuando todos sus elementos
  encajan: `const xs: Base[] = [new Derived(1)]` es un `Base[]` también en ejecución.
  Una unión cuyos miembros caben en otro (`Base | Derived`) es el tipo que los
  contiene, así que `(Base | Derived)[]` y `Base[]` son el mismo tipo.
- El tipo del elemento decide cómo se guarda un array, sea quien sea quien lo
  construya: una función genérica, un nativo, un decodificador o `Task.all`
  (`array-storage-under-attack.test.vn`).
- `is` responde lo mismo si lo decide el tipo estático o el valor: un
  `ReadonlyArray<Base>` puede ser un `Derived[]`, y entonces no es un `Base[]`
  (`type-tests-under-attack.test.vn`).
- Una función flecha toma sus parámetros de la única función de la unión esperada:
  `const f: ((a: int) => int) | str = (a) => a * 2`.
- `is` prueba el tipo entero, como `as`: los elementos de un array, una tupla, un
  `Map` o un `Set`, y a través de un alias o una unión
  (`is-tests-the-whole-type.test.vn`). Un parámetro de tipo se borra y no se puede
  probar; un destino genérico solo se admite si el tipo de partida ya lo declara
  (`is-cannot-test-a-type-parameter.vn`,
  `is-cannot-test-elements-of-a-type-parameter.vn`).
- Un `Array`, un `Map` o un `Set` lleva su tipo exacto desde que nace, también
  vacío, y `is` y `as` comparan ese tipo: un `str[]` no es un `int[]` ni un
  `unknown[]`. El texto que se decodifica nace con el tipo que se pide
  (`Json.parse<int[]>`) y nunca sin tipo: `unknown` no es un destino de
  decodificación (`json-parse-cannot-produce-unknown.vn`,
  `json-parse-cannot-hold-unknown.vn`, `containers-keep-their-type.test.vn`).
  Por eso `as` e `is` entre dos colecciones de elementos distintos son un error
  (`as-cannot-change-a-collection-element.vn`,
  `is-between-different-collections.vn`).
- Un test sin argumentos (`is Box`, `is Array`, `as Maybe`) sobre un valor cuyo
  tipo no los declara entrega argumentos **desconocidos**. Lo que salga de ellos
  se puede pasar, probar y convertir; nada se puede escribir dentro, ni siquiera
  lo leído de otro valor igual. Por la misma razón `as Box<unknown>` no se puede
  afirmar de un valor cualquiera (`a-test-by-name-cannot-write-elements.vn`,
  `unknown-arguments-do-not-mix.vn`, `as-cannot-claim-unknown-arguments.vn`).
- Los argumentos de una clase, un enum o una tarea se borran: `is` y `as` solo
  admiten `Box<int>` si el tipo de partida ya fija ese argumento; `Box<unknown>`
  vale siempre, y `is Box` toma los que declare el tipo o los deja `unknown`
  (`is-narrows-a-generic-class.test.vn`, `is-cannot-test-erased-type-arguments.vn`,
  `as-cannot-check-erased-type-arguments.vn`,
  `catch-cannot-test-erased-type-arguments.vn`).

## 3. Números

- En ejecución hay `int`, `u64` y `float`: un `u64` no es un `int` ni un `bigint`,
  así que `is` y `kindof` lo distinguen. Los anchos `i8`..`u32` son `int` y `f32`
  es `float`, por eso `is` rechaza separar dos que comparten representación
  (`is-tests-a-number-width.test.vn`, `is-cannot-tell-two-widths-apart.vn`).
- Un literal entero llega hasta `u64.MAX_VALUE`. Por encima de `int.MAX_VALUE`
  solo lo admite un `u64`, un `bigint` o un `decimal` que le dé tipo por contexto
  o por `as`; en cualquier otro sitio es un error (`u64-literals.test.vn`,
  `int-literal-above-max.vn`, `integer-literal-above-u64.vn`).
- La aritmética que sale del ancho declarado lanza `IntegerOverflow`; envolver,
  saturar o comprobar se pide por nombre (`wrappingAdd`, `saturatingAdd`,
  `checkedAdd`) (`fixed-width-numbers.test.vn`).
- `<<`, `>>`, `>>>`, `&`, `|`, `^` y `~` son operaciones sobre los bits del ancho
  declarado: lo que sale del ancho se descarta, y la cantidad desplazada va de 0 a
  63 en todos los anchos (`fixed-width-shifts-and-powers.test.vn`).
- Dividir, hacer módulo por el literal `0`, desplazar fuera de 0..=63, elevar un entero a un exponente literal
  negativo o indexar con un literal negativo es un error de compilación
  (`integer-division-by-literal-zero.vn`, `integer-modulo-by-literal-zero.vn`,
  `integer-power-with-negative-literal-exponent.vn`,
  `array-index-is-a-negative-literal.vn`).
- Un valor que el compilador no conoce y que hace fallar la misma operación falla
  en ejecución con un error tipado (`numeric-errors.test.vn`).
- Un índice `[]` nunca envuelve y falla fuera de rango: la última posición es
  `length - 1`; los métodos `at` y `slice` aceptan posiciones negativas contadas
  desde el final y recortan un rango sobrante (`string-index.test.vn`).
- `a += b` se comprueba y se ejecuta como `a = a + b`, también con operadores
  propios (`add`, `sub`, `mul`, `div`, `rem`, `pow`)
  (`compound-assignment-operators.test.vn`, `compound-on-bool.vn`,
  `compound-on-a-unique-type.vn`).

### Modelo de referencia numérico

Varn copia, por área, el lenguaje cuya semántica es la mejor para él, y lo
comprueba contra una referencia independiente (`scripts/oracle/run.py`):

- **Enteros de ancho fijo: Rust.** Operar es comprobado (`checked_*`), la división
  trunca hacia cero, `%` toma el signo del dividendo y no hay conversión implícita
  entre tipos. Un `as` que estrecha fuera de rango lanza `IntegerOverflow` (Rust
  envuelve), y `abs(MIN)` y `MIN / -1` también. Hacia un entero, `as` exige un valor
  exacto: una parte fraccionaria lanza `RangeError` y `NaN` o fuera de rango lanza
  `IntegerOverflow`; truncar se escribe `trunc(x) as int` (o `x.toInt()`). Hacia un
  `float` o `f32` se redondea, pero un resultado infinito a partir de un valor finito
  lanza `IntegerOverflow`. Una sola salida de Rust: `MIN % -1`
  es `0`, porque el valor existe y cabe; Rust lo trata como desbordamiento por
  herencia de `idiv`.
- **Desplazamientos: Swift.** Desplazar de más descarta los bits (o rellena con el
  signo), sin error ni comportamiento indefinido; solo la cantidad fuera de 0..=63
  es un error.
- **`float` y `f32`: IEEE 754.** Cada operación redondea al ancho del tipo,
  `x / 0.0` da infinito o NaN, y el texto es el más corto que reconstruye el valor
  (exponente desde `1e21` y por debajo de `1e-7`). Un literal `f32` cabe si
  redondearlo a `f32` es finito (`3.4028235e38` compila).
  Elevar a 2 es exactamente `x * x`, escriba o calcule quien llama el exponente
  (`powers-agree-on-every-path.test.vn`).
- **`bigint`: enteros exactos de Python.** Sin desbordamiento; `/` y `%` truncan
  como en `int`.
- **`decimal`: IEEE 754 decimal128 y `BigDecimal`.** `+ - *` son exactos, `/` rinde
  34 dígitos con mitad al par y no existe el cero negativo.
- **`round`, `toFixed`:** un empate se aleja de cero en `float` y en `decimal`
  (como JavaScript y Rust); la mitad al par queda solo en la división decimal.
- **Texto de un entero en base:** `toHex`, `toBinary` y `toOctal` dan signo y
  magnitud (`-ff`), no complemento a dos.

### Modelo de referencia del texto

- Un `str` es una secuencia de puntos de código Unicode: `length`, `[]`, `at` y
  `slice` cuentan puntos de código, y `==` y el orden comparan puntos de código
  exactos (como Rust y Python). Lo que un lector ve como un carácter lo da
  `graphemes()`, y `reverse()` invierte por grapheme (como Swift, UAX #29).
- Dos textos que se ven igual pero se escriben distinto no son iguales; se
  igualan con `normalize("NFC" | "NFD" | "NFKC" | "NFKD")`.
- `toUpperCase`, `toLowerCase` y `capitalize` usan el mapeo Unicode completo
  (`ß` a `SS`, `ǆ` a `ǅ` en título, sigma final); `capitalize` pone en título el
  primer carácter y deja el resto como está.
- `lines()` corta en todos los saltos de línea obligatorios de Unicode.
- Nada de lo que falla devuelve un valor que parezca un dato: `toInt` y `toFloat`
  lanzan `ParseError`, `fromCharCode` y `char.fromCode` lanzan `RangeError` con un
  código que no es un valor escalar, y `charCodeAt` lanza `RangeError` fuera de
  rango como `[]` (`at` devuelve `null` para sondear).

## 4. Funciones y llamadas

- Un argumento posicional ocupa su posición y un argumento con nombre no puede
  repetirla (`named-argument-repeats-positional.vn`).
- `for (const x of it)` es el único bucle sobre valores y recorre arrays, `Set`,
  `str`, rangos, generadores y lo que implementa el protocolo de iteración; un `Map`
  da pares `[k, v]`. Una instancia o un record no son iterables: los nombres de sus
  campos se piden con `Reflect.keys(x)`. `for (... in ...)` no existe y `in` queda
  solo para la pertenencia de clave en un `Map` (`for-of-collections.test.vn`,
  `for-in-is-not-varn.vn`, `for-of-instance-is-not-iterable.vn`,
  `for-of-record-is-not-iterable.vn`, `for-of-nullable.vn`).
- El protocolo de iteración es `next(): Step<T>`, o `Task<Step<T>>` en el
  asíncrono: `Item(value)` o `Done`. El fin es un caso propio y no `null`, así que
  cualquier `T`, `null` incluido, puede ser un elemento; lo cumplen los
  generadores, `Receiver` y los iteradores de usuario
  (`null-is-the-only-absence.test.vn`). Como `Option` en Rust o Swift, y a
  diferencia del `T?` de Dart y Kotlin o del par `done`/`value` de TS, el caso no
  se confunde con el valor.
- `function*` devuelve un `Generator<T>`, una secuencia: cada `for-of` o `iter()`
  la recorre desde el principio con los argumentos de la llamada, y nunca queda
  consumida. `next()` y `close()` son del `GeneratorCursor<T>` que da `iter()`
  (`generators.test.vn`). Como `IEnumerable` en C# y `Sequence` en Kotlin, y a
  diferencia del generador de TS y Python, que es su propio cursor y al segundo
  recorrido no da nada sin avisar.
- Un literal `[]` sin un único tipo de array esperado es VN3030 en cualquier posición,
  y el literal queda como `Error` para que ningún mensaje nombre un tipo que no se
  escribió (`empty-array-needs-element-type.vn`, `empty-array-in-a-condition.vn`,
  `empty-array-passed-as-unknown.vn`, `empty-array-assigned-to-unknown.vn`).
- Cada palabra tiene una sola categoría en la tabla de `vn-core`: reservada, suave o
  foránea. Una reservada no nombra nada (`reserved-word-*.vn`); una suave nombra
  parámetros, variables, campos y miembros, y es palabra clave solo donde el parser
  la espera (`soft-words-are-identifiers.test.vn`); una foránea es un identificador al
  que el parser le contesta con la forma de Varn (`ForeignForm`). `tokens.json` se
  genera de esa tabla.
- Un parámetro es una constante: no se reasigna, ni se actualizan los campos de uno
  que es un valor. Se parte de una copia `let` o se devuelve un valor nuevo con
  `with`; un parámetro de referencia sí deja mutar su objeto
  (`parameters-are-constants.test.vn`, `parameter-is-reassigned.vn`,
  `parameter-is-incremented.vn`, `parameter-array-is-reassigned.vn`,
  `parameter-field-is-updated.vn`, `parameter-record-field-is-updated.vn`).
- Una flecha anidada toma el tipo de sus parámetros del tipo de retorno esperado de
  la función que la contiene (`curried-arrow-takes-inner-parameter-types.test.vn`).
- Cada brazo de un `match` toma el tipo de retorno esperado cuando encaja en él
  (`match-arms-take-the-declared-return-type.test.vn`).
- Un parámetro de tipo que comparten varios argumentos se infiere como la unión de
  sus tipos: `f(1, "a")` con `f<T>(a: T, b: T)` da `T = int | str`, que es exacto y
  no pierde información (`advanced-generics.test.vn`).
- El resultado de una llamada puede seguir siendo genérico: `compose(record, same)`
  recibe el tipo en cada llamada y lo que construye lo conoce
  (`open-generic-results.test.vn`). Si ese resultado guarda código que se ejecuta
  después (un cierre, una `Task`, una clase con un cierre dentro), el tipo ya no
  llegaría a tiempo y los argumentos de tipo se escriben
  (`open-generic-result-in-a-task.vn`, `open-generic-result-in-a-stored-closure.vn`).
- Una constante exportada tiene el tipo con que se comprobó su valor. Una función
  que la lee desde más arriba necesita que ese tipo se conozca antes: si no, se
  escribe (`exported-constants-keep-their-type.test.vn`,
  `constant-read-before-its-type-is-known.vn`).
- Un cierre síncrono no se pasa donde se espera un cierre que devuelve `Task`
  (`sync-closure-is-not-a-task-closure.vn`).
- Paralelismo: `@parallel export async function f(x: int): Task<int>` ejecuta
  cada llamada en un worker propio y la `Task` devuelve lo que el worker
  devuelve; si lanza, la `Task` se rechaza con ese error. Es la única forma de
  isolate: no hay `spawnIsolate` ni manejador que unir. Parámetros y resultado
  se anotan y deben ser enviables (`vn_sem::compat::is_sendable`): números,
  `str`, `char`, `bool`, `bigint`, `decimal`, `null`, tipos `unique` sobre
  ellos, arrays, tuplas, uniones y records de esos, enums cuyos payloads lo son,
  structs cuyos campos lo son, y `Sender<T>`/`Receiver<T>` de un `T` enviable.
  Los enums y structs viajan con su módulo y nombre y el receptor los
  reconstruye con su tipo (`ClassObj::find_by_home`); si la clase no existe en
  el isolate, el envío falla en vez de degradarse a un objeto plano. Clases
  (identidad de referencia: una copia rompería el aliasing), genéricos
  y cierres no se envían
  (`parallel-class-parameter.vn`, `parallel-closure-result.vn`,
  `parallel-enum-with-class-payload.vn`, `parallel-struct-with-class-field.vn`).
  La función es `export` de nivel superior, `async`, sin genéricos ni rest (`parallel-not-exported.vn`,
  `parallel-not-async.vn`, `parallel-generic.vn`), y su módulo solo tiene
  declaraciones porque cada worker lo vuelve a cargar
  (`parallel-module-statement.vn`). Cada worker tiene su propia copia del estado
  de nivel superior del módulo: una `let` que otro módulo muta no se ve. Un
  worker cuesta unos 2,5 ms de arranque; no es para tareas cortas. La llamada es
  una llamada normal y perezosa: devuelve una `Task` que arranca el worker al
  esperarla o al hacer `spawn`, como cualquier función `async`; dentro del
  worker, la función ejecuta su cuerpo.
  `Sendable` es una restricción del lenguaje (como `Hashable`) y `channel<T extends
  Sendable>` la exige: un canal de clases o de un `T` sin restringir se rechaza al
  compilar (`channel-of-class.vn`, `channel-of-unconstrained-parameter.vn`), no al
  enviar. Los parámetros de tipo se resuelven en el scope de la llamada.

- Una `Task` es perezosa y se ejecuta una sola vez: `await` o `spawn` la arrancan, y
  arrancar la misma otra vez lanza un error en lugar de repetir sus efectos; para
  compartir el resultado se hace `spawn` y se espera el `TaskHandle`, que se puede
  esperar cuantas veces haga falta (`task-runs-once-and-fails-fast.test.vn`).
- Cancelar una tarea lanza `CancelledError` dentro de ella, en el `await` donde
  espera, y corren sus `catch`, `finally` y `using`; el que espera su
  `TaskHandle` recibe el resultado cuando la limpieza ha terminado. Es la regla de
  Python y Kotlin: Rust también limpia al soltar un futuro, y una promesa de
  JavaScript no se puede cancelar. La cancelación llega una sola vez, así que la
  limpieza puede usar `await`; una tarea que aún no había empezado no llega a
  correr, y la que está corriendo la recibe en su siguiente espera.
- Lo que la tarea esperaba se cancela con ella solo si nadie más lo espera: un
  `receive()` o un `lock()` cancelado no se queda con el mensaje ni con el
  cerrojo del siguiente (`cancelling-a-task-runs-its-cleanup.test.vn`).
- Las tareas que se arrancan juntas terminan juntas: `Task.all` rechaza con el
  primer error, `Task.race` da el primer resultado y `Task.timeout` lanza
  `TimeoutError`, pero los tres cancelan las tareas que ellos arrancaron y no
  devuelven el control hasta que han terminado su limpieza. Un `TaskHandle` que ya
  existía es de quien lo creó y no se cancela.
- Esperar una tarea que no ha empezado la ejecuta en ese momento hasta su primera
  espera real: vale para `await f()`, para las tareas de `Task.all` y `Task.race`,
  en su orden, y para un `spawn` al que ya le toca el turno. `spawn` nunca ejecuta
  la tarea antes de devolver su `TaskHandle`. Si `Task.race` ya tiene resultado o
  `Task.all` ya ha fallado, las tareas que faltan por empezar no empiezan. Al
  arrancar un grupo grande, cada 64 tareas que quedan esperando ceden el turno a
  las que ya están listas, así que un grupo de miles no detiene a las demás
  (`starting-a-group-lets-others-run.test.vn`).
- `await Task.yield()` deja correr una vez a cada tarea que ya estaba lista, también
  desde el módulo principal (`yielding-from-a-module-gives-a-turn.test.vn`).
- Un error que llega a una espera sin traza propia (una cancelación, un fallo de
  entrada y salida) lleva la de la tarea que esperaba
  (`awaited-errors-tell-where.test.vn`).
- `TaskGroup.spawn` arranca la tarea al momento y devuelve su `TaskHandle`;
  `join()` y `await using` esperan a que todas acaben
  (`task-runs-once-and-fails-fast.test.vn`).
- Una espera que ya no puede terminar porque no queda nada que pueda acabarla es un
  error, no un cuelgue.

## 5. Clases y construcción

- Antes de `super(...)` ni `this` ni `super` existen (`this-read-before-super.vn`,
  `super-method-before-super-call.vn`, `this-escapes-before-super.vn`).
- Durante la construcción, `this` solo alcanza campos y métodos `private`; un
  método que una subclase puede sobrescribir no se llama
  (`construction-uses-private-helpers.test.vn`,
  `construction-initializer-calls-overridable-method.vn`).
- Los estáticos no se heredan por nombre: `Sub.x` no resuelve `Base.x`
  (`statics-belong-to-their-class.test.vn`).
- Un miembro `private` pertenece a la clase que lo declara, también en una
  subclase (`private-stays-in-its-class.test.vn`).
- Un miembro estático solo ve los parámetros de tipo que declara él
  (`static-members-declare-their-own-type-parameters.test.vn`,
  `static-method-uses-class-type-parameter.vn`,
  `static-body-uses-class-type-parameter.vn`).
- Un campo heredado solo se vuelve a declarar con `override` y con el mismo tipo; su
  inicializador corre después de `super(...)`
  (`field-redeclared-without-override.vn`, `field-override-changes-type.vn`,
  `field-initializers-run-after-super.test.vn`).
- `this` no sale del constructor mientras falte un campo por asignar, ni por un
  argumento, ni capturado por una flecha, ni a través de un método privado que lee un
  campo aún sin asignar (`this-escapes-before-fields-are-assigned.vn`,
  `closure-reads-a-field-before-it-is-assigned.vn`,
  `private-method-reads-a-field-before-it-is-assigned.vn`,
  `construction-may-use-assigned-fields.test.vn`).
- Un campo de `class` es inmutable por defecto y `mut` lo abre. Uno inmutable se asigna
  en el constructor de la clase que lo declara y en ningún otro sitio, ni siquiera en un
  constructor derivado, y una sola vez: ni su inicializador ni una segunda asignación
  seguras se repiten (`field-with-initializer-is-not-set-again.vn`,
  `field-is-set-once-by-its-constructor.vn`, `field-mutability.test.vn`,
  `field-written-outside-constructor-needs-mut.vn`,
  `field-written-from-outside-needs-mut.vn`,
  `field-written-by-a-method-needs-mut.vn`,
  `field-written-after-construction-needs-mut.vn`).
- `readonly` ya no es un modificador de campo: ni en una `class`, ni en un parámetro del
  constructor, ni en un tipo record (`class-readonly-field-is-gone.vn`,
  `constructor-readonly-parameter-is-gone.vn`, `record-member-takes-no-readonly.vn`).
  Un parámetro del constructor declara un campo con `public`, `private`, `protected` o
  `mut`.
- Un `struct` y un tipo record no llevan modificador de campo: su mutabilidad es la del
  enlace, `let` o `const` (`struct-field-takes-no-mut.vn`,
  `struct-field-takes-no-readonly.vn`, `record-member-takes-no-mut.vn`).
- Un campo `mut` cumple un miembro de interfaz inmutable o `mut`; uno inmutable no cumple
  un miembro `mut` (`immutable-field-breaks-mut-contract.vn`).
- Un `struct` sin constructor propio tiene como constructor sus campos, en orden. Con
  uno propio protege un invariante: sus parámetros son los campos, en orden y con su
  tipo, y lo ejecutan `new`, `with`, la actualización de un campo y el literal de tipo
  struct (`struct-constructor-keeps-its-invariant.test.vn`,
  `struct-constructor-takes-its-fields-in-order.vn`,
  `struct-constructor-assigns-every-field.vn`, `struct-constructor-sets-a-field-once.vn`,
  `struct-constructor-is-public.vn`, `struct-declares-one-constructor.vn`).
- Decodificar (`Json.parse<T>`, `Csv.parse<T>`) no ejecuta constructores, así que un tipo
  que contiene un struct con constructor propio no se decodifica: se decodifica el dato
  y se construye con `new` (`json-parse-cannot-build-a-checked-struct.vn`).
- `private` y `protected` en un constructor se cumplen: `new` desde fuera y `super(...)`
  hacia un constructor privado son errores
  (`private-constructor-called-outside.vn`, `protected-constructor-called-outside.vn`,
  `private-constructor-parent-is-extended.vn`, `constructor-visibility.test.vn`).
- Una clase es una declaración, no un valor (`class-expression-is-not-varn.vn`).
- `private` y `protected` se cumplen igual entre módulos que dentro de uno
  (`imported-private-field-read.vn`).
- El spread de una instancia copia sus campos visibles
  (`spread-takes-declared-fields.test.vn`).
- `{ ...x }` y `{ a, ...resto }` se resuelven al compilar: el tipo de la fuente
  tiene que decir sus campos. Un valor anulable, una unión, un parámetro de tipo,
  un array o un número no los dicen y son `VN3046`
  (`spread-of-a-nullable-record.vn`, `spread-of-a-union-of-records.vn`,
  `spread-of-a-type-parameter.vn`, `rest-of-a-union-of-records.vn`).
- Las entradas de un literal se evalúan en el orden escrito, y los campos de
  un spread se copian en ese momento (`aggregates-under-attack.test.vn`).

## 6. `match` y enums

- Un brazo que un brazo anterior sin guarda ya cubre es un error
  (`match-arm-after-wildcard.vn`, `match-arm-repeats-variant.vn`,
  `match-arm-narrower-than-previous-payload.vn`,
  `match-arm-narrower-than-previous-tuple.vn`).
- Un brazo más específico antes de uno general es alcanzable
  (`match-arms-that-stay-reachable.test.vn`).
- Un nombre suelto en un patrón liga una variable nueva: si coincide con un tipo es un
  error y el tipo se comprueba con una guarda `v if v is T`
  (`match-arm-names-a-type.vn`, `match-guard-tests-a-type.test.vn`).
- Un patrón de record con un campo que el tipo no tiene no es irrefutable
  (`match-record-pattern-unknown-field.vn`).

- Un enum tiene valores enteros o valores de cadena, no ambos; dos miembros no
  comparten valor y tras un valor de cadena el siguiente declara el suyo
  (`enum-mixes-integer-and-string-values.vn`, `enum-repeats-a-value.vn`,
  `enum-counts-after-a-string-value.vn`).
- Un enum no repite el nombre de una variante (`enum-repeats-a-variant.vn`).

## 7. Alcances y recursos

- Un bloque introduce un alcance también en el nivel de módulo: el nombre de
  dentro no es el de fuera (`block-shadowing-at-module-level.test.vn`).
- `using` libera el recurso en cada salida del bloque, incluidas `return`, `break` y
  `throw` (`using-releases-on-every-exit.test.vn`).
- Dos módulos no se importan entre sí, ni directamente ni a través de otros:
  ninguno podría inicializarse primero (`VN3044`, `tests/errors/import-cycle.vn`).

## 8. Capacidades de las dependencias

- Las capacidades son `fs.read`, `fs.write`, `net.client`, `net.server`,
  `sys.env`, `sys.exec`, `sys.ffi` y `ui`.
- El código de un paquete instalado en `.vn/packages` no tiene ninguna. El
  `vn.toml` del proyecto las concede por paquete; el de un paquete no concede
  nada (`package-permissions.test.vn`):

  ```toml
  [permissions]
  analytics = ["net.client"]
  ```

- No se anota nada: lo que alcanza cada símbolo se deriva de los contratos de
  los nativos, a través de `std` y de otros paquetes. Usar lo que escribe de
  otro paquete exige tener el mismo permiso: no se presta.
- Basta nombrar el símbolo, aunque no se llegue a llamar.
- Un paquete no importa archivos de fuera de su carpeta, ni su `main` o
  `exports` pueden apuntar fuera.
- El código del proyecto es de confianza; `--sandbox` y `--allow-*` limitan
  además el proceso entero al ejecutar.
- Lo que no cubre: conceder `fs.write`, `sys.exec` o `sys.ffi` a un paquete es
  confiar en él del todo, porque con ellas puede reescribir el proyecto o
  salirse del lenguaje. `exit`, los argumentos del proceso y el directorio
  actual no piden permiso. Un valor que el proyecto le entrega a un paquete (un
  archivo abierto, una función) lo puede usar.

## 9. Formas que Varn rechaza

Cada forma tiene un `ForeignForm` con la sintaxis rechazada y la forma de Varn.

- `outer: for ... continue outer`: `break` y `continue` actúan sobre el bucle más
  interno; se salen varios bucles con una función y `return`
  (`loop-label-is-not-varn.vn`, `break-to-a-label-is-not-varn.vn`).
- `x satisfies T`: se escribe `const x: T = ...` (`satisfies-is-not-varn.vn`).
- `const A = class { ... }`: se declara `class A { ... }`
  (`class-expression-is-not-varn.vn`).
- `A & B`: se declara un `interface C extends A, B` o un struct con los campos de
  ambos (`intersection-type-is-not-varn.vn`).
- `static { ... }`: se inicializa donde se declara, `static x: T = expr`
  (`static-block-is-not-varn.vn`).
- `x["campo"]` sobre un tipo con miembros: se escribe `x.campo`
  (`class-is-not-indexed-by-name.vn`).
- `#{ ... }` de la propuesta de Records y Tuples: un record se escribe `{ x: 1 }`
  y su tipo `{ x: int }` (`hash-record-is-not-varn.vn`,
  `hash-record-type-is-not-varn.vn`).
- `#[ ... ]` de la misma propuesta: una tupla se escribe `[1, "a"]` y su tipo
  `[int, str]` (`hash-tuple-is-not-varn.vn`). Un literal `[...]` es tupla cuando
  su contexto la pide (tipo esperado tupla, sujeto de `match`, destructuración
  posicional, comparación con una tupla) y array en cualquier otro caso. Una
  tupla enumera sus elementos: `...` dentro de ella es un error
  (`tuple-literal-cannot-spread.vn`), y un patrón de `match` sobre una tupla no
  toma resto (`match-rest-on-a-tuple.vn`).

## JSON

- `Json.parse<T>(text)` decodifica al tipo `T` y lo valida; `T` es obligatorio
  y no puede contener `unknown` (`json-parse-needs-its-type.vn`).
- `Json.parseValue(text)` lee un árbol: `JsonValue` es un enum inmutable (`Null`,
  `Bool`, `Int`, `Float`, `Str`, `Array`, `Object`) con vistas de solo lectura
  en sus colecciones. Se recorre con `match` o con `get`, `at` y `as*`
  (`json-value-is-a-tree.test.vn`, `json-tree-array-is-read-only.vn`).
- `Int` y `Float` van separados porque los números enteros mayores que 2^53 se
  conservan exactos.

## Pendiente

- Una función que lee una constante declarada después usa una inferencia previa y más
  simple que la del checker. Nunca acepta algo falso, pero pide un tipo escrito que se
  podría deducir: `function h(): int { return b.v; }` seguida de
  `const b = new Bx(7);`, con `class Bx<T> { v: T; ... }`. El arreglo es inferir la
  constante bajo demanda en el checker y borrar `checker_enrichment`.
- Los nombres de los parámetros de tipo son cadenas en el checker; cada uno debería
  ser un identificador resuelto por el binder.
- Un `is` que siempre es verdadero no se señala (pertenece al linter).
- Un `equals` propio cambia `==` pero no las colecciones: con
  `struct Tag { name: str; seen: int; equals(o: Tag): bool }` dos valores son
  iguales para `==` mientras `Map.get` y `Array.includes` los dan por distintos.
- Los operadores y el recorrido se activan hoy por nombres corrientes (`add`,
  `compare`, `iter`, `dispose`), así que una API con `add(item)` los activa sin
  querer. Pasan a ganchos `#nombre` de lista cerrada, que llama el lenguaje y nadie
  llama a mano.
