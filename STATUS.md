# IraFiles · 23 de diciembre de 2026

Cabecera flotante de dos filas con la paleta de cada tema. Se actualizó la posición del botón de acciones en la prueba de ventana y se renovó la captura compartida por los README. Probadas ventanas de 1164 y 780 px de ancho, dos pestañas y filtro integrado en Graphite e Ivory. En OLED Black se comprobó el acceso a Actions con las nuevas coordenadas. Pasaron formato, Clippy, release y 29 pruebas de interfaz, con cuatro omitidas. Pendiente actualizar la instalación cuando esté cerrada.

La barra inferior deja libre el área de mensajes en reposo. Conserva recuento, controles de vista, selección, progreso y errores. La portada mantiene el icono del ejecutable y comparte con la guía de escritorio una captura nueva de la compilación release en Graphite con datos sintéticos. Se comprobó visualmente que no aparece el indicador de reposo. Pasaron formato, Clippy, compilación release y 29 pruebas de interfaz, con cuatro omitidas. La instalación abierta conserva su versión anterior.

Portada del repositorio y guía de escritorio en inglés. El README agrupa el icono del ejecutable (`ira-files.png`, mostrado a 176 px) y el título en un único encabezado para reducir el espacio entre ambos. Se verificaron la ruta y las dimensiones del PNG original (2048 × 2048), los 13 enlaces locales de las guías y sus referencias, y ambos ejemplos de consola en release. Los documentos técnicos siguen en español.

## Rendimiento del explorador

En 100.000 archivos locales la mediana de navegación visual bajó de 61,70 a 27,95 ms. El servicio de listado completo bajó de 54,12 a 47,51 ms. [Método y límites](benchmarks/README.md). Próximo paso verificable, repetir con caché fría y medir el tiempo hasta que se habilita la selección.

Listados compactos progresivos, precarga local y vigilancia compartida integrados. Se conservan las rutas nativas y se limita la selección durante la carga para impedir acciones por posición sobre resultados provisionales.

Índices por raíz y paginación con comodines. Motor y caché pasaron 11 pruebas, una omitida. Se mantiene la carga secuencial porque mapear el archivo no redujo la mediana en 10.000 entradas.

Copias verificadas con reanudación por archivo. En el SSD local, 32 archivos de 256 KiB tardaron 198,23 ms en serie y 132,98 ms con cuatro trabajadores de mediana. Pasó la recuperación tras detener un proceso y omitir un destino ocupado. Pendientes archivos grandes, HDD y SMB.

El ensayo NT conserva 4 y 32 KiB en producción. Con 100.000 entradas,
los bloques mayores y la conversión concurrente con 64 KiB aumentaron la
mediana frente al lector actual. Pasaron formato, Clippy, las cuatro pruebas
de lotes y el banco de lotes rápido y completo. Falta validar en SMB.

Pasaron formato y Clippy con avisos como errores en ambos proyectos,
74 pruebas del motor y 29 de interfaz. Quedaron 8 y 4 omitidas respectivamente.
El banco de copia verificada se ejecutó por separado en release.
Se ejecutaron los bancos de motor, memoria, lotes e interacción y el ejemplo
release sobre src. En el ensayo rápido, el p95 de primera entrada para 100
elementos superó al de la biblioteca estándar (47,1 frente a 35,5 µs).
La lectura NT también reserva más memoria para sus bloques en carpetas pequeñas.

Motor de Windows y aplicación GPUI independiente. Consultar Git para la revisión y cambios
locales. Contratos en [arquitectura](ARCHITECTURE.md) y series reproducibles
en [benchmarks](benchmarks/README.md).

## Estado

- Integración con Windows activa para la cuenta actual. El instalador
  `ui/windows-integration.ps1` actualizó `%LOCALAPPDATA%\Programs\IraFiles\IraFiles.exe`
  y registró **Abrir en IraFiles** para carpetas, unidades y fondo en
  **Mostrar más opciones**. `EnableDefault` asoció la apertura de carpetas
  y unidades y registró el comando de `Win+E`. `DisableDefault` restaura
  las asociaciones previas y `RemoveIntegration` también retira el menú.
