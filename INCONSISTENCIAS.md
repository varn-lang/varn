# Inconsistencias abiertas

Estado tras la tanda de reparación del AST, parser, formateador, linter, LSP y extensión. Solo quedan los puntos aún sin corregir.

## Fixtures y ejemplos

1. `tests/examples/error.vn` no compila: `VN3010` en `wrapped.cause == cause` (igualdad sobre un tipo por referencia; debe usar `sameValue`).
2. `tests/examples/reflect.vn` no compila: `VN3040`, los literales `{ a: 1 }` sin tipo nominal son structs y se escriben `#{ a: 1 }`.
3. Cuatro ejemplos más no compilan (`vn check` sobre `tests/examples`, `examples`, `tests/planned`):
   - `compress.vn`: `exists` y `removeAll` exigen `fs.read` y `fs.write` y el ejemplo no las declara (`VN4302`).
   - `crypto.vn`: `Jwt.sign(#{ sub: "u1" }, ...)` rechaza un struct donde `JsonValue` espera `Map<str, JsonValue>` (`VN3001`).
   - `encoding.vn`: `parsed["server"]["port"]` sobre `TomlValue` sin estrechar (`VN3301`, `VN3006`) y `MsgPack.encode(#{ ... })` rechazado (`VN3001`).
   - `http.vn`: `new Headers({ "Content-Type": ... })` y `headers: #{ Accept: ... }` rechazados donde se espera `Map<str, str>?` (`VN3001`).
   - `tests/planned/layout-v2.vn` pasa un lambda de dos parámetros donde se espera uno (`VN3001`).
4. Varios de estos fallos señalan un hueco real de diseño: un literal de registro no se acepta donde la API espera `Map<str, V>` ni `JsonValue`, y no hay una forma cómoda de construir esos valores. Debe decidirse la ergonomía en el lenguaje y no editar los ejemplos para esquivarla.
5. Los ejemplos fuera de `*.test.vn` no tienen puerta que exija que compilen, por eso nadie lo notó.

## Formateador

6. Elimina la línea en blanco entre un comentario de cabecera y la primera declaración (visible en `time_runtime.vn`).
7. Las comillas de las cadenas no se normalizan; se respeta el origen.

## Alcance de las herramientas

8. `crates/**/fixtures/**` y los contratos de runtime quedan fuera de `vn fmt` y `vn lint`.
9. `tests/**` está excluido del gate de lint (unas 270 advertencias: apoyo sin usar, `catch` vacíos, parámetros ignorados).
10. `ContractTy` conserva el nombre calificado como texto con puntos en lugar de segmentos.
11. Los tres scripts de verificación (`verify.ps1`, `verify.sh`, `ci-linux.ps1`) no ejecutan el mismo conjunto de puertas.

## Entorno local

12. Con finales de línea mezclados en el árbol de trabajo de Windows, `vn fmt --check` falla localmente en `fs_runtime.vn` y `ws_runtime.vn` aunque el repositorio esté limpio.
13. `verify.ps1` reescribe la tabla comparativa del `README.md` en cada corrida y deja el árbol sucio.
