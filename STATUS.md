# IraFiles · 16 de diciembre de 2026

Motor de Windows y aplicación GPUI independiente. Consultar Git para la revisión y cambios
locales. Contratos en [arquitectura](ARCHITECTURE.md) y series reproducibles
en [benchmarks](benchmarks/README.md).

## Estado

- `ui/build.ps1 -Watch` compila en debug y abre una copia temporal de la
  aplicación. Al cambiar una fuente o un manifiesto, recompila y sustituye
  la ventana solo si Cargo termina correctamente. Se verificaron dos
  arranques y el cierre de la primera ventana al detectar un archivo nuevo
  en `ui/src/`. El reinicio recupera la carpeta inicial del comando.

- La fila seleccionada se distingue por el fondo, con el mismo margen
  izquierdo que las demás filas.

- Barra de comandos de solo lectura bajo la ruta. Se quitaron los
  cambios de fondo y de cursor al pasar el puntero. Los botones de ordenación
  muestran el criterio y el sentido activos. Detalles abre una franja
  con la ruta, el tipo y el tamaño de la selección. Se comprobó Detalles
  al seleccionar una carpeta en Windows. Pasaron formato, Clippy, prueba
  de pestaña y compilación release. Queda probar a distintas escalas.

- Interfaz GPUI compacta sin marca. El título muestra la carpeta y se
  eliminó el encabezado repetido para ganar dos filas a 1080 × 694.
  Transiciones de 150 ms al abrir pestañas y copiar. Se descartó animar
  cada cambio de pestaña por el consumo de CPU observado.
  Pasaron formato, Clippy sin avisos, prueba de pestaña y compilación
  release de `ui/`. Se revisaron capturas de Windows.
- La pestaña activa comparte fondo con la barra de navegación y se une
  mediante curvas de 10 px. Se trasladó la animación del subrayado al icono.
  Se comprobó la unión con dos pestañas en Windows y se repitieron las
  validaciones de UI. Queda revisar el desbordamiento con muchas pestañas.
- Comprobación exploratoria anterior al ajuste de las curvas, con dos pestañas de la raíz del proyecto
  (17 entradas, unidad y caché sin caracterizar). Cinco tandas de ocho
  cambios separados por 300 ms. CPU del proceso por tanda en release,
  mediana y p95 por rango más próximo, 46,875 y 93,75 ms en la versión
  original y 46,875 y 62,5 ms ahora. Muestra pequeña y resolución de
  15,625 ms. No mide latencia, GPU ni el coste de las transiciones.
  Queda validar la confirmación de copia y medir fotogramas a varias escalas.

- Primera [ventana GPUI](ui/README.md) en un paquete separado. Desde la
  raíz, `.\ui\build.ps1 -Run` abre la carpeta de trabajo. Se probaron
  compilación, arranque de la ventana en Windows y lógica de pestaña.
  Lista virtualizada, apertura de archivos, filtro del nivel visible,
  navegación por ruta, historial y ordenación por nombre y tamaño.
  La ventana no expone aún miniaturas, búsqueda recursiva ni escrituras.

- La búsqueda literal usa SSE2 en x86-64 para hasta 16 inicios posibles
  y mantiene memchr como alternativa general. En un millón de nombres
  sintéticos, la mediana de contar 250.000 coincidencias bajó de 9,57 a
  4,59 ms. Los comodines con prefijo literal consultan un intervalo del
  índice ordenado. Engine::search_glob ejecuta en segundo plano y las
  búsquedas canceladas ya no devuelven un conjunto parcial como completo.

- El escáner NT adapta el búfer de 4 a 32 KiB y conserva la alternativa
  estándar. La última mediana de listado ordenado de 100.000 entradas fue
  44,41 ms frente a 54,84 de FindFirstFileExW. Un primer lote por debajo
  del 75 % conserva los 4 KiB para consultar el siguiente. El pico en vacío
  bajó un 87,5 %. Hay regresiones en carpetas
  pequeñas y en el p95 de primera entrada con 10.000 nombres.
