# La biblioteca estándar como paquete sellado

Diseño del sistema que compila, identifica, localiza, distribuye y prueba la
biblioteca estándar de Varn. Sustituye por completo al mecanismo actual
(`vn std-bundle`, la feature `embed-std`, la búsqueda de `std/` por carpetas y
la huella global `BUILD_FINGERPRINT`).

## 0. Tesis

> La biblioteca estándar no es un entorno del proceso: es un **paquete**. Se
> compila con el mismo motor de módulos que el código del usuario, como una
> función pura de sus fuentes y del compilador; cada artefacto se identifica
> por el código que define su significado y nada más; y lo que se distribuye
> es ese mismo paquete compilado y **sellado dentro del binario que lo
> produjo**, que es exactamente lo que se prueba.

Todo lo que hoy hace especial a la `std` (proveedor global, subproceso que se
relanza a sí mismo, manifiesto de marcas de tiempo, imagen incrustada en una
segunda compilación de Cargo, búsqueda por carpetas ancestras) desaparece. La
`std` conserva una sola diferencia con cualquier otro paquete: el privilegio de
importar módulos `runtime:`.

## 1. Estado actual, medido

Medido el 2026-12-08 en Windows, 16 hilos, sobre `main` en `aa913dac8`. Los
experimentos que tocaron código se revirtieron.

### 1.1 Lo que está bien y se conserva

| Hecho | Evidencia |
|---|---|
| Una imagen única con interfaz, bytecode, plantillas y fuente por módulo | `vn-modules/src/std_image.rs`: tabla ordenada de desplazamientos, 2,7 MB para 155 módulos |
| La imagen es determinista | dos construcciones con caché vacía y una con caché llena: mismos bytes |
| Cargar la imagen es barato | `print(1)` con caché llena: 14,2 ms; con la imagen ya dada: 13,1 ms |
| La caché escribe de forma atómica e invalida por contenido | `store.rs`: `stage` + `rename`, generaciones, desalojo por tamaño |

### 1.2 Defectos

| # | Defecto | Evidencia | Ley |
|---|---|---|---|
| D1 | **El binario de release no lleva biblioteca estándar.** El CI compila `--profile dist` sin `--features embed-std` y empaqueta solo el ejecutable. | Copiado fuera del repo: `error[VN2010]: cannot resolve module 'std:math'`. La prueba del release pasa porque corre dentro del checkout y encuentra `std/` subiendo carpetas. `install.ps1`, igual. | 19, 24 |
| D2 | **La huella del compilador vive en la capa más baja.** `vn-modules/build.rs` recorre el código de 38 crates y lo convierte en una constante de `vn-modules`, del que dependen 23 crates del binario. | Tocar `vn-interp`: `quick` 15 s y 23 crates; sin la huella ahí, 2,8 s y 4 crates. `release`: 40 s frente a 10 s. Tocar `vn-fmt` (3 dependientes reales) recompila 24. | 1, 14, 22 |
| D3 | **La huella sobre-invalida.** Un único número para todos los artefactos: cambiar el intérprete invalida la imagen `std`, las interfaces y el bytecode, aunque ninguno dependa de él. | La imagen depende de 13 crates (cierre de `vn-pipeline`); la huella abarca 38. Cada cambio en la VM cuesta ~4 s en la primera ejecución siguiente. | 6 |
| D4 | **Dos listas a mano para el mismo hecho.** `CRATES_WITHOUT_ARTIFACT_OUTPUT` (exclusiones de la huella global) y `CODEGEN_INPUTS` (entradas de la del JIT). Ninguna se deriva del grafo. `CODEGEN_INPUTS` incluye `vn-vm`, del que `vn-jit` no depende: cualquier cambio en la VM recompila `vn-jit` y todo lo que cuelga de él. | `vn-modules/build.rs`, `vn-jit/build.rs` | 6, 16 |
| D5 | **La imagen se construye relanzando el propio ejecutable.** `std_source::build_image` ejecuta `vn std-bundle` como subproceso; el hijo decide su modo mirando si `argv[1]` es `"std-bundle"`. | `print(1)` con caché vacía: 2,5 s de reloj y 0,03 s de CPU en el padre; el trabajo lo hace el hijo. | 1, 8, 16 |
| D6 | **La `std` es estado global del proceso.** Seis `OnceLock`: `PROVIDER`, `PROJECT_STD`, `RESOLVED`, `STD_INPUT`, `ACTIVE_STD`, `COMBINED_SPECS`. | `provider.rs`, `std_root.rs`, `provider_impl.rs` | 0, 1, 3 |
| D7 | **Construir la imagen escribe una caché que nadie lee.** Cada módulo deja su interfaz en `Area::Types`: 412 archivos. | Con caché vacía, `std-bundle` (`quick`): 1,68 s; sin esas escrituras, 1,05 s. | 8 |
| D8 | **La `std` se adivina subiendo carpetas.** Cualquier `std/math/mod.vn` en una carpeta ancestra del ejecutable sustituye a la biblioteca, y la `std` puede importar `runtime:`. | `std_root::find_dev_std_from` | 17, 23 |
| D9 | **La precedencia está invertida.** El `vn.toml` del proyecto gana a la variable de entorno; la convención es bandera > entorno > archivo. | `std_root::resolve_uncached` | — |
| D10 | **El invalidador de la `std` en desarrollo no tiene corte temprano.** La clave de una interfaz incluye el texto de todas sus dependencias transitivas: cambiar el cuerpo de una función invalida a todo módulo que la alcance. | `cache_io::interface_key`: digest de fuente + digests de fuente alcanzados | 22 |
| D11 | **Q3 y Q4 apenas añaden cobertura, y el binario sellado no se prueba.** Q1–Q4 cargan todos una imagen; cambia quién la construyó. Ningún cuadrante ejecuta el binario con la `std` incrustada. | `verify.ps1`, `ci.yml` | 19 |

