# Plan: lo que sigue perdiendo tras el plan de compilación JIT

Punto de partida: "Medida de cierre" en `plan-compilacion-jit.md`.

## Diagnóstico (2026-12-18, `vn profile` y `vn bench -v`)

| Hecho medido | Dónde |
|---|---|
| ~57 % de las muestras en suspender y reanudar (`jit_generator_leave`, `leave_generator`, `adopt_values`, `enter_generator`, `push_frame`, `drop_frame_storage`) | `generator` |
| 35 a 52 % de los frames se interpretan sin código todavía | `generator`, `json_api_payloads`, `http_routing` |
| `Move` y `LoadConst` son 59 % de los opcodes interpretados | `json_api_payloads` |
| 15 % de las muestras en GC | `http_routing` |
| 14 % en `parse_typed`, 8 % en `parse_string`, 8 % en `write_json_vm` | `json_api_payloads` |
| 69 % en código compilado, 58 % en la línea del bucle interno; 18 % en el intérprete | `matrix` |

Descartado con medida: `VN_CLIF_OPT=none` no cambia la pared en ningún benchmark, y mover
`VN_JIT_OSR` entre 50 y 300 queda dentro del ruido.

## Frentes, por orden

1. **Generadores.** Hoy cada reanudación crea un frame, copia argumentos, restaura los
   registros guardados y al ceder los vuelve a copiar. Diseño a evaluar: el generador es
   dueño de su estado y la reanudación compilada lo recibe por puntero, sin frame.
   Antes de tocar nada, confirmar el reparto con un perfil que atribuya bien los símbolos:
   el `self` de `jit_generator_leave` es sospechoso para una función tan corta.
   Aceptación: coste por `next()` de 50 ns a menos de 30 ns.
2. **Bytecode redundante.** Verificar en el desensamblado de dónde salen los `Move` y
   `LoadConst` al construir objetos literales y eliminarlos en el compilador. Baja el coste
   de todo lo que se interpreta. Aceptación: menos opcodes ejecutados en
   `json_api_payloads`.
3. **GC en `http_routing`.** Medir qué sobrevive a la recolección menor y por qué
   `for_each_child` pesa 5 %.
4. **JSON.** Perfilar `parse_typed` por línea y la escritura de cadenas.
5. **Bucle de `matrix`.** Comparar el código emitido de la línea interna: comprobaciones de
   límites, multiplicaciones del índice y recarga de vistas.

Cada frente: medir, cambiar, medir con corridas alternadas, un commit.
