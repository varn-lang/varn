# Biblioteca estándar: pendientes

- **macOS.** `Attachment` añade la imagen al final del ejecutable, y eso no pasa
  la firma estricta de Mach-O. Cuando haya objetivo macOS en el release,
  necesita escribir una sección propia y volver a firmar, verificado en una
  máquina macOS.