## 2. Axiomas

Cada decisión de la sección 3 se deriva de estos seis principios.

- **A1. Un artefacto es válido si y solo si no cambió el código que define su
  significado.** No el del compilador entero: el de la clase de artefacto. Ese
  conjunto se **deriva del grafo de crates**, nunca de una lista escrita a mano.
- **A2. Compilar es una función pura.** `(identidad, fuentes) → artefactos`. La
  `std` es una entrada explícita de la sesión, no un hecho del proceso.
- **A3. Un solo motor de módulos.** Código del usuario, paquetes y `std` se
  resuelven, comprueban, compilan y cachean por el mismo camino. La `std` se
  distingue por un privilegio, no por un mecanismo.
- **A4. Lo que se distribuye es lo que se prueba.** El binario sellado es un
  artefacto de primera clase del CI, ejecutado fuera del checkout.
- **A5. La ubicación es explícita.** Bandera, entorno o manifiesto; si no hay
  ninguna, el paquete sellado. Nunca se busca.
- **A6. La invalidación se propaga por interfaces, no por texto.** Si una
  recompilación produce la misma interfaz, sus dependientes no se recompilan
  (*early cutoff*).

## 3. Diseño

### 3.1 Identidad por clase de artefacto

```rust
pub struct Toolchain {
    pub frontend: Identity,
    pub jit: Identity,
}
```

- `frontend` identifica interfaces, bytecode, plantillas e imágenes de paquete.
  Es la huella de las fuentes del cierre de `vn-pipeline`: hoy, 13 crates.
- `jit` identifica el código máquina cacheado. Es la huella del cierre de
  `vn-jit` y `vn-jit-image` (4 crates) combinada con `JitHelpers::layout_hash()`,
  que describe el ABI de la VM al que se enlaza el código. **El código fuente
  de `vn-vm` deja de ser una entrada**: el hecho del que depende el código
  máquina es el ABI, y ese hecho ya tiene su propio valor (Ley 6). *Condición de
  aceptación*: todo desplazamiento de la VM que el código máquina incruste debe
  estar en `layout_hash`. Si falta alguno, se amplía `layout_hash`; no se vuelve
  a hashear `vn-vm`.

**Dónde se calcula.** Un solo `build.rs`, en `vn-cli`, el crate hoja que se
recompila de todos modos con cualquier cambio. Lee los `Cargo.toml` del
workspace, deriva los dos cierres desde sus raíces (`vn-pipeline` y
`vn-jit` + `vn-jit-image`) y hashea solo esos fuentes. Las raíces se declaran
una vez como tabla tipada; los cierres se calculan.

