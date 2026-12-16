# IraFiles · 16 de diciembre de 2026

Motor de Windows sin interfaz. Consultar Git para la revisión y cambios
locales. Contratos en [arquitectura](ARCHITECTURE.md) y series reproducibles
en [benchmarks](benchmarks/README.md).

## Estado

- El escáner NT adapta el búfer de 4 a 32 KiB y conserva la alternativa
  estándar. La última mediana de listado ordenado de 100.000 entradas fue
  44,41 ms frente a 54,84 de FindFirstFileExW. Un primer lote por debajo
  del 75 % conserva los 4 KiB para consultar el siguiente. El pico en vacío
  bajó un 87,5 %. Hay regresiones en carpetas
  pequeñas y en el p95 de primera entrada con 10.000 nombres.
- El índice recursivo estándar retiene 47,50 bytes por entrada en la
  serie de un millón. Permite persistencia, filtros y comodines. Una copia
  persistida puede estar desactualizada. Los avisos agrupan cambios y
  desencadenan un recorrido en el siguiente update. Mantener sondeo para
  recuperar eventos perdidos.
- Engine crea hilos al primer uso para reducir el arranque. La primera
  entrada llegó en 218 µs dentro del proceso. Empeoró el primer bloque
  de 50. Hay colas acotadas para disco, red, búsqueda, índice, escrituras
  y miniaturas, vistas compartidas y acciones sin extensiones.
- Las escrituras requieren padres de confianza. La copia verifica el flujo
  principal. No copia árboles, ACL ni flujos alternativos. No hay recuperación
  automática tras corte de corriente. Un plazo vencido no revierte cambios.

## Validación

Tras ajustar el lector pasaron formato, Clippy, pruebas, las dos series
rápidas, el ejemplo y la comparación grande. En la entrega anterior pasaron
formato, Clippy ordinario y con todas las características,
documentación con advertencias como errores, 50 pruebas en debug y release,
48 con todas las características y una prueba opcional de vídeo AVI.
Se comprobaron BMP, invalidación, saturación simulada de red, cancelación,
conflictos y lectura de caché dañada. Se ejecutaron los dos benchmarks
rápidos, el ejemplo release sobre src, las series interactivas y Win32
completas y la serie de un millón al integrar persistencia.

## Pendiente

Pasó la prueba real de USN por archivo con alta, enlace duro, cambio de
nombre y escritura sin elevación. También se repitieron formato, Clippy,
pruebas, benchmarks rápidos y ejemplo release. Para reproducirla usar
`cargo test --test ntfs file_stamps -- --ignored`.

La lectura del volumen volvió a devolver acceso denegado (5). Los lectores opcionales
MFT y USN V2 cuentan con pruebas de formato, sin validación de volumen.
El enlace simbólico real requería el privilegio 1314 en la sesión previa.
En un entorno habilitado ejecutar

```powershell
cargo test --test engine read_journal_header -- --ignored
cargo test --test scan dangling_link_is_not_followed -- --ignored
cargo test --test video -- --ignored
```

Siguiente paso verificable en un volumen NTFS desechable con permisos.
Asignar a IRAFILES_TEST_DRIVE la letra de ese volumen y ejecutar
`cargo test --test ntfs journal_and_mft -- --ignored`. La prueba contrasta
altas, renombrados y enlaces duros antes de activar reconciliación incremental.
Medir por separado
SMB con desconexiones, caché fría, memoria residente y consultas equivalentes
a Windows Search. Los tiempos de Win32 no representan al Explorador completo.
