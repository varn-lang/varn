# Pendientes de diagnósticos

## El JIT quita de la traza las funciones integradas en línea

La traza de un error depende de si el código corre compilado.

```varn
function raise(error: Error) {
    throw error;
}
let total = 0;
for(let i = 0; i < 700000; i = i + 1) {
    total = total + ("n " + i.toString()).length;
}
try {
    raise(new Error("x"));
} catch(caught) {
    print((caught as Error).stack);
}
```

- Con `VN_NO_JIT=1`: `at raise (…:2)` seguido de `at <module> (…:9)`.
- Con JIT: solo `at <module> (…:9)`. El bucle hace que el módulo se compile.

La traza tiene que ser la misma en los dos casos: el código compilado necesita
llevar, por cada punto que puede lanzar, las funciones que se integraron ahí.

## Construir un `struct` no exportado desde otro módulo falla en ejecución

```varn
// lib.vn
struct Hidden { n: int = 0; }
export function read(h: Hidden): int { return h.n; }
// main.vn
import { read } from "./lib.vn";
print(read({ n: 4 }));   // error: new: expected a class, got null
```

El checker acepta el literal (y también asignar un campo a un `Hidden` recibido),
pero el módulo no puede alcanzar la clase. Hay que elegir: prohibir un tipo no
exportado en una firma exportada, como Rust (E0446), o exportar internamente la
clase para quien la construye.
