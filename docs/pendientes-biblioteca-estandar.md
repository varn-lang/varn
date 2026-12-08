# Biblioteca estándar: pendientes

El sistema (identidad por clase de artefacto, std como valor de la sesión,
imagen construida en proceso, resellado incremental, ubicación explícita y
`vn seal`) está implementado. Quedan:

- **Doble comprobación al sellar.** Para cada módulo, obtener su interfaz ejecuta
  el checker completo y compilarlo lo vuelve a ejecutar. Construir la `std`
  entera cuesta unos 650 ms en `release`.
- **Sellado en paralelo.** Los módulos forman un grafo acíclico. Solo se
  justifica si, resuelto el punto anterior, el coste sigue siendo alto.
- **macOS.** Los datos añadidos al final no pasan la firma estricta de Mach-O.
  Cuando haya objetivo macOS, `Attachment` necesita una sección propia.
