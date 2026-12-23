# Arquitectura de IraFiles

`Engine::open_progressive` usa un solo recorrido. Intenta entregar una vista ordenada al alcanzar 128 filas u 8 ms tras leer una entrada. Las siguientes requieren duplicar el tamaño y esperar 32 ms, hasta 65.536 filas. Solo se encola una vista provisional. El resultado final tiene prioridad. Error parcial, cancelación y carpeta vacía son estados distintos. Solo se cachean resultados completos. Las lecturas de la misma ruta se serializan y comprueban la caché al adquirir el turno.

En Windows se comparte una vigilancia por ruta con un puerto de finalización para disco local y otro para red. Cada suscriptor acumula hasta 512 nombres. Se consulta el estado de esos hijos y se reconstruye el listado en memoria. Renombrados, desbordamientos, datos ambiguos o errores requieren releer la carpeta. Si el proveedor deja de responder con éxito, se vuelve al mecanismo anterior.

Las instantáneas de búsqueda se separan por raíz. El nombre derivado no prueba identidad. La cabecera debe coincidir con la ruta nativa. El lector de bytes y el de disco aplican las mismas comprobaciones. Los comodines omiten las coincidencias anteriores antes de materializar la página.

Las copias verificadas usan el menor límite entre origen y destino. Se admite un archivo en medios desconocidos o rotatorios, dos en red y cuatro sin penalización de búsqueda. El manifiesto v2 identifica cada registro de reanudación por su posición original, incluso al omitir destinos ocupados. Los lotes antiguos siguen en serie.

IraFiles es una biblioteca de Rust para gestionar archivos en Windows. El
primer objetivo es explorar directorios locales en NTFS con poca latencia
y memoria acotada. La [aplicación de escritorio](ui/README.md) es un
consumidor separado de la biblioteca.

## Aplicación GPUI

`ui/` tiene su propio Cargo.toml y Cargo.lock. El motor y la consola no
dependen de GPUI. La aplicación usa GPUI 0.2.2 para dibujar la ventana y
una lista virtualizada. Usa windows-sys para resolver carpetas conocidas,
enumerar letras de unidad y abrir archivos mediante su asociación nativa.
En Windows, `ui/build.rs` recorta el relleno transparente de `ira-files.png`
(alfa > 8, centrado en cuadrado con ~3 % de margen), genera un `.ico`
(16 a 256 px) con `image` (`ico`) y lo incrusta con `embed-resource` como
`1 ICON` solo en el binario `irafiles-ui` (`windows_subsystem = "windows"`).
El recurso da icono al ejecutable y a la ventana del sistema (que GPUI carga
en `WNDCLASSW.hIcon`), sin dibujar el logo dentro de la interfaz.

