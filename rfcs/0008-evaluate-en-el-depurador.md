# RFC 0008: `evaluate` en el depurador

- Estado: accepted
- Autor: Carlos Burelo
- Fecha: 2026-12-04

## Resumen

El depurador evalúa expresiones Varn en el punto de pausa compilándolas con el mismo checker, emisor y compilador que el programa.

## Motivación

Sin `evaluate` no hay watch, hover con valores, consola de depuración, breakpoints condicionales ni logpoints. Hoy solo se pueden mirar variables y expandirlas.

```ts
function total(items: Item[], limit: int?): int {
    if (limit != null) {
        // pausado aquí: items.filter(i => i.price < limit).length
    }
    return 0
}
```

La expresión usa un método, una closure, una variable capturada por ella y `limit` ya estrechado a `int`. Un evaluador aparte tendría que repetir el tipado, el despacho y el estrechamiento: una segunda semántica de Varn que se desincroniza (Leyes 6, 8 y 17).

## Diseño

### Compilar en contexto

La expresión se compila como una función sintética, la **sonda**, cuyos parámetros son las variables del frame que la expresión menciona.

1. `launch` conserva el texto fuente de cada módulo tal como se cargó. Un archivo editado después no cambia lo que se evalúa.
2. El front-end recibe `Probe { offset, expresión }`. El checker la comprueba al llegar a ese punto, con el alcance, el estrechamiento, los genéricos y el acceso a miembros privados que tiene el código de esa línea.
3. El emisor produce la sonda como una `TirFunction`. Los nombres locales y capturados pasan a ser parámetros; los globales e imports se resuelven contra el módulo pausado.
4. El compilador la compila en modo `Debuggable`. El módulo recompilado no se ejecuta: no se repite el top-level ni se redeclaran clases.
5. El adaptador lee los registros del frame, llama a la sonda con `call_vm` y describe el resultado con el mismo código que las variables.

Las fases siguen siendo puras: la sonda es una entrada explícita, no un estado global. `vn-checker` y `vn-emit` no saben que hay un depurador.

### Tipado

Rigen las reglas del lenguaje. Un error de tipos se devuelve como respuesta fallida con el diagnóstico del checker. No hay coerciones ni búsqueda por nombre en runtime (Ley 17).

### Efectos

| Contexto DAP | Se permite | Se rechaza |
|---|---|---|
| `hover` | nombres, acceso a miembros, índices | llamadas, `new`, asignaciones |
| `watch`, condición, logpoint | además, llamadas y `new` | asignaciones |
| `repl` | además, asignar a globales, campos y elementos | asignar a una local |

La restricción se comprueba sobre el AST de la expresión. Los getters son llamadas, así que `hover` también los rechaza.

Asignar a una local se rechaza porque la sonda recibe una copia: aceptarlo mostraría un cambio que no ocurre. Escribir locales es `setVariable`, fuera de este RFC.

`await` y `yield` se rechazan: el scheduler está detenido mientras dura la pausa.

### Errores y reentrada

- Un error lanzado por la sonda es la respuesta del `evaluate`. No detiene la sesión ni activa el filtro `thrown`.
- Los breakpoints dentro de código llamado por la sonda no paran.
- La salida que imprima va a la terminal del programa.

### Breakpoints condicionales y logpoints

- La condición se compila al fijar el breakpoint, en su línea. Debe ser `bool`; Varn no tiene valores *truthy*. Si no compila, el breakpoint queda `verified: false` con el diagnóstico.
- En `logMessage`, cada `{expr}` es una expresión Varn. El mensaje se compila como una cadena con interpolación y se emite como evento `output`. Las llaves son la convención de DAP, no sintaxis nueva del lenguaje.
- Una condición que lanza detiene el programa y muestra el error.

## Comparación (Ley 21)

| Lenguaje | Cómo evalúa | Qué se toma |
|---|---|---|
| C# | Roslyn compila la expresión como un método en el contexto del frame, con la información del PDB | Mismo compilador que el programa |
| Kotlin | IntelliJ compila un fragmento; las variables capturadas pasan como parámetros | Variables como parámetros |
| Dart | El front-end compila la expresión como función sintética y la VM la ejecuta | La forma de la sonda |
| Swift | LLDB compila con el compilador de Swift embebido | Los genéricos y el estrechamiento salen del compilador real |
| Rust | Los depuradores usan un intérprete de expresiones propio y limitado | Lo que no se hace: diverge del lenguaje |
| Python | `eval` sobre los locales del frame | No aplica: es resolución dinámica |

## Ganancia y verificación

`scripts/dap-smoke.js` cubre: local, capturada, global, import, método, closure, tipo estrechado, miembro privado, función genérica, error de tipos, error lanzado, cada fila de la tabla de efectos, condición y logpoint.

La ejecución sin depurador no cambia: nada de esto está en el camino de `vn run`. Se comprueba con la validación completa.

## Plan por commits

1. Variables capturadas visibles en Locals (hoy no aparecen, ver abajo).
2. Prueba de concepto: sonda sin variables que construye y compara una clase del módulo pausado.
3. `Probe` en checker y emisor.
4. `evaluate` en `vn-dap` y la capacidad `supportsEvaluateForHovers`.
5. Breakpoints condicionales.
6. Logpoints.

## Qué se borra

Nada: no existe un evaluador previo.

## Alternativas

- **Evaluador de expresiones en `vn-dap`.** Poco trabajo para nombres y campos, pero es una segunda semántica.
- **Compilar la expresión sola, con las variables declaradas como parámetros a partir de sus tipos en runtime.** Evita tocar el checker, pero pierde el estrechamiento, los genéricos y el acceso privado, y deduce el tipo estático desde el valor.
- **Insertar texto en la fuente y recompilar.** No toca el front-end, pero altera líneas y posiciones y depende de dónde sea legal insertar una sentencia.

## Preguntas abiertas

Se resuelven con el paso 2, antes de tocar el front-end. Si alguna falla, el RFC se revisa.

1. ¿Los identificadores de clase y los índices de globales de una recompilación coinciden con los del módulo ya cargado? La Ley 4 lo sugiere; no está comprobado para esta ruta.
2. ¿Se puede llamar a `call_vm` desde dentro de la pausa con el frame interrumpido, también en un generador o una tarea?
3. Una sonda que no termina deja la sesión sin respuesta. ¿Basta con poder abortar la sesión, o hace falta cancelar la sonda?

## Hueco previo detectado

Pausado dentro de una arrow que usa una variable de la función exterior, Locals no la muestra:

```ts
function outer(): int {
    const seen = 5
    const f = (n: int): int => {
        const r = n + seen
        return r          // Locals: n, r. Falta seen.
    }
    return f(1)
}
print(outer())
```