- En Windows 11 compilación 26300, `ui/tests/windows-integration.ps1 -VerifyRollback`
  abrió una carpeta con espacios y Unicode mediante tres verbos del Shell,
  abrió `C:\` y ejecutó `OpenNewWindow` con el perfil como destino. Probó
  retirada y reactivación y conservó valores previos expandibles y cambios
  posteriores de terceros. La pulsación automatizada de `Win+E` no abrió un
  proceso observable. No había una ruta UNC accesible para el ensayo.
- **Mostrar en carpeta** devolvió `E_ABORT` con la apertura predeterminada
  activa y volvió a funcionar tras desactivarla. También falló al asignar
  el verbo predeterminado a IraFiles o sustituir el comando de `Folder`.
  Queda validar `Win+E` con el teclado en una sesión interactiva y probar una
  ruta UNC con `-NetworkFolder`. El menú principal de Windows 11 queda
  pendiente de una extensión con identidad de paquete.

- Ejecutable Windows GUI listo en `ui\target\release\irafiles-ui.exe`
  (`#![windows_subsystem = "windows"]`, x64, solo DLL del sistema y
  `VCRUNTIME140.dll`). `ui/build.rs` recorta el margen transparente de
  `ira-files.png` (alfa > 8, centrado en cuadrado con ~3 % de margen),
  genera el icono multi-resolución (16, 24, 32, 48, 64, 128 y 256 px) y lo
  incrusta como recurso `1 ICON` únicamente en el binario `irafiles-ui`
  usando `embed-resource` 3.0.12 e `image` (`ico`) en `[build-dependencies]`.
  `ui/build.ps1 -Watch` vigila también `ui/build.rs` e `ira-files.png`.
  El logo no aparece ni se carga en ningún módulo de `ui/src/`.
- Validación del ejecutable e icono: `cargo fmt --manifest-path ui/Cargo.toml --check`,
  `cargo clippy --locked --manifest-path ui/Cargo.toml --all-targets -- -D warnings`,
  `cargo test --locked --manifest-path ui/Cargo.toml` (27 superadas, 3 ignoradas),
  `.\ui\build.ps1` en release, comprobación PE (`RT_GROUP_ICON #1`,
  `RT_ICON #1..#7`, `RT_MANIFEST #1`, subsistema Windows GUI), inspección
  visual de los tamaños 48 y 256 extraídos con `LoadImageW` sobre `#1`
  (cobertura opaca en 32×32 de 38 % a 65 % y en 256×256 de 33 % a 59 %) y
  actualización de la instalación por usuario en
  `%LOCALAPPDATA%\Programs\IraFiles\IraFiles.exe`.
  Limitación: si la caché de iconos del Explorador retiene la miniatura previa,
  puede requerir reiniciar `explorer.exe`; en equipos sin el redistribuible
  de Visual C++ hará falta `VCRUNTIME140.dll`.

- El clic derecho prepara **More options...** en un hilo STA mientras
  se muestra el menú rápido. Esc cancela la espera. Se vuelve a comprobar
  la selección antes de abrir el menú. Se declara `async-channel` 2.5,
  ya presente en Cargo.lock, para avisar a la interfaz sin sondeo.
- Con 300 ms de adelanto, primera espera restante de 244,7 ms y p95
  posterior de 0,003 ms para recibir el menú preparado. El menú rápido
  pasó de 3,48 a 3,80 ms de mediana y de 5,07 a 5,38 ms de p95.
  [Método y series](benchmarks/README.md). La prueba de los dos clics
  perdió el foco. Falta medir la presentación completa y probar comandos
  de terceros y selecciones grandes en una sesión interactiva.
- Interfaz validada con formato, Clippy, 27 pruebas en depuración y
  release, pruebas separadas de reentrada OLE, preparación, apertura y
  cancelación, compilación del binario y la sonda y `IRA_MENU_PROBE`.
  Sin cambios en el motor.

