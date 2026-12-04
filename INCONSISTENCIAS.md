# Inconsistencias abiertas

Estado tras la tanda de reparación del AST, parser, formateador, linter, LSP y extensión. Solo quedan los puntos aún sin corregir.

## Formateador

1. Elimina la línea en blanco entre un comentario de cabecera y la primera declaración (visible en `time_runtime.vn`).
2. Las comillas de las cadenas no se normalizan; se respeta el origen.

## Alcance de las herramientas

3. `crates/**/fixtures/**` y los contratos de runtime quedan fuera de `vn fmt` y `vn lint`.
4. `tests/**` está excluido del gate de lint (unas 270 advertencias: apoyo sin usar, `catch` vacíos, parámetros ignorados).
5. `ContractTy` conserva el nombre calificado como texto con puntos en lugar de segmentos.
6. Los tres scripts de verificación (`verify.ps1`, `verify.sh`, `ci-linux.ps1`) no ejecutan el mismo conjunto de puertas.

## Entorno local

7. Con finales de línea mezclados en el árbol de trabajo de Windows, `vn fmt --check` falla localmente en `fs_runtime.vn` y `ws_runtime.vn` aunque el repositorio esté limpio.
8. `verify.ps1` reescribe la tabla comparativa del `README.md` en cada corrida y deja el árbol sucio.

## Depurador

9. `input()` y `readLine` del programa depurado leen del mismo stdin que el protocolo DAP: hay que pedir la entrada al cliente (`runInTerminal`) o abrir un canal aparte.
10. `spawn(task)` de `std:task` no ejecuta nada si el módulo principal termina sin `await`. Repro: `async function f(): Task<void> { print("ran") }` + `spawn(f())` + `print("end")` imprime solo `end`. Falta decidir si el programa espera a las tareas lanzadas o si `spawn` debe avisar.
