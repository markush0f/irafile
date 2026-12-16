# IraFiles · 16 de diciembre de 2026

Primera versión funcional de las fases 1 a 6. Queda una verificación de
enlaces simbólicos pendiente por permisos. Consultar Git para cambios locales.

## Resultados y decisiones

- Se conserva el escáner estándar en producción. En el [experimento NT](benchmarks/README.md)
  con 100.000 entradas, pasar de 4 a 32 KiB redujo el listado a 43,67 ms
  frente a 58,76 ms de Win32 y 63,89 ms del motor actual en la confirmación.
  Los cuatro CSV están versionados. El prototipo rechaza puntos de reanálisis.
- El índice volátil alcanzó 88,75 bytes por entrada y 3,6 µs de mediana
  hasta el primer acierto exacto con un millón de entradas. El sondeo
  reconstruye la vista completa. No se midieron MFT, USN ni caché fría.
- En Windows se verifican copias del flujo principal y se opera por
  identificador sin reemplazar destinos. Requiere padres estables de
  confianza. Sin copia recursiva ni movimiento entre volúmenes.
  Ver contratos y límites en ARCHITECTURE.md.

## Verificación y siguiente paso

Formato, Clippy, cargo doc, 37 pruebas ordinarias y 35 con todas las
características, benchmarks rápidos, ejemplo release, cuatro series NT
y series completas de Windows, escala, tiempos y asignaciones de rutas.
Ver benchmarks/README.md y benchmarks/2026-12-16/. Se verificaron ACL,
uniones NTFS, 128 cancelaciones, recuperación del índice y conflictos.

Ejecutar `cargo test --test scan dangling_link_is_not_followed -- --ignored`
en un entorno que permita crear enlaces simbólicos. Aquí falló con el error
1314. Siguiente paso: validar el candidato de 4 a 32 KiB ante enlaces,
errores parciales, filtros y cancelación. Repetir con otra distribución de
nombres y tipos de entrada antes de cambiar el recorrido predeterminado.