**Cómo llega abajo.** Como valor: `Session::new(toolchain, std)`. El
`ArtifactStore` y el sobre de cada artefacto reciben la identidad de su clase
como parámetro. Se borran `vn-modules/build.rs`, `BUILD_FINGERPRINT`,
`compiler_identity()`, `CRATES_WITHOUT_ARTIFACT_OUTPUT`, `vn-jit/build.rs` y
`CODEGEN_INPUTS`.

**Ganancia medida.** Con la huella fuera de `vn-modules`, tocar `vn-interp`
pasa de 15 a 2,8 s en `quick` y de 40 a 10 s en `release`. Como la identidad
`frontend` no incluye la VM, el intérprete ni el JIT, cambiar cualquiera de
ellos ya no reconstruye la `std` ni las interfaces: la primera ejecución
siguiente cuesta 14 ms en vez de 4 s.

### 3.2 La `std` como paquete

`std/vn.toml` declara el paquete:

```toml
[package]
name = "std"
```

El motor de módulos compila cada módulo de cualquier paquete a tres artefactos
(interfaz, bytecode y plantillas) con una clave direccionada por contenido:

```
clave(m) = H(toolchain.frontend, H(fuente de m), [H(interfaz de d) para cada import directo d de m])
```

Es el modelo de los `.cmi` de OCaml y de los *action IDs* de Go. A diferencia
de la clave actual (D10), depende de la **interfaz** de las dependencias
directas y no del texto de las transitivas. Cambiar el cuerpo de
`std:http/client` recompila ese módulo; si su interfaz no cambia, no se toca
ningún otro.

**El privilegio.** La capa `Std`, la única que puede importar `runtime:`, se
concede al paquete que la sesión recibió como `std` (§3.5): por identidad, no
por ruta. `Layer::of_source_file` deja de consultar el sistema de archivos.
`std_root::in_source_tree` e `in_native_contracts` se borran.

**Los módulos `core:`.** Siguen siendo contratos de los crates nativos,
compilados por `vn-builtins` desde `include_str!`, porque su significado está
atado a la tabla de operaciones nativas del binario. Entran en la imagen como
hoy, identificados por `toolchain.frontend`.

### 3.3 La imagen sellada

Una **imagen de paquete** es el paquete compilado y congelado: el formato
actual de `std_image.rs`, generalizado como `PackageImage` (nombre del paquete,
identidad `frontend` con la que se construyó, tabla ordenada de módulos con
interfaz, bytecode, plantillas y fuente).

```rust
pub fn seal(toolchain: &Toolchain, package: &PackageTree) -> Result<PackageImage, Diagnostics>
```

`seal` es una función pura del proceso. Usa el motor de módulos en memoria y no
escribe la caché de tipos: la imagen **es** la caché (D7). Se borran el
subproceso, `IMAGE_BUILD_COMMAND`, la inspección de `argv`, `StdInput::Tree` y
el manifiesto de marcas de tiempo de `std_stamp.rs`. La comprobación de la
`std` en desarrollo lee y hashea las 155 fuentes (734 KB), lo que con xxh3 está
por debajo del milisegundo; el truco de `mtime` con ventana de 2 s no se
justifica (pendiente de medir en el commit que lo borra).

El formato sirve además para distribuir paquetes de terceros precompilados.
Queda fuera de este diseño, pero la decisión de formato no lo impide.

### 3.4 Sellar el binario

`vn seal --out <exe>` construye la imagen de la `std` con el propio binario y
escribe una copia del ejecutable con la imagen añadida al final, más un
epílogo fijo:

```
[ ejecutable ][ imagen ][ magic "VNSEAL" | versión | desplazamiento | longitud | hash ]
```

Al arrancar, `vn` lee los últimos bytes de su propio ejecutable. Si encuentra
el epílogo, valida el hash y usa la imagen; la `frontend` de la imagen debe
coincidir con la del binario, y por construcción coincide, porque la produjo
ese mismo binario.

