# RFC 0007: programa compilado reubicable, compacto y optimizado entero

- Estado: accepted
- Autor: carlos-burelo
- Fecha: 2026-12-03

## Resumen

El programa compilado, el que llevan la caché y el ejecutable, es cerrado: no depende de la carpeta donde se compiló, no lleva datos de la caché, se decodifica con pocas reservas de memoria y se optimiza como un todo.

## Motivación

Las mediciones se hicieron sobre la salida `.vnc`, que ya se retiró: solo la ejecutaba la misma compilación de `vn` y duplicaba al ejecutable.

Medido en `release` sobre un programa de 200 módulos con 20 funciones cada uno (448 KB de fuente, `.vnc` de 2,09 MB):

- La ruta absoluta de la máquina de compilación es la identidad de cada módulo. Queda dentro del `.vnc`, el mismo fuente en dos carpetas da archivos distintos (Ley 4) e `import.meta.dirname` de un `.vnc` movido sigue devolviendo la carpeta de compilación.
- `ModuleGraphArtifact` mezcla el programa con huellas de fuentes, resoluciones para revalidar y avisos, que solo usa la caché.
- Las cadenas se repiten: una misma firma de contrato aparece 4200 veces y la ruta de entrada 201.
- Decodificar cuesta 9,9 ms de los 18,7 ms que el proceso pasa dentro de `main`; liberar el programa, 1,4 ms. `FunctionProto` ocupa 744 bytes y `precompiled_modules` copia cada uno.

## Diseño

### 1. Identidad separada de ubicación

- Un módulo local se identifica por su ruta relativa a la carpeta del módulo de entrada, con `/` y prefijo `./` o `../`. Un paquete instalado bajo el proyecto sigue la misma regla. `std`, `core` y `runtime` no cambian.
- Esa identidad es la que llega a TIR, al bytecode, a los nombres cualificados de clases y a los testigos de contrato. Ninguna ruta absoluta llega al TIR.
- La ejecución recibe la raíz del programa: la carpeta de la entrada al ejecutar fuentes y la carpeta del ejecutable al ejecutar un compilado. `import.meta.dirname` es la raíz unida a la carpeta de la identidad.
- El programa lleva una tabla de enlaces `(importador, especificador) → destino`. Un import estático o dinámico presente en la tabla no toca el disco.
- Un módulo local en otra unidad de disco que la entrada es un error de compilación.

### 2. Programa y entrada de caché

- `Program`: identidad de la entrada, módulos, enlaces, tests, módulos nativos y capacidades requeridos. Es el contenido de un programa autónomo.
- `CacheEntry`: huellas de fuentes, resoluciones, avisos y un `Program`.

### 3. Formato

- Tablas de cadenas y de tipos por programa; el resto referencia por índice.
- Los contratos de parámetros son entradas de la tabla de tipos, no texto.
- La decodificación reserva por tabla y por sección, no por elemento.
- `Program` se decodifica una vez y se comparte; no se clona.

### 4. Programa entero

Antes de emitir un ejecutable: eliminación de funciones y clases no alcanzables desde la entrada y los tests (incluida `std`), integración entre módulos y enlace de imports a slots.

## Ganancia y verificación

Sobre el programa de 200 módulos:

- Dos carpetas distintas producen un programa idéntico byte a byte.
- El programa no contiene ninguna ruta absoluta.
- Movido y sin fuentes se comporta como el `.vn`, incluido `import.meta`.
- Decodificar: de 9,9 ms a 3 ms o menos. Si el formato no lo alcanza, se vuelve a decidir antes de plantear mapeo en memoria.
- El arranque de un programa de un módulo no empeora y los benchmarks no tienen regresión fuera del ruido (Ley 22).

## Qué se borra

La ruta absoluta como `ModuleId::Local` en artefactos, `ModuleGraphArtifact`, `precompiled_modules` y el texto de `ParamContract.desc`.

## Alternativas

- Mapear el archivo y usarlo sin decodificar: exige `unsafe` y validación exhaustiva. Condicionado al umbral anterior.
- Foto del estado inicializado: preparar `std` y crear la VM suman unos 3 ms.
- Un archivo de bytecode distribuible: exigiría un formato estable entre versiones.
- Reescribir rutas al serializar: dejaría dos representaciones de la identidad (Ley 8).

## Preguntas abiertas

- Validación de un artefacto hostil: necesita su propia auditoría.
