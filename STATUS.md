# IraFiles · 16 de diciembre de 2026

Primera versión funcional de las fases 1 a 6. Queda una verificación de
enlaces simbólicos pendiente por permisos. Consultar Git para cambios locales.

## Resultados y decisiones

- Se conserva el escáner estándar. La reserva de capacidad y la agrupación
  redujeron tiempo y memoria con 100.000 entradas, con regresión temporal
  en 10.000. El listado de 100.000 quedó cerca de Win32 (60,59 frente a
  60,20 ms de mediana). Win32 gana en enumeración sin ordenar.
- El índice volátil alcanzó 88,75 bytes por entrada y 3,6 µs de mediana
  hasta el primer acierto exacto con un millón de entradas. El sondeo
  reconstruye la vista completa. No se midieron MFT, USN ni caché fría.
- En Windows se verifican copias del flujo principal y se opera por
  identificador sin reemplazar destinos. Requiere padres estables de
  confianza. Sin copia recursiva ni movimiento entre volúmenes.
  Ver contratos y límites en ARCHITECTURE.md.

## Verificación y siguiente paso

Formato, Clippy, cargo doc, 33 pruebas ordinarias y 31 con todas las
características, benchmarks rápidos, ejemplo release, diagnóstico rápido
y series completas de Windows, escala, tiempos y asignaciones de rutas.
Ver benchmarks/README.md y benchmarks/2026-12-16/. Se verificaron ACL,
uniones NTFS, 128 cancelaciones, recuperación del índice y conflictos.

Ejecutar `cargo test --test scan dangling_link_is_not_followed -- --ignored`
en un entorno que permita crear enlaces simbólicos. Aquí falló con el error
1314. Después repetir la comparación Win32 en árboles con otra distribución
de nombres, tamaños y proporción de directorios antes de cambiar el backend.