| Alternativa | Veredicto |
|---|---|
| `include_bytes!` tras una feature (hoy) | Dos compilaciones de Cargo; cualquier cambio en la `std` vuelve a enlazar `vn-cli`; el CI la olvidó (D1). Se borra. |
| Datos añadidos al final con epílogo (Deno `compile`, Bun `--compile`) | Una sola compilación; sellar es copiar. Authenticode firma correctamente un PE con datos añadidos si se firma después de sellar (como los instaladores NSIS). **Se adopta.** |
| Sección o recurso inyectado (Node SEA con `postject`) | Necesario para la firma estricta de Mach-O. Hoy no hay objetivo macOS en el release; el lector queda tras una sola función para cambiar el contenedor cuando lo haya. |

El flujo de release queda así: `cargo build --profile dist`, `vn seal`,
ejecutar la suite con el binario sellado desde un directorio fuera del
checkout, firmar y empaquetar. `install.ps1` hace lo mismo. Se borran la
feature `embed-std`, `dist/std.vna`, `VN_STD_BUNDLE` y `StdProvenance::Embedded`,
que pasa a llamarse `Sealed`.

### 3.5 Ubicación explícita

Precedencia: **bandera > entorno > manifiesto del proyecto > imagen sellada**.

1. `--std <dir|@sealed>` en la línea de órdenes.
2. `VN_STD=<dir|@sealed>`.
3. `std = "<dir>"` en el `vn.toml` del proyecto. El `vn.toml` de la raíz de
   este repositorio lo declara (`std = "std"`): el desarrollo de Varn usa el
   árbol porque lo dice, no porque lo encuentre.
4. La imagen sellada del propio binario.

Sin ninguna de las cuatro (un binario sin sellar fuera de un proyecto que la
declare), `vn` se detiene con un error que nombra las dos salidas: sellar el
binario o declarar `std`. Se borra `find_dev_std_from` (D8).

Cuando la `std` viene de un árbol, la sesión la construye en proceso con `seal`
y la caché por módulo de §3.2 (en `Area::Std`, bajo `toolchain.frontend`). En
la práctica: tocar un módulo de la `std` recompila ese módulo y los que
cambien de interfaz; tocar el compilador reconstruye la `std` entera en
proceso (1,05 s medido en `quick`, antes de cualquier paralelismo).

### 3.6 Cero estado global

`Session` posee la `std` como `Arc<StdPackage>`, inmutable y compartida entre
las sesiones aisladas del ejecutor de tests (Ley 3: una tabla, un dueño,
compartida por `Arc`). El resolutor la consulta por la sesión. Se borran los
seis `OnceLock` de D6 y el trait `StdlibProvider` con su registro global. El
LSP materializa las fuentes para «ir a la definición» bajo la identidad de la
imagen, no bajo la huella del compilador.

### 3.7 Verificación

| Cuadrante | Qué prueba |
|---|---|
| Q1 árbol + JIT | La `std` del repositorio, construida en proceso |
| Q2 árbol + intérprete | Lo mismo sin JIT |
| **QS sellado** | El binario sellado, ejecutado desde fuera del checkout con `VN_STD` vacía: el artefacto que se distribuye |
| GC, Q5 | Sin cambios |

Una puerta adicional exige que la imagen construida en proceso desde el árbol
sea **idéntica byte a byte** a la sellada. Con esa igualdad, Q1 y Q2 prueban la
misma `std` que se distribuye, y Q3 y Q4 se borran: la matriz pasa de seis
cuadrantes a cinco, y el único nuevo es el que faltaba (D11).

## 4. Referentes

| Sistema | Cómo resuelve su biblioteca estándar | Qué toma Varn |
|---|---|---|
| Rust | `std` precompilada como rlibs en un *sysroot* de ruta fija relativa al ejecutable; `-Zbuild-std` para recompilarla | Distribución precompilada; ruta nunca buscada |
| Go | Fuente en `GOROOT`; caché de compilación direccionada por contenido con *action IDs* que incluyen los datos de exportación de las dependencias | Clave por módulo con interfaces de dependencias (§3.2) |
| OCaml | Cada `.cmo`/`.cmx` registra el digest de los `.cmi` que usó; la consistencia se comprueba por interfaz | Corte temprano por interfaz (A6) |
| Swift | `.swiftmodule` precompilados con interfaz textual estable para evolución | Interfaz separada de implementación en la imagen |
| C# / .NET | Ensamblados de referencia separados de los de implementación | Ídem |
| Dart | `platform.dill` (núcleo compilado) distribuido con el SDK | La imagen como artefacto del SDK |
| Deno, Bun | Instantánea de su runtime incrustada; `compile` añade el programa al final del ejecutable | Sellado por datos añadidos (§3.4) |
| Node SEA | Inyección como recurso o sección con `postject` | Contenedor futuro para Mach-O |
| Salsa, Shake, rustc | Recomputación con corte temprano: un resultado igual detiene la propagación | Fundamento de A6 |