- Corregido el cierre de la interfaz al volver a entrar durante el arrastre
  sin Alt. El volcado del proceso 27740 mostraba una lectura de `0x14` en
  `DragEnter` de GPUI. El receptor OLE propio pasa el identificador de
  `CF_HDROP` directamente a Windows. Se declara `windows-core`, ya presente
  en el bloqueo, para implementar la interfaz COM. Sin paquetes adicionales.
  Se conserva la selección al arrastrar un grupo y se resalta el archivo
  al iniciar un gesto individual. Se eliminó el estilo de puntero duplicado
  de la pestaña activa que interrumpía la ejecución en depuración.
- Tras la corrección pasaron formato, Clippy, compilación release y las 25
  pruebas ordinarias de interfaz. La prueba interactiva separada pasó en
  depuración y release. Invoca el receptor COM en una ventana GPUI, rechaza
  una oferta exclusiva de movimiento, entra y sale tres veces y comprueba
  una copia Unicode con Mayús y el original intacto.
- Tras el arreglo, dos intentos de `window_probe` se interrumpieron por
  oclusión. En la prueba corta falló la captura con `CreateDIBSection`.
  Repetir con la ventana visible antes de comparar la fluidez de esta versión.
- Formato y Clippy sin avisos en ambos proyectos. Interfaz con 25 pruebas
  correctas y compilación release. Se verificaron los cuatro bordes y las
  rutas originales de un archivo Unicode, otro de 1 GiB y una carpeta mediante
  `CF_HDROP`. Motor con 69 pruebas correctas y 8 omitidas. Pasaron los dos
  modos de `cargo bench --bench engine` y el ejemplo release sobre `src`.
- Pendiente la prueba interactiva con datos sintéticos en VS Code, ChatGPT, navegador
  y Explorador. Verificar originales tras soltar y cancelar con Esc, pestañas,
  doble panel, desplazamiento y apertura tras 750 ms. Antes de corregir el receptor, el ensayo general
  `window_probe` terminó en ambas versiones tras repetir las ejecuciones
  con ventanas superpuestas. Desplazamiento de 90,04 a 90,00 cambios
  visibles por segundo. Datos y límites en [benchmarks](benchmarks/README.md).

- Grafito (Graphite) es el tema inicial de GPUI y sustituye a Dark con
  la misma clave `dark`. Ctrl + K y Theme alternan los temas.
  Se reutilizan las filas virtualizadas, los iconos y las animaciones
  existentes para limitar el trabajo gráfico. Sin cambios en el motor.

- Rediseño completo de la barra lateral izquierda ([sidebar.rs](ui/src/sidebar.rs)
  y [view.rs](ui/src/view.rs)): árbol de carpetas expandible con carga
  asíncrona (`Engine::open`) y guías verticales de sangrado (capado a 16
  niveles y 250 subcarpetas por nodo), secciones plegables (`QUICK ACCESS`,
  `FAVORITES` con botón rápido de desanclar, `THIS PC` con unidades
  expandibles, espacio libre y barra de capacidad, y `RECENT` con hasta 6
  carpetas recientes), cabecera con localización de la carpeta activa en
  el árbol, plegado global y estrella de favorito, menú contextual nativo
  con clic derecho por nodo, clic central en nueva pestaña, destino de
  arrastre en cada nodo, ocultación (`Ctrl+B`), redimensionado por arrastre
  (`180–420 px`) y persistencia de ancho/visibilidad/secciones en `session.json`.

