# IraFiles · 16 de diciembre de 2026

Integración NT, robustez y ampliación de benchmarks completadas, salvo
la comprobación de enlace simbólico real indicada abajo. Consultar Git
para la revisión y cambios locales.

## Estado y decisiones

- En Windows `scan` y `list` usan la consulta NT de 4 a 32 KiB. Si la
  apertura inicial falla se intenta el lector estándar. Se puede forzar
  cualquiera de los lectores. No se repiten entradas tras un error parcial.
  `scan_until` cancela antes de procesar otra entrada, incluso con filtros.
  El índice recursivo sigue usando el lector estándar.
- El [listado de 100.000](benchmarks/README.md) tardó 43,28 ms de mediana
  frente a 53,28 ms de Win32 en la comparación por parejas con ordenación
  equivalente. La ganancia depende de la carga. La carpeta de 100 entradas
  fue algo más lenta y el recorrido sin ordenar de un millón empeoró en p95.
- El índice es volátil, el monitor reconcilia mediante sondeo y las
  operaciones exigen padres de confianza. Ver ARCHITECTURE.md para límites.
  No se midieron MFT, USN, unidades de red ni caché fría.

## Verificación y siguiente paso

Pasaron formato, Clippy, cargo doc, 40 pruebas ordinarias y 38 con todas
las características. Se ejecutaron benchmarks rápidos, ejemplo release,
comparación Win32, matriz de cargas y un millón de entradas con CPU y
asignaciones. Se mantuvieron los CSV en benchmarks/2026-12-16/. La serie
del millón precede al cambio de cancelación. Pasaron ACL, uniones NTFS,
errores parciales, nombres UTF-16, rutas largas y liberación de recursos.

Windows devolvió 1314 al crear el enlace simbólico de prueba. En un
entorno con ese permiso, ejecutar
`cargo test --test scan dangling_link_is_not_followed -- --ignored`.
Repetir la serie del millón para investigar la variabilidad del p95 en
recorridos prolongados antes de ajustar de nuevo los tamaños de lote.