Varn hoy distribuye como el primer grupo (imagen precompilada) pero construye
como Go, sin su caché por paquete. El diseño elige un modelo para cada cosa:
para **distribuir**, imagen precompilada y sellada (Rust, Dart, Deno); para
**construir en desarrollo**, motor de módulos con claves por contenido y corte
temprano (Go, OCaml, Salsa).

## 5. Plan de commits

Ordenado por cimientos (Ley 14). Cada commit es atómico y declara ganancia,
verificación y código borrado (Ley 10).

| # | Commit | Borra | Verificación |
|---|---|---|---|
| 1 | Identidad por clase de artefacto, calculada en `vn-cli` y pasada como valor | `vn-modules/build.rs`, `vn-jit/build.rs`, las dos listas, `BUILD_FINGERPRINT` | Tiempos de recompilación tras tocar `vn-interp`, `vn-fmt` y `vn-checker`; caché del JIT en modo `verify` |
| 2 | La `std` es un valor de la sesión | Seis `OnceLock`, `StdlibProvider` global | Suite completa en todos los cuadrantes |
| 3 | `seal` en proceso | Subproceso, inspección de `argv`, `std_stamp.rs`, escrituras de tipos al sellar | Imagen idéntica byte a byte a la actual; tiempo con caché vacía |
| 4 | Clave por módulo con interfaces de dependencias | Clave transitiva por texto | Tocar el cuerpo de un módulo de la `std` recompila uno solo |
| 5 | Ubicación explícita y precedencia | Búsqueda por ancestros | Binario sin sellar fuera del repo: error claro |
| 6 | `vn seal` y lector del epílogo | Feature `embed-std`, `dist/std.vna`, `VN_STD_BUNDLE` | Binario sellado fuera del repo: suite completa |
| 7 | CI, `verify.ps1` e `install.ps1` sobre el binario sellado | Q3, Q4 | Release simulado de principio a fin |

## 6. Riesgos y preguntas abiertas

- **Cobertura de `layout_hash`.** Si el código máquina incrusta algún
  desplazamiento de la VM que no esté en él, la caché del JIT podría reutilizar
  código obsoleto. El commit 1 debe auditarlo antes de dejar de hashear `vn-vm`.
- **Determinismo de las interfaces.** El corte temprano exige que la misma
  interfaz se serialice siempre igual. La imagen ya es determinista, lo que lo
  sugiere, pero el commit 4 debe probarlo por módulo.
- **Paralelismo al sellar.** Los 155 módulos forman un grafo acíclico; los
  niveles independientes podrían comprobarse en paralelo. Solo se justifica si,
  tras los commits 1 a 4, reconstruir la `std` entera sigue costando más de lo
  aceptable en el ciclo diario.
- **Firma en macOS.** Los datos añadidos no pasan la validación estricta de
  `codesign`. No bloquea: hoy no hay objetivo macOS.
- **Paquetes de terceros precompilados.** El formato lo permite; cómo y cuándo
  se distribuyen es una decisión aparte.

## 7. Objetivos medibles

| Medida | Hoy | Objetivo |
|---|---|---|
| Recompilar `quick` tras tocar `vn-interp` | 15 s | ≤ 3 s (2,8 s medido con la huella retirada) |
| Recompilar `release` tras tocar `vn-interp` | 40 s | ≤ 10 s (medido) |
| Primera ejecución tras tocar la VM, el intérprete o el JIT | ~4 s | ~14 ms (la `std` no se invalida) |
| Primera ejecución tras tocar el compilador | ~4 s | ≤ 1,1 s (1,05 s medido sin subproceso ni escrituras) |
| Tocar el cuerpo de un módulo de la `std` | reconstruye 155 módulos | recompila 1 |
| Release ejecutado fuera del repositorio | falla | pasa la suite |
| Cuadrantes de `verify` | 6, ninguno sobre el binario distribuido | 5, uno sobre el binario distribuido |