- Paridad funcional con Windows File Explorer implementada en motor y UI
  (Fases 0 a 7):
  - **Motor (`src/`)**: `NtQueryDirectoryFile` expone `modified`, `created`
    y `attributes` sin llamadas al sistema extra; `Engine::folder_view`
    reutiliza esos metadatos para ordenar (`Modified`, `Created`) y filtrar
    ocultos sin `symlink_metadata()` redundante. `platform::open_file`
    inicializa COM STA antes de `ShellExecuteW`.
  - **Teclado y edición (`ui/`)**: `TextInput` UTF-8 con cursor, selección
    y navegación por palabra; atajos `Home`, `End`, `PageUp`, `PageDown`,
    `Left`/`Right` en `Grid`, `Ctrl+Shift+Tab`, `Ctrl+1..9`, `Alt+D`,
    `Shift+F10`/`Menu`; `Supr` directo a Papelera (`Shift+Supr` mantiene
    confirmación); suma de bytes seleccionados y toggles de vista en la
    barra inferior.
  - **Vistas y columnas**: columnas `Date modified` y `Date created`,
    redimensionado arrastrando cabecera, `Grid` adaptable al ancho,
    agrupación virtualizada (`Group by`), presets de iconos y renombrado
    inline (`F2` en selección única).
  - **Shell y arrastre**: clic derecho en espacio vacío (`BackgroundMenu`),
    `Shift+clic derecho` (`CMF_EXTENDEDVERBS`), `IFileOperation::MoveItem`
    con semántica Windows (mover en mismo volumen, copiar en distinto,
    `Ctrl`/`Shift`), soltar en breadcrumbs y selección por rectángulo en
    espacio vacío inferior.
  - **Lateral, ventanas, búsqueda y sesión**: unidades con etiqueta de
    volumen, tipo y barra de espacio libre/usado; detección automática de
    USB en `tick()`; vista `This PC` y acceso/vaciado de Papelera; barra de
    comandos conmutable; multiventana (`Ctrl+Shift+W`) compartiendo
    `Arc<Engine>`; temas (`OLED Black` / `Graphite` / `Ivory`); búsqueda
    estructurada (`ext:`, `kind:`, `size:`, `modified:`, globs); vista
    previa de archivos ZIP y metadatos NTFS; persistencia de tema, barra de
    comandos y confirmación de Papelera en `session.json`.

- Añadidas cuatro animaciones cortas en `ui/` bajo `self.motion`: entrada
  de pestaña nueva (90 ms por ID único), línea activa de pestaña (80 ms),
  pulso dorado al soltar en carpeta o pestaña destino (140 ms) y fundido
  de 60 ms en el contorno de la fila enfocada con supresión automática si
  el intervalo entre selecciones baja de 80 ms. Pasaron `cargo fmt`,
  `clippy --all-targets -- -D warnings`, 19 pruebas de UI (incluida la
  regresión de supresión en repetición rápida) y `window_probe` en release
  ([window-motion.csv](benchmarks/2026-12-19/window-motion.csv)): reposo
  en 0,00 % GPU 3D y desplazamiento equivalente con/sin animaciones
  (11,121 vs 11,126 ms de mediana; 2,61 % vs 2,67 % GPU 3D).

- Menú contextual oscuro en IraFiles sin cambiar la configuración de
  Windows. Se verificó el cambio de fondo claro a oscuro en capturas del
  menú nativo en Windows 11, compilación 26300. El modo de alto contraste
  conserva el tema del sistema. Falta comprobarlo en una sesión que lo use.

- Corregido el cierre al hacer clic derecho. La traza reprodujo el acceso
  simultáneo a GPUI desde el temporizador durante TrackPopupMenu. Ahora
  el menú se abre al terminar el evento y pertenece a la ventana pulsada.
  Pasaron formato, Clippy, 18 pruebas de UI, compilación release y
  `window_probe` con `IRA_SMOKE_ONLY=1`. Se comprobó el menú abierto
  más de un segundo, su cancelación y la respuesta posterior con y sin
  vista previa. Queda probar extensiones de terceros del menú de Windows.

- Panel derecho de vista previa disponible con Espacio, Ctrl + K o el botón
  junto al filtro. El Markdown usa pulldown-cmark y el código usa syntect.
  Los informes conservan su vista completa. Pasaron formato, Clippy, las
  18 pruebas de UI y la compilación release. Se comprobó con capturas directas
  la navegación entre Markdown, PNG y Rust, el cierre con Esc y el ancho
  mínimo. La prueba general `window_probe` con `IRA_SMOKE_ONLY=1` pasó
  al repetirla tras fallos de captura por oclusión y creación del mapa de
  bits. Queda medir el desplazamiento con documentos de 64 KiB resaltados.

