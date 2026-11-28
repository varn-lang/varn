# Inconsistencias abiertas

Estado tras la tanda de reparación del AST, parser, formateador, linter, LSP y extensión. Solo quedan los puntos aún sin corregir.

## Fixtures y ejemplos

1. `Json.parse` sin argumento de tipo (`T = JsonValue`) no decodifica un objeto JSON a `Map<str, JsonValue>`: `Json.parse(text) as Map<str, JsonValue>` lanza `TypeError` y `value is Map<str, JsonValue>` da `false`, mientras `Json.parse<Map<str, JsonValue>>(text)` funciona. Por eso `Jwt.verify` devuelve siempre `null` y los ejemplos `tests/examples/crypto.vn` y `tests/examples/encoding.vn` compilan pero fallan al ejecutarse.
2. El `TypeError` que lanza esa conversión muere con `InvokeSlot: slot 1 out of range for class 'TypeError' (vtable len 1)` en lugar de un error capturable con su mensaje.
3. `tests/planned/layout-v2.vn` compila, pero su caso `box minW and maxW bound the child size` falla al ejecutarse: un `Box` con `w: 1000.0` y `maxW: 200.0` no pinta un rectángulo de ancho 200.

## Formateador

4. Elimina la línea en blanco entre un comentario de cabecera y la primera declaración (visible en `time_runtime.vn`).
5. Las comillas de las cadenas no se normalizan; se respeta el origen.

## Alcance de las herramientas

6. `crates/**/fixtures/**` y los contratos de runtime quedan fuera de `vn fmt` y `vn lint`.
7. `tests/**` está excluido del gate de lint (unas 270 advertencias: apoyo sin usar, `catch` vacíos, parámetros ignorados).
8. `ContractTy` conserva el nombre calificado como texto con puntos en lugar de segmentos.
9. Los tres scripts de verificación (`verify.ps1`, `verify.sh`, `ci-linux.ps1`) no ejecutan el mismo conjunto de puertas.

## Entorno local

10. Con finales de línea mezclados en el árbol de trabajo de Windows, `vn fmt --check` falla localmente en `fs_runtime.vn` y `ws_runtime.vn` aunque el repositorio esté limpio.
11. `verify.ps1` reescribe la tabla comparativa del `README.md` en cada corrida y deja el árbol sucio.
