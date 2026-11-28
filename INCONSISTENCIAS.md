# Inconsistencias abiertas

Estado tras la tanda de reparación del AST, parser, formateador, linter, LSP y extensión. Solo quedan los puntos aún sin corregir.

## Fixtures y ejemplos

1. `tests/examples/error.vn` no compila: `VN3010` en `wrapped.cause == cause` (igualdad sobre un tipo por referencia; debe usar `sameValue`).
2. `tests/examples/reflect.vn` no compila: `VN3040`, los literales `{ a: 1 }` sin tipo nominal son structs y se escriben `#{ a: 1 }`.
3. Ninguno de los dos ejemplos forma parte de la suite, por eso nadie lo notó: los ejemplos fuera de `*.test.vn` no tienen puerta que exija que compilen.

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