- Fase de sincronización, recuperación e índice en vivo. Ctrl + K ofrece
  **Live NTFS search with USN Journal**. El modo opcional lee el diario V2
  sin elevación y actualiza las ramas afectadas, incluidos enlaces duros.
  Mantiene un mapa de referencias en memoria y pasa a escaneo completo
  si pierde el cursor. Evita el coste de identificar cada entrada en la
  búsqueda estándar. La instantánea persistente sigue siendo estática.
- **Sync tree to other pane** crea directorios, incluidos los vacíos, y
  encola archivos ausentes. No sustituye conflictos, elimina diferencias
  ni sigue enlaces. Requiere dos árboles estables y separados.
- El medidor Rust de ventana usa una sesión aislada y archivos sintéticos.
  Consulta [método y resultados](benchmarks/README.md). El acceso a eventos
  DXGI fue denegado. Se miden cambios visibles y GPU 3D del proceso.
  Tras descartar una serie por cambio de carpeta, se repitieron 25 tandas
  con control de título. Desplazamiento con animaciones en RTX 4060,
  89,25 cambios visibles/s, p95 de 13,421 ms y GPU 3D mediana del 2,42 %.
  La barra puede tardar un ciclo de 450 ms en reflejar copias muy breves.

- Fase de integridad, búsqueda y productividad. F2 anticipa nombres y
  Ctrl + Z/Y conserva hasta 50 lotes por pila al cerrar con normalidad.
  Los movimientos al otro panel y renombrados comprueban volumen, ID y
  creación sobre el handle de escritura para detectar sustituciones.
  ZIP limita entradas y bytes. Se presupone un perfil local de confianza.
- La cola procesa un lote verificado cada vez para acotar la concurrencia.
  Muestra copia y verificación por separado. Tras error o caída se puede
  reintentar un lote activo desde los mismos paneles sin sobrescribir.
  Comprueba identidad y prefijo antes de reanudar el temporal. No recupera lotes
  en espera ni elimina temporales huérfanos. El registro contiene rutas.
- Ctrl + Mayús + F vigila cambios y pagina los resultados. El índice
  persistente es opcional, único y estático para no presentar datos antiguos
  como actuales. Ctrl + K ofrece análisis de tamaño, duplicados, comparación
  y copia de archivos directos ausentes. Sin dependencias nuevas.

- Interfaz GPUI con cabecera de 88 px en dos filas. Se retiró
  la barra redundante y se completó Ctrl + K con ordenación por nombre y
  tamaño y detalles de selección. Grafito usa una pestaña con acento lavanda y selección
  violeta. Marfil mantiene la selección verde y OLED Black el contorno blanco.
  Las animaciones
  de 100 ms siguen la preferencia de Windows. Ctrl + K y «animations»
  permite alternarlas en esta sesión. El indicador de espera se retrasa
  180 ms y la apertura por arrastre conserva sus 750 ms.
- La caché del lateral y la cabecera reduce el trabajo en la selección.
  Se retiró la animación de superficie completa en F2 y Espacio por su
  coste. Con 1.000 archivos, las medianas de despacho de teclas bajaron
  en los tres casos activos. El p95 de ciclos en reposo subió un 2,6 %.
  [Método, limitaciones y resultados](benchmarks/README.md).

- Fase de integración de la lista de funcionalidades de IRA Files en la
  [aplicación](ui/README.md). La paleta Ctrl + K reúne acciones de archivos,
  sesión, vistas y navegación. F6 activa el segundo panel. La selección
  se recupera por ruta tras una notificación para evitar aplicar la misma
  posición a un archivo distinto. La sesión se guarda en el perfil local.