- El índice recursivo estándar retiene 47,50 bytes por entrada en la
  serie de un millón. Permite persistencia, filtros y comodines. Una copia
  persistida puede estar desactualizada. Los avisos agrupan cambios y
  desencadenan un recorrido en el siguiente update. El modo opcional
  track_partitioned relee las ramas modificadas de árboles locales sin
  enlaces duros cruzados. Con una de 32 ramas modificada pasó de 7,70 a
  0,77 ms. Con cambios en todas empeoró un 2,4 %. Usar reconcile para
  recuperar eventos perdidos. Se corrigieron fechas de directorios
  obsoletas usando la consulta directa durante el recorrido.
- Engine crea hilos al primer uso para reducir el arranque. La primera
  entrada llegó en 218 µs dentro del proceso. Empeoró el primer bloque
  de 50. Hay colas acotadas para disco, red, búsqueda, índice, escrituras
  y miniaturas, vistas compartidas y acciones sin extensiones.
- Las escrituras requieren padres de confianza. La copia verifica el flujo
  principal y cuenta los bytes comprobados. Para 4 KiB, ajustar los búferes
  redujo el pico de 524.752 a 8.656 bytes. Se observaron regresiones de
  tiempo con 1 byte y 64 KiB. No copia árboles, ACL ni flujos alternativos. No hay recuperación
  automática tras corte de corriente. Un plazo vencido no revierte cambios.

## Validación

Pasaron formato, Clippy ordinario y con todas las características,
documentación con advertencias como errores, 60 pruebas en debug y release,
58 con todas las características y dos
pruebas opcionales de vídeo AVI y USN por archivo. Se ejecutaron las dos
series rápidas, el ejemplo release sobre src, las consultas sintéticas,
la persistencia y el banco de copia. Se comprobó cancelación durante la
verificación de archivos vacíos y en los límites del búfer.
Las comparaciones de refresco y listado Win32 son anteriores.
Las pruebas de refresco pasaron 20 repeticiones en release antes de añadir
la reconciliación forzada. Verifican renombrados, cambios simultáneos,
persistencia, remapeo de padres y la alternativa de recorrido completo.
Se comprobaron BMP, invalidación, saturación simulada de red, cancelación,
conflictos y lectura de caché dañada. Repetir con un millón de entradas
reales dio 4,60 ms de mediana y 6,82 ms de p95 para 250.000 coincidencias.
Después se cambió la persistencia a bloques de 64 KiB. En 100.000 registros
el pico de guardado bajó de 7,47 MB a 67 KB y el de lectura de 9,70 MB
a 4,82 MB. Empeoraron los p95. Pasaron cancelación de guardado y lectura,
CRC de varios bloques y truncamiento. La prueba anterior de 31 procesos
midió 14,66 ms hasta recibir la primera entrada con caché caliente.
Una vista y 32 vistas de la misma raíz dieron 10,83 MB de RAM residente
mediana con 10.000 entradas. Consultar MEMORY.md para el alcance.

Pasó la prueba real de USN por archivo con alta, enlace duro, cambio de
nombre y escritura sin elevación. Para reproducirla usar
`cargo test --test ntfs file_stamps -- --ignored`.

## Pendiente

La aplicación pasó formato, Clippy, prueba de navegación y compilación
release. Comprobar la presentación y la interacción real con teclado y ratón.
Medir los tiempos de la ventana y los fotogramas de desplazamiento aparte.
La sesión de control de escritorio no disponía del entorno node_repl.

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
Medir por separado SMB con desconexiones, caché fría y consultas equivalentes
a Windows Search. El equipo solo ofreció recursos SMB especiales y la consulta
de Windows Search limitada al repositorio no devolvió resultados. Los tiempos
de Win32 no representan al Explorador completo.