La [integración con el Explorador](ui/README.md#windows-explorer-integration)
vive en `ui/windows-integration.ps1`. Registra verbos estáticos en
`HKCU\Software\Classes` para carpetas, unidades y fondo. La apertura predeterminada
modifica solo `Directory`, `Drive` y el comando de `Win+E`. El script guarda los
valores previos con su tipo y los restaura si la entrada sigue bajo su control.
Las rutas entre comillas llevan un sufijo `\.` para que la barra final de
una raíz no escape la comilla de cierre. IraFiles recibe la ruta con `args_os`.

Cada pestaña conserva un listado Arc, historial y selección por índices
de la vista filtrada. `Entry` y `ScanEntry` exponen `modified`, `created`
y `attributes` extraídos directamente de `NtQueryDirectoryFile` en Windows
sin llamadas adicionales. Engine::folder_view devuelve posiciones del listado,
mantiene grupos por tipo y añade orden por extensión, modificación y creación
reutilizando esos metadatos. El filtro local usa subcadenas con plegado ASCII.
Las vistas de lista, detalles y cuadrícula (con columnas adaptables al ancho)
virtualizan filas, incluida la agrupación `Group by`. La barra de comandos
clásica, los temas (`Black`, `Dark`, `Light`) y las múltiples ventanas
comparten un mismo `Arc<Engine>`. Cada aviso invalida la carpeta y el refresco vuelve
a localizar selecciones por ruta nativa. F5 permite la recarga manual y `tick()`
detecta altas/bajas de unidades vía `GetLogicalDrives()`.
Grafito (Graphite) usa la clave de sesión `dark` y es el valor por defecto
cuando no se reconoce una preferencia. Marfil conserva `light` y OLED Black
conserva `black`. La paleta de
GPUI se aplica a los elementos visibles. El fondo de selección pertenece a
la fila y solo se anima su borde. El motor no conoce los temas.

Las rutas UNC usan la cola remota. Una unidad mapeada puede usar la local.

GPUI reutiliza la composición del lateral y la cabecera mediante dos vistas
en caché. Los cambios de navegación, edición y configuración invalidan las
vistas afectadas. Seleccionar filas o abrir la vista previa conserva ambas.
La cabecera tiene dos filas de 44 px. La superior reúne navegación, pestañas
flotantes y acciones. La inferior integra ruta, filtro, vista previa y cambio
de vista. Por debajo de 696 px de ancho útil se compactan las pestañas,
la ruta y el menú. La caché y el
indicador de carga comparten esa altura. El lateral (`sidebar.rs`) mide
244 px por defecto (redimensionable entre 180 y 420 px y ocultable con
`Ctrl + B`), adapta sus colores al tema activo y mantiene un árbol de
carpetas asíncrono sobre `Engine::open` (máximo 16 niveles y 250
subcarpetas por nodo) con secciones plegables (`QUICK ACCESS`, `FAVORITES`,
`THIS PC`, `RECENT`), menú contextual nativo por nodo y caché GPUI en
`Navigation::Rail`. La línea
inferior de la pestaña activa en OLED Black y el contorno de las filas y celdas
seleccionadas se superponen sin alterar sus dimensiones. Los indicadores
de espera y arrastre aprovechan los fotogramas de las operaciones activas.
Con animaciones activas (`self.motion`), las pestañas nuevas entran en
90 ms por identificador único, la línea activa de pestaña aparece en 80 ms,
soltar archivos muestra un pulso dorado de 140 ms sobre la carpeta o
pestaña destino, y el contorno de la fila enfocada entra en 60 ms solo
cuando el intervalo entre selecciones supera 80 ms (en repetición de
teclado se omite). El desplazamiento y la selección múltiple no animan
filas y la selección sigue sin invalidar las cachés de lateral y cabecera.

La búsqueda recursiva usa Engine::track y update cada 450 ms mientras
está abierta. Un cambio vuelve a escanear el árbol y reinicia la consulta.
Si falla la vigilancia, intenta una instantánea temporal sin vigilancia.
Engine::search_page omite coincidencias antes de construir rutas. Pide 201
para mostrar 200 y decidir si hay otra página. Avanzar vuelve a recorrer
las coincidencias previas. La paleta permite reconstruir y abrir un índice
dedicado en el perfil local. La carga comprueba raíz y formato. Los índices
guardados pueden estar obsoletos y no se usan para autorizar escrituras.

El panel derecho sigue la selección de la pestaña activa tras 120 ms de
estabilidad. Espera al trabajo anterior y descarta resultados obsoletos.
La lectura de hasta 64 KiB y el formato se ejecutan fuera del hilo de GPUI.
`pulldown-cmark` aporta el análisis de Markdown y `syntect` los colores
por lenguaje, también en bloques delimitados. GPUI dibuja texto y estilos
nativos sin navegador. Los informes mantienen su vista completa.

Las miniaturas usan Engine::thumbnail. La vista
previa decodifica PDF y vídeo en hilos WinRT. La interfaz usa windows para
COM y WinRT, image para los fotogramas de GPUI, zip para archivos comprimidos,
regex para plantillas, serde_json y tempfile para persistir rutas UTF-16
mediante sustitución de un archivo temporal.

La activación explícita de archivos regulares usa ShellExecuteW en un hilo
propio con COM STA (`COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE`).
Menús (incluyendo menú de fondo en espacio vacío y `CMF_EXTENDEDVERBS` con
`Shift+clic derecho`), portapapeles, arrastre externo (`DROPEFFECT_COPY`),
papelera y copias/movimientos ordinarios dependen del Shell. Las operaciones
IFileOperation usan su propio apartamento OLE; soltar archivos mueve en el
mismo volumen y copia entre volúmenes distintos (`Ctrl` copia, `Shift` mueve).
Al salir del área cliente con archivos, GPUI cancela el gesto interno y
cede la captura al Shell. El hilo de interfaz ejecuta `SHDoDragDrop` tras
liberar los préstamos de GPUI. El `IDataObject` representa las rutas fijadas
al iniciar el gesto, sin copias temporales ni sondeo. Esc cancela en GPUI
o en el bucle de Windows. El efecto de copia no restringe los permisos
del receptor sobre las rutas.

Cada ventana registra un `IDropTarget` propio en el hilo OLE. GPUI 0.2.2
desreferencia el identificador de `CF_HDROP` como si apuntara a otro
identificador. Con memoria fija eso interpreta la cabecera como dirección.
IraFiles consulta el formato al entrar y solo lee las rutas al soltar.
Entrega el identificador directamente a `DragQueryFileW` y libera el medio
con `ReleaseStgMedium`. Un movimiento local síncrono permite que GPUI
determine el destino visible sin simular clics. Solo el primer destino
consume las rutas. Si el origen solo admite copia, Mayús no fuerza movimiento.

El clic derecho obtiene el HWND de la ventana con `raw-window-handle`.
El primer menú usa `CreatePopupMenu` y acciones locales. En paralelo, un
hilo STA prepara `IContextMenu` para esa petición. El hilo conserva la
interfaz COM, el menú y sus extensiones hasta recibir el identificador de
la acción o la cancelación. La interfaz gráfica solo toma prestado el
`HMENU` durante `TrackPopupMenu`. El canal asíncrono despierta GPUI sin
sondeo. Se limita la cola a una petición además de la activa. Si se llena
o falla la creación del hilo, se conserva la apertura directa del Shell.
No se reutilizan menús entre clics. Al terminar el menú rápido y antes
de mostrar el completo se comprueban la carpeta y, para las filas, el
índice seleccionado y las rutas. Si cambian, se descarta la acción.
El menú se abre en el hilo de interfaz
tras liberar el acceso exclusivo de GPUI. Así el bucle de mensajes de
TrackPopupMenu puede atender el temporizador de actualización de 450 ms.
Al iniciar, la interfaz solicita el tema oscuro para los menús de este
proceso. La función no documentada SetPreferredAppMode se resuelve en
UxTheme del sistema por el ordinal 135 solo desde la compilación 18362
de Windows 10 y en Windows 11. Se conserva el tema de Windows si la
función falta, no se puede comprobar la versión o se usa alto contraste.
Los diálogos y las garantías de Windows pueden variar por volumen.
La cola usa operations::copy_resumable. Cada pasada informa
de bytes y permite cancelar. La cola procesa un lote a la vez. Antes de
copiar guarda un manifiesto de rutas UTF-16 en el perfil local. Al reintentar
exige los mismos paneles y valida componentes nativos bajo ambas raíces.
Un registro auxiliar identifica el archivo en curso y su temporal.
Se comprueba el prefijo y se continúa desde el último byte conservado.
Los archivos ya presentes se omiten sin verificarlos. No hay recuperación
automática ni limpieza automática de temporales tras una caída.

Los lotes de renombrado y movimiento entre paneles conservan inversas.
Se comprueban volumen, ID de 128 bits y fecha de creación en el mismo
handle que ejecuta el movimiento sin reemplazo. Un sistema de archivos
sin FileIdInfo utilizable puede rechazar el lote. La identidad no prueba
que el contenido sea idéntico. Son operaciones parciales en directorios
de confianza. Al cerrar se guardan las últimas 50 acciones de cada pila,
pestañas y favoritos. La sesión local se presupone de confianza.

ZIP prepara un destino temporal y limita la extracción a 100.000 entradas
y 16 GiB en total. Verifica los bytes extraídos por archivo. El límite
de entradas se comprueba después de leer el directorio central.

El módulo insights agrupa tamaños lógicos por ruta y detecta duplicados
por tamaño, CRC32 y comparación exacta del flujo principal. Puede contar
enlaces duros varias veces. La comparación entre paneles se limita al nivel
actual. La sincronización recursiva unidireccional crea directorios
ausentes, omite enlaces y pasa los archivos nuevos a la cola verificada.
Requiere ancestros de confianza y rutas estables. Preparar directorios y
copiar archivos son fases independientes, sin reversión del árbol.

Consulta el [plan de desarrollo](ROADMAP.md) para ver el orden de trabajo y
las [instrucciones del repositorio](AGENTS.md) para validar cambios.

## Punto de partida

En la revisión `edd819e`, [list](src/lib.rs) lee un nivel con
`std::fs::read_dir`, consulta los metadatos de cada entrada y devuelve
`io::Result<Vec<Entry>>`. Cada entrada contiene la ruta construida a partir
de la carpeta recibida, el tipo y el tamaño en bytes si es un archivo regular.
El orden es directorios, archivos, enlaces y otros, con desempate por ruta.
El primer error interrumpe el listado.

La [consola](src/main.rs) imprime el resultado completo. El
[benchmark](examples/bench.rs) mide esa misma operación sin imprimir las
entradas. Con `list` el consumidor espera a que termine la ordenación.

## Diseño del escáner V1

Mantendremos una biblioteca modular en un único paquete de Cargo. Los nombres
del diagrama representan responsabilidades previstas. Cada módulo se creará
cuando tenga una implementación y pruebas.

```text
Consumidor de la biblioteca
  ├─ list(root) → recoge, ordena y construye rutas
  └─ scan(root, detail) → entrega entradas bajo demanda
          ↑
     Enumerador de directorios
          ├─ std::fs (lector compatible)
          └─ scan/nt.rs (predeterminado en Windows)
```

`list` consume `scan` con `Detail::Sizes`, conserva el primer error de E/S
original y ordena por tipo y nombre nativo. Como todas las entradas son
hijas directas de la misma raíz, comparar nombres conserva el orden por
ruta. Esta equivalencia no se presupone para recorridos recursivos.
Durante la lectura mantiene los directorios en un vector temporal para
aprovechar las secuencias ya ordenadas. Ordena ambos grupos, los combina
con los directorios al principio y libera el vector auxiliar antes de
sustituir cada nombre por la ruta completa en el vector de salida.
Para construir cada ruta, `child_path` reserva espacio para la raíz, el
separador y el nombre, conservando las reglas nativas de `PathBuf::push`.

[`scan(&Path, Detail)`](src/scan.rs) abre un iterador síncrono de un nivel.
Cada `ScanEntry` conserva su nombre y toma prestada la raíz del llamador.
Puede sobrevivir al iterador y construir su ruta con `path()` mientras
la raíz siga disponible. `Detail::Basic` omite los tamaños.
`scan_filtered` acepta un predicado sobre `&OsStr` y `Kind`.
Permite procesar las primeras entradas sin crear un vector del directorio
completo. El consumidor decide cuándo pedir más datos y puede agruparlos
en lotes. La ordenación global seguirá requiriendo reunir las entradas.

| Decisión | Comportamiento |
|---|---|
| Orden | El recorrido progresivo respeta el orden recibido del sistema. Solo el listado completo garantiza ordenación. |
| Detalle | El modo básico pide nombre y tipo. El modo con tamaños añade bytes para archivos regulares. Un archivo vacío tiene tamaño cero. |
| Filtros | Aplicar los predicados de nombre y tipo antes de pedir datos opcionales cuando sea posible. |
| Errores | La apertura devuelve `io::Error`. Cada elemento puede devolver `ScanError` con el error original y la ruta si se conoce. El consumidor decide si continúa. |
| Cancelación | Al soltar el iterador se liberan los recursos y cesan las nuevas solicitudes. Una lectura bloqueada puede tardar en volver. |
| Cambios concurrentes | El recorrido refleja lo observado durante la lectura. No garantiza una instantánea coherente si cambia la carpeta. |

Una carpeta vacía produce un recorrido válido sin elementos. Un fallo de
acceso debe poder distinguirse de ese resultado. Si se añade recursión,
se omitirán por defecto los descensos por enlaces y puntos de reanálisis.

## Modelo de memoria

La [comparación de la fase 0.2](MEMORY.md) respalda la raíz compartida
para el escáner V1. El listado completo reutiliza el vector de nombres
para evitar retener dos colecciones.

Para recorrer una carpeta, conservar la raíz una vez y entregar nombres
nativos mediante `OsString`. Construir un `PathBuf` completo solo cuando el
consumidor lo necesite. Evitar conversiones de texto con pérdida fuera de
la salida de consola.

Para el futuro índice, comparar rutas completas con registros que guarden
un identificador de padre y una referencia a un bloque de nombres. Separar
la identidad del archivo de sus nombres para representar enlaces duros.
Antes de elegir una representación, medir el coste de reconstruir rutas,
renombrar un directorio y liberar registros.

El presupuesto por entrada incluirá registros, nombres, capacidad reservada
y estructuras auxiliares. Registrar por separado el pico de memoria durante
la construcción y el consumo estable del índice. El tamaño de una estructura
Rust por sí solo deja fuera las asignaciones en el montón.

## Índice, consultas y monitorización

`Index::build` recorre una raíz absoluta o de volumen de forma iterativa.
Rechaza la raíz si es un enlace y trata los puntos de reanálisis como hojas.
Cada nombre, incluidos los enlaces duros, conserva su padre por posición,
tipo, tamaño y modificación. Los registros y la tabla de orden usan índices
de 32 bits. Los nombres se guardan juntos en su codificación nativa, con
límites comprobados. Se reserva u32::MAX para la raíz. El modo estricto
falla ante errores. `Index::accessible` conserva los fallos al abrir
subárboles en `skipped()`. No hay garantía de instantánea ni aislamiento
frente a sustituciones concurrentes de directorios.

`Index::search` entrega resultados progresivos. El nombre exacto usa
búsqueda binaria. Los demás filtros se combinan con AND, respetan
mayúsculas y admiten límites inclusivos de tamaño y modificación.
`cargo run --release -- --find src index.rs` reconstruye el índice y busca
el nombre exacto. Los resultados parciales producen una salida de error.

`Monitor::poll` compara instantáneas completas y reemplaza la anterior.
El consumidor decide la frecuencia. Un fallo o `invalidate()` oculta la
vista hasta reconstruirla. El sondeo puede perder cambios transitorios
o de contenido sin variación de metadatos. Requiere dos vistas durante
la actualización y evita depender de permisos de lectura del diario.

## Persistencia y ejecución en Windows

`Index::save` requiere una ruta de caché exclusiva, de confianza y fuera
del árbol. Rechaza vistas parciales. Usa un temporal en el mismo directorio
con `tempfile`, sincroniza el archivo y lo publica. Un destino con cabecera
IRAFIDX1 se considera reemplazable. El formato admite hasta 1 GiB, guarda
UTF-8 o unidades UTF-16 y protege el contenido con CRC32 mediante
`crc32fast`. Se mantiene el formato IRAFIDX1. En escritura y lectura se
procesan bloques de 64 KiB con CRC acumulado. Los campos que cruzan el
límite conservan sus bytes pendientes. Un nombre grande puede ampliar el
búfer. `Index::load` valida la raíz, los nombres, los padres y el orden.
Solo publica después de verificar longitud y CRC. El CRC no autentica
datos. Nunca usar la caché como autorización. Las tareas comprueban
cancelación por bloque de escritura, antes de publicar y cada 1.024
elementos durante la carga. Una cancelación no borra el índice previo.
`Engine::index` puede abrir una vista antigua. Solicitar refresh para
reconstruirla. Si falla la publicación se devuelve el error.

`Engine` inicia hilos al primer uso. Hay dos para navegación local, dos
para red y uno por cola de indexación local, búsqueda y escritura local.
Las miniaturas tienen dos hilos locales y uno remoto. Cada cola admite
16 trabajos en espera y devuelve WouldBlock al llenarse. Las rutas UNC
usan red. Indicar `Location::Remote` para unidades mapeadas y rutas que
puedan atravesar enlaces remotos. `Task::poll` evita esperar. Cancelar o
agotar el plazo no interrumpe una llamada bloqueada ni revierte una
publicación. Verificar el disco antes de reintentar escrituras.

`first` devuelve un prefijo sin ordenar. `open` ordena todo y comparte
una vista inmutable por ruta absoluta. `cached` puede fallar si el bloqueo
está ocupado. La caché LRU retiene hasta 64 vistas con caducidad y límite
de bytes. `actions` devuelve candidatos según el tipo sin cargar extensiones.
`execute` invalida la caché tras escribir. Las vistas retenidas por los
consumidores se actualizan explícitamente. `thumbnail` usa las interfaces
COM y GDI tipadas de `windows` y los [proveedores instalados](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellitemimagefactory-getimage).
Almacena BGRA por ruta, modificación, longitud y lado solicitado (16–1024).
Los proveedores pueden fallar o bloquear sus propios hilos.

`search` acepta filtros prestados, los copia y limita las rutas devueltas.
`Index::search` busca subcadenas en bytes nativos. En x86-64, si hay
hasta 16 posiciones de inicio, SSE2 contrasta el primer y último byte
en paralelo. Se limita la máscara al nombre actual y se comprueba el
interior de cada candidato. El resto de los casos usa `memchr`, incluido
el final de la zona de nombres si no caben las dos lecturas completas.
`search_glob` admite * y ? con plegado opcional de mayúsculas ASCII.
Dos búsquedas binarias acotan el prefijo literal hasta el primer comodín
o letra susceptible de plegado. Los patrones simples delegan en igualdad,
sufijo o búsqueda de subcadena. El resto se evalúa dentro del intervalo.
`Engine::search_glob` copia los argumentos y limita los resultados como
`Engine::search`. Si se observa una cancelación, ambas devuelven
Interrupted en vez de publicar coincidencias parciales.
`watch` y `poll_changes` permiten reagrupar avisos y descartar vistas.
`track` arma el aviso antes de recorrer el árbol. Llamar a `update`
periódicamente para reconstruirlo en segundo plano si hubo cambios.
Si falla, reiniciar el seguimiento. Ante eventos perdidos usar el sondeo.

### Actualización por ramas

`Engine::track_partitioned` se activa explícitamente en árboles locales
estables sin enlaces duros entre ramas. Conserva el aviso recursivo general
y añade un aviso de cambios de directorio en la raíz y otro recursivo por
subcarpeta directa. Admite de 2 a 64 subcarpetas y hasta 4.096 entradas
directas. En red, fuera de estos límites o si falla el registro adicional,
usa el recorrido completo. `watched_branches()` indica la cobertura.

`update` relee la raíz y las ramas con avisos. Los descendientes de cada
rama forman un tramo contiguo en el recorrido en profundidad. El motor copia
los tramos intactos, reajusta padres y posiciones y mezcla su orden anterior
con los registros recién ordenados. El desempate por posición se conserva
al visitar las ramas en orden de nombre. Solo se reutilizan índices creados
por el escáner de la sesión. En carpetas visitadas se reutiliza la fecha de
la consulta directa porque el listado del padre puede devolver una anterior.

Los cambios de directorios en la raíz obligan a rearmar los avisos y releer
todo. También se relee todo si cambian todas las ramas o no se puede atribuir
una señal. Los avisos pueden perderse. Usar `reconcile` periódicamente y
ante dudas para armar otro seguimiento y recorrer el árbol completo, incluso
sin señal. El consumidor conserva la vista anterior hasta recibir la nueva.
La reutilización evita E/S en ramas intactas, pero sigue copiando en memoria
una cantidad de datos proporcional al tamaño del índice.

`ntfs::Volume` expone páginas opcionales de [MFT](https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_enum_usn_data)
y del [diario USN](https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_read_usn_journal).
Solo lee registros V2. Un salto de diario exige reconstruir. Las referencias
no representan todas las rutas de enlaces duros ni acreditan permisos.
Por ello el índice normal sigue recorriendo directorios.

Engine::track_usn abre la raíz de la unidad sin acceso de lectura de datos
y usa FSCTL_READ_UNPRIVILEGED_USN_JOURNAL. Admite nombres omitidos en este
modo. Lee el cursor antes del escaneo y mantiene conjuntos de referencias
por rama, incluyendo enlaces duros. Obtiene tamaños por identificador para
evitar metadatos de directorio antiguos. El cursor vive solo en memoria
junto al volumen abierto. Cada actualización comprueba el diario y la
notificación del árbol. Las referencias de archivo y padre invalidan las
ramas correspondientes. El índice vuelve a enumerar la raíz y las ramas
afectadas. Una señal sin registros relevantes fuerza un escaneo completo.
Ante saltos, error de formato o más de 64 páginas pendientes se reconstruye
y abandona la vía USN. La identificación inicial abre cada entrada y el
refresco aún recorre filas en memoria. No modifica la instantánea guardada.

`ntfs::file_stamp` consulta la referencia y el último USN de un archivo
o directorio mediante [FSCTL_READ_FILE_USN_DATA](https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_read_file_usn_data).
Abre el objeto con permiso de lectura de atributos y evita seguir el último
punto de reanálisis. La referencia se comparte entre enlaces duros del
mismo volumen. No demuestra que una ruta concreta siga existiendo ni
sustituye el seguimiento del árbol.

## Operaciones de Windows

La biblioteca expone `operations` en Windows. Usa `windows-sys` para operar
por identificador, sin sustituir el destino. Requiere directorios padre
de confianza y estables. Rechaza puntos de reanálisis finales y nombres
de flujos alternativos. No hay escrituras desde la interfaz de consola.

- `copy_verified` copia el flujo principal de un archivo regular a un
  temporal exclusivo junto al destino. Sincroniza, relee y compara bytes
  antes de publicar. La copia y la verificación deben recorrer el número
  de bytes esperado. Una reserva se divide en dos bloques del tamaño del
  archivo, entre 1 byte y 256 KiB por bloque. Esto permite comprobar el fin
  de archivo incluso si inicialmente estaba vacío. No conserva ACL, fechas
  ni flujos alternativos.
  La cancelación cooperativa y los fallos limpian el temporal. Un cierre
  abrupto del proceso puede dejar un archivo `.irafiles-*.tmp` que requiere
  inspección. Si el callback de cancelación provoca un pánico con
  desenrollado de pila, el guardián intenta limpiar solo su identificador.
  Se excluye el propio nombre de destino al elegir el temporal.
- `copy_resumable` guarda la identidad de origen y temporal antes de copiar
  y conserva el temporal tras fallo de E/S. En el reintento abre el temporal
  sin compartir ni seguir enlaces, exige una sola referencia, valida la
  identidad y compara el prefijo antes de escribir. No garantiza persistencia
  del último bloque tras pérdida de alimentación. La cancelación elimina
  el temporal activo. La verificación final cubre todo el archivo.
- `move_entry` y `rename` operan en el mismo volumen. Para poder recuperar
  una entrada, moverla a una carpeta propia y restaurarla con otro movimiento.
- `delete` es permanente para archivos y carpetas vacías. Nunca es recursivo.
  Se debe invalidar el monitor tras una modificación.

## Límites entre componentes

| Componente | Responsabilidad |
|---|---|
| Plataforma | Aislar llamadas de Windows y recursos nativos. Mantener el recorrido estándar utilizable sin elevación. |
| Índice y almacenamiento | Construir una vista reconstruible por volumen. Versionar el formato si se persiste. |
| Búsqueda | Consultar el índice y entregar resultados progresivos. Indicar si la cobertura es parcial. |
| Monitorización y caché | Invalidar entradas modificadas. Si se pierden eventos, marcar la zona afectada y volver a recorrerla. |
| Operaciones | Validar el estado actual en disco antes de escribir. Informar de conflictos, cancelación y resultados parciales. |

La navegación directa seguirá disponible mientras se construye el índice.
Evaluaremos la enumeración nativa para directorios, la MFT para indexación
masiva y el USN Journal para cambios incrementales por separado. Su adopción
dependerá de la cobertura, los permisos y las mediciones de cada caso.

## Enumeración NT en Windows

`scan`, `scan_filtered` y `list` conservan sus firmas y usan `Backend::Auto`.
Las variantes `scan_with`, `scan_filtered_with` y `list_with` permiten
forzar `Standard` o, en Windows, `Native`. En modo automático, si no se
puede abrir el directorio o completar la consulta inicial por NT, se
intenta el lector estándar. Nunca se reinicia una enumeración parcial.
El índice recursivo sigue usando `std::fs` para sus metadatos de modificación.
`scan_until` admite un filtro y una función de cancelación. Antes de cada
entrada, incluso las descartadas, comprueba la cancelación. Al activarse
libera el lector, entrega `Interrupted` una vez y termina. Una llamada al
sistema ya en curso puede tardar en completarse.

El módulo [NT](src/scan/nt.rs) usa los enlaces WDK de `windows-sys`.
Abre un identificador síncrono y lee 4 KiB al abrir. Si se ocupó al menos
el 75 % del búfer, reserva 32 KiB para la próxima consulta. Con menos
ocupación vuelve a consultar con 4 KiB. Solo la respuesta de NT indica
fin de directorio. Al soltar el iterador se liberan el archivo y el
búfer. No hay lectura en segundo plano. Los registros ya incluyen tamaños.
Se validan los límites, longitudes y desplazamientos antes de convertir
UTF-16 a nombres nativos. Se omiten los componentes punto y punto doble.
Una lectura de lote fallida entrega un error y termina el recorrido.

Como el registro no incluye la etiqueta de reanálisis, se consulta
`symlink_metadata` solo para esas entradas. Un error conserva la ruta
y permite continuar con las demás. No se sigue el destino del enlace.

## Criterio para optimizar

Primero comprobar que ambas implementaciones entregan los mismos datos
para el mismo contrato. Después comparar mediana, p95 y memoria con las
[cargas reproducibles](benchmarks/README.md). Una lectura
parcial sin ordenar y un listado completo son métricas distintas. Documentar
qué mejora, qué empeora y en qué entorno antes de cambiar la opción predeterminada.

El banco de pruebas, el análisis estadístico y el comparador se compilan
como herramientas Rust independientes del motor. El historial local agrupa
los resultados por revisión de Git. Las referencias versionadas se mantienen
separadas para que una ejecución lenta no cambie el punto de comparación.