- El Shell gestiona portapapeles, transferencias ordinarias, menú contextual
  y papelera. La copia verificada entre paneles se ofrece aparte porque
  solo preserva el flujo principal. ZIP usa un destino temporal y publica
  sin reemplazo. El historial de Ctrl + Z/Y cubre renombrados y movimientos entre paneles y puede
  recuperar los pasos completados de un lote parcial. No hay reversión
  general de acciones de Windows ni de borrados permanentes.
- La búsqueda recursiva crea un índice bajo demanda para el árbol elegido
  y muestra 200 resultados por página. Espacio alterna el panel derecho
  de solo lectura. Sigue la selección a los 120 ms y muestra Markdown,
  código resaltado o texto hasta 64 KiB, una imagen, la primera página
  PDF u ocho fotogramas de vídeo. Las vistas
  de carpeta se recuerdan durante la sesión. Las pestañas y los favoritos
  se restauran al arrancar sin ruta explícita.

- Las cuatro preferencias se cargan desde `~/.codex/AGENTS.md`. RTK OSS
  1.4.0 usa el hook global junto a Context Mode. Se retiró el duplicado
  de IraFiles. Se verificaron SHA-256, JSON, `rtk git status` y la reescritura
  de `git status` en un evento simulado. El inicio usa RTK directamente
  para consultar estado e historial. Ambos comandos pasaron. Queda validar
  la reescritura automática en una sesión nueva tras aceptar el hook si
  Codex lo solicita.

- Se incorporó [Ponytail](.agents/skills/ponytail/SKILL.md) al agente del
  repositorio para simplificar los cambios sin reducir la validación.
  Se comprobó la definición local y su licencia MIT (revisión `c018488`).
  Codex ya reconoce `$ponytail` en el catálogo del proyecto.
- Se configuró [Caveman](.agents/skills/caveman/SKILL.md) para respuestas
  breves en español. La revisión local `c5fea1e` difiere de la global,
  que se conserva intacta. Se verificaron la definición y las licencias.
  El inicio lee ambas habilidades por ruta local para evitar ambigüedades.
- Context Mode pasó las comprobaciones de MCP, proyecto, índice y hooks.
  Se recuperó el resumen al inicio y se aplicaron las instrucciones locales.

- `ui/build.ps1 -Watch` compila en debug y abre una copia temporal de la
  aplicación. Al cambiar una fuente o un manifiesto, recompila y sustituye
  la ventana solo si Cargo termina correctamente. Se verificaron dos
  arranques y el cierre de la primera ventana al detectar un archivo nuevo
  en `ui/src/`. El reinicio recupera la carpeta inicial del comando.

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

El 20 de diciembre pasaron el formato de la interfaz, Clippy con avisos
como errores, las 23 pruebas en release y la compilación de IraFiles y
`window_probe`. La prueba nueva comprueba el tema inicial y el contraste
del texto principal y del acento en los tres temas. Falta la prueba gráfica.

El 19 de diciembre pasaron 68 pruebas de motor, 15 de interfaz y cuatro
pruebas opcionales. Quedan cuatro ignoradas sin ejecutar. Pasaron formato,
Clippy con advertencias como errores en ambos paquetes, las dos variantes
rápidas de cargo bench, el ejemplo release y git diff --check. El pico de
p95 del escáner con 100 entradas no se reprodujo al repetir la medición.
Véanse [método y cifras](benchmarks/README.md).

- SMB 3.1.1 confirmado por el identificador de archivo remoto en localhost.
  Sincronización en ambos sentidos, archivo de 700.003 bytes, directorio
  vacío, conflicto intacto y segunda planificación sin copias pendientes.
- USN real en NTFS local. Se inyectaron un identificador de diario distinto
  y un cursor anterior al rango retenido. En ambos casos se reconstruyó
  el índice sin aviso de carpeta y coincidió con un escaneo nuevo.
- Tras terminar el proceso de copia se truncó el temporal a 131.071 y a
  cero bytes. El registro truncado detuvo la recuperación. Restaurado el
  registro válido, la copia continuó desde la longitud conservada y el
  destino coincidió byte a byte. No se provocó un apagón físico.

```powershell
cargo test --lib stale_journal -- --ignored
cargo test --test insights smb_loopback_sync -- --ignored --nocapture
cargo test --manifest-path ui/Cargo.toml recover_after
```


El 18 de diciembre pasaron formato, Clippy con advertencias como errores,
68 pruebas de motor y 14 de interfaz. De las seis ignoradas en la ejecución
ordinaria pasaron por separado las dos siguientes.

```powershell
cargo test --test ntfs incremental_tree -- --ignored
cargo test --test ntfs file_stamps -- --ignored
```

Pasaron las dos variantes rápidas de cargo bench, ejemplo release en src,
compilación release de UI y medidor. Una prueba termina el proceso hijo
tras 262.144 bytes, restaura el registro, continúa y verifica 500.000 bytes.
Otra detecta un prefijo alterado sin publicar. La prueba interactiva abrió
F6, F2, búsqueda USN y sincronización desde la paleta. Comprobó contenido
copiado, carpeta vacía y conservación de un destino ocupado.

Con la cabecera de 88 px pasaron formato, Clippy con advertencias como
errores, 15 pruebas de interfaz, compilación release y `window_probe`
con la posición nueva de Actions. Se revisaron capturas de lista, cuadrícula,
paleta y doble panel, incluido el ancho mínimo. Una comprobación de píxeles
detectó las 13 marcas blancas al seleccionar los 13 elementos de prueba.
Queda comprobar la línea de 1 px con escalas de Windows del 125 % y 150 %.

En la integración anterior pasaron formato y Clippy con advertencias como errores en
ambos paquetes. Motor con 62 pruebas superadas y 5 ignoradas. Interfaz con
9 pruebas superadas, incluidas copia nativa entre carpetas temporales,
ZIP con intento de salida, renombrado, selección, vigilancia, índice,
cancelación, PDF y AVI sintéticos. Se compiló la interfaz en debug y
release. Se enviaron teclas a una ventana oculta de release, se confirmó
el guardado de dos pestañas y se abrió otra vez la carpeta temporal sin
pasar ruta. Se ejecutaron ambos bancos engine y el ejemplo release sobre
src con 11 entradas, mediana 63,9 µs y p95 133,2 µs. Es una comprobación
funcional, sin comparación de rendimiento ni caracterización de unidad y caché.

En entregas anteriores pasaron formato, Clippy ordinario y con todas las características,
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

- Comparar Marfil y Grafito con `window_probe` en release en la misma máquina
  con la ventana descubierta. La medición de referencia con Marfil se
  interrumpió con `Test window covered`. No hay
  datos comparables de latencia, memoria, CPU, GPU ni desplazamiento.

La política de ejecución bloqueó la limpieza de la carpeta de medición
ira-motion-31d5fd0f2acf42768be7b78fe674155c en TEMP. Contiene datos sintéticos
y copias de prueba fuera del repositorio. Los dos CSV de referencia y la
captura final se conservaron en el proyecto.

Siguiente paso verificable. Repetir la prueba incremental durante cambios
simultáneos y medir el coste del mapa de referencias. Queda probar rotación
real del diario, pérdida de alimentación, varias instancias y desconexiones
SMB entre equipos. Solo estaba disponible C: y se denegó acceso a Hyper-V.
Usar una máquina virtual y un volumen desechables para las pruebas físicas. En UI
validar otras escalas, desbordamiento de pestañas, arrastre entre aplicaciones,
menús y papelera con datos sintéticos. No se validaron borrados personales.

La lectura privilegiada de volumen para MFT sigue pendiente. La lectura
del diario sin privilegios pasó en la unidad NTFS local.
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
altas, renombrados y enlaces duros con la enumeración MFT opcional.
Medir por separado SMB con desconexiones, caché fría y consultas equivalentes
a Windows Search. El equipo solo ofreció recursos SMB especiales. Se validó C$ en bucle local. La consulta
de Windows Search limitada al repositorio no devolvió resultados. Los tiempos
de Win32 no representan al Explorador completo.
