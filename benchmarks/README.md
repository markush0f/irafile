# Referencia de rendimiento de IraFiles

## Copia verificada · 23 de diciembre de 2026

```powershell
cargo test --release --manifest-path ui/Cargo.toml verified_copy_throughput -- --ignored --nocapture
```

[Serie local](2026-12-23/verified-copy.csv) con origen y destino en el mismo SSD NVMe NTFS, caché caliente, 32 archivos de 256 KiB y destinos temporales nuevos. Una vuelta de calentamiento y 12 con orden rotatorio. Se mide el lote desde la lectura del manifiesto hasta su retirada, incluidos registros de reanudación, copia, verificación y publicación. Se excluyen la preparación y la limpieza del directorio. El p95 es el máximo de las 12 muestras.

| Trabajadores | Mediana en ms | p95 en ms |
|---:|---:|---:|
| 1 | 198,23 | 232,48 |
| 2 | 133,78 | 171,39 |
| 4 | 132,98 | 157,75 |
| 8 | 166,02 | 177,88 |

Se mantiene el límite de cuatro en SSD. La diferencia de mediana con dos es inferior al 1 %. Quedan por medir archivos grandes, medios rotatorios y SMB.

## Navegación y listado de IraFiles · 23 de diciembre de 2026

Windows, NTFS local en SSD NVMe, release, datos sintéticos, caché del sistema caliente sin purga. Carga externa sin controlar. IraFiles anterior procede de `edeaca3`. El piloto, el arranque y el servicio usaron versiones intermedias del listado compacto. La navegación se repitió tras integrar la vigilancia y la carga asíncrona de unidades.

| Mediana / p95 en ms | IraFiles anterior | IraFiles compacto |
|---|---:|---:|
| [Abrir ventana](2026-12-23/startup.csv) | 396,87 / 452,70 | 395,40 / 413,22 |
| [Navegar desde la carpeta superior](2026-12-23/navigation.csv) | 61,70 / 78,31 | 27,95 / 28,75 |
| [Servicio anterior](2026-12-23/service-before.csv) | 54,12 / 63,04 | — |
| [Servicio compacto](2026-12-23/service-after.csv) | — | 47,51 / 52,85 |

Desde la raíz, usar ejecutables de confianza y un escritorio interactivo. Las ventanas se abren y cierran automáticamente. El orden de rutas fija los identificadores 0 y 1.

```powershell
cargo run --release --example compare -- $carpeta
cargo run --release --example window -- 100000 $anterior $actual
cargo run --release --example window -- 100000 --navigate $anterior $actual
```

El servicio mide 31 rondas tras el calentamiento sobre 100.000 entradas sintéticas, con un 10 % de directorios. Cada muestra es la mediana de nueve aperturas sin caché del motor. El ejemplo lee una carpeta existente de ese tamaño. Se excluye la impresión.

La ventana usa 100.000 archivos vacíos, perfiles temporales por programa y rotación de orden. Se excluye la ronda 0. Con siete muestras el p95 es el máximo. `window_us` empieza al lanzar el proceso. En navegación se envían Esc, flecha abajo y Enter a la ventana hija. `visible_strip_us` mide desde Enter hasta la primera captura de una franja de 160 píxeles de alto que coincide con la última de 1,1 s. Se usa PrintWindow con pausas de 6 ms. Se comprueba que aumente el detalle visual. Puede haber coincidencias transitorias. No demuestra que todas las filas estén disponibles o que la selección esté habilitada. Durante el arranque pueden aparecer diálogos, por eso solo se compara la aparición de la ventana.

CPU y memoria corresponden al proceso hijo al final del muestreo. En navegación las medianas de memoria residente fueron 83,34 y 74,07 MB respectivamente. La CPU de IraFiles subió de 656 a 672 ms de mediana para el proceso entero. Ver también el [piloto](2026-12-23/navigation-pilot.csv). Faltan caché fría, SMB y otros equipos.

## Lectura NT ampliada · 23 de diciembre de 2026

El banco `cargo bench --bench engine -- --interactive --full` compara `load` con `load_mapped` en Windows. Ambos validan y reconstruyen el índice. El segundo mapea una copia privada de prueba sin permitir escrituras concurrentes. En 10.000 entradas, mediana/p95 de 0,762/0,982 ms y 0,785/0,982 ms respectivamente. Ver [serie](2026-12-23/interactive.csv).

`cargo bench --bench engine -- --batches --full` compara también 128 y
256 KiB fijos, FileFullDirectoryInformation con 4 y 64 KiB, y conversión
de registros en 1, 2 y 4 hilos con 4 y 64 KiB. Las colas acotadas conservan
el orden de lectura. Se validan nombres, tipos y tamaños en datos sintéticos.

En [la primera serie](2026-12-23/nt.csv), SSD NVMe, NTFS local, release,
caché caliente, 31 rondas, el recorrido de 100.000 entradas con tamaño
tardó 28,91 / 34,71 ms de mediana / p95 en producción. Los cuatro hilos
dieron 34,09 / 49,24 ms, los 128 KiB dieron 44,20 / 59,76 ms y los
256 KiB dieron 42,38 / 53,68 ms. La comparación incluye el coste de crear
hilos y cambiar de búfer. La primera serie midió siete variantes del listado
ordenado. El comando actual mide las diecisiete. Quedan fuera los enlaces,
SMB y la caché fría.

## Clic derecho · 21 de diciembre de 2026

Desde `ui`, en PowerShell de desarrollo x64 con escritorio interactivo,
compilar el binario y la sonda juntos. La sonda crea una sesión aislada.

```powershell
cargo build --release --locked --bin irafiles-ui --example window_probe
$out = Join-Path $env:TEMP ("ira-menu-" + [guid]::NewGuid())
$env:IRA_MENU_PROBE = "1"
try { .\target\release\examples\window_probe.exe $out }
finally { Remove-Item Env:IRA_MENU_PROBE }
```

SSD NTFS, 1000 archivos sintéticos, un segundo de espera inicial y caché
del sistema sin controlar. Mismo punto del listado en cada apertura.
Desde el envío de `WM_RBUTTONDOWN` hasta observar `GUI_POPUPMENUMODE`
con la ventana de prueba como propietaria. Se solicita una pausa de 1 ms
entre consultas y de 150 ms tras cancelar. Se separa la primera apertura
de las 20 siguientes. Mediana de los dos valores centrales y p95 por rango
más próximo. Los CSV guardan microsegundos.

| Versión | Primera (ms) | Mediana (ms) | p95 (ms) |
|---|---:|---:|---:|
| [Shell completo](2026-12-21/menu-before.csv) | 740,565 | 82,063 | 87,705 |
| [Menú rápido inicial](2026-12-21/menu-first-run.csv) | 6,466 | 3,564 | 4,295 |
| [Menú rápido sin preparación](2026-12-21/menu-after.csv) | 10,778 | 3,482 | 5,071 |
| [Menú rápido con preparación](2026-12-21/menu-concurrent.csv) | 7,688 | 3,802 | 5,377 |

El menú rápido ofrece menos acciones en el primer nivel. La comparación
mide la espera del clic derecho habitual. No mide la presentación del
primer píxel, la ejecución de comandos ni la apertura de **More options...**.
Tras las muestras, la versión final también prueba la cancelación tras
1100 ms con y sin vista previa.

### Preparación de More options

En `ui`, ejecutar por separado los dos modos sobre el mismo binario.

```powershell
$env:IRA_MENU_IMMEDIATE = "1"
try { cargo test --release menu_preparation_latency -- --ignored --nocapture }
finally { Remove-Item Env:IRA_MENU_IMMEDIATE }
cargo test --release menu_preparation_latency -- --ignored --nocapture
cargo test --release prepared_menu_opens_and_cancels_on_owner_thread -- --ignored
```

`IRA_MENU_CSV` admite una ruta nueva por ejecución. Se usa una carpeta
temporal con 1000 archivos de texto en SSD NTFS, caché sin controlar y
150 ms de pausa entre muestras. La prueba pide el menú de un archivo al
mismo hilo STA y mide cuánto tarda en recibir el identificador del menú
tras esperar 0 o 300 ms. La primera llamada de cada proceso se separa
de las otras 20. Ambos modos cargaron el menú de 31 entradas.

| Adelanto | Primera espera | Mediana | p95 |
|---|---:|---:|---:|
| [0 ms](2026-12-21/shell-immediate.csv) | 713,830 ms | 99,876 ms | 114,166 ms |
| [300 ms](2026-12-21/shell-prefetch.csv) | 244,741 ms | 0,003 ms | 0,003 ms |

Con el menú ya preparado se mide principalmente la recepción del mensaje.
Son dos escenarios del mismo binario. El coste total de cargar extensiones
sigue existiendo incluso si se cancela la espera. La prueba de ventana
verifica por separado apertura y cancelación de un menú preparado. La
automatización de los dos clics perdió el foco y no dio una serie válida
del tiempo hasta ver el segundo menú.

## Arrastre saliente · 20 de diciembre de 2026

Las dos series originales preceden a la corrección del receptor OLE.
Para comprobar la reentrada desde `ui` en una consola de desarrollo x64
con escritorio interactivo, ejecutar

```powershell
cargo test --release native_reentry_copies_once -- --ignored --nocapture
```

La prueba llama a `IDropTarget` en una ventana GPUI sobre datos temporales.
Comprueba la copia y el original. No mide la fluidez ni automatiza VS Code.

Comparación orientativa del ejecutable release anterior y el nuevo. Sonda
temporal en Rust con sesión aislada, 1000 archivos sintéticos por carpeta,
SSD NTFS, dos segundos de espera y caché del sistema sin controlar. Cinco
series de 100 mensajes de rueda por versión, alternando el sentido por serie.
Se midió el tiempo de respuesta síncrona de `WM_MOUSEWHEEL` y `WM_NULL`,
con `DwmFlush` fuera del intervalo. Se registró el conjunto de trabajo al
final de cada serie. La tabla muestra la mediana de cada estadístico entre series.

| Versión | Mediana | p95 | Memoria residente |
|---|---:|---:|---:|
| Anterior | 1,512 ms | 2,032 ms | 66 776 KiB |
| Nueva | 1,524 ms | 2,048 ms | 66 764 KiB |

El incremento observado de 12 µs en la mediana y 16 µs en p95 queda dentro
de la variación entre series. La carga del equipo fue variable.

Se repitió `window_probe` hasta completar ambas ejecuciones sin oclusiones.
Medianas de cinco series de dos segundos por caso, con 1000 entradas por
panel y animaciones activas. Al desplazar, los cambios visibles por segundo
pasaron de 90,04 a 90,00. El intervalo mediano pasó de 11,121 a 11,106 ms
y el p95 de 11,857 a 11,796 ms. En la paleta se observaron 26,37 y 27,36
cambios por segundo, respectivamente. En reposo ambas versiones dieron cero.
Estas mediciones no cubren el bucle OLE. Se conservan las series
[anterior](2026-12-20/window-before-drag.csv) y
[nueva](2026-12-20/window-after-drag.csv).

## Validación del 19 de diciembre de 2026

Las pruebas de SMB local y recuperación de [STATUS.md](../STATUS.md)
comprueban integridad. No estiman rendimiento de una red física.
En el ejemplo release sobre src, con 12 entradas, una ronda previa y 31
repeticiones, el listado ordenado con tamaños dio 32,2 µs de mediana y
48,5 µs de p95. Sin control de unidad física, caché del sistema ni carga.

Dos ejecuciones rápidas de cargo bench sobre el mismo código de producción.
Valores en µs, mediana / p95. Las alertas comparan el escáner con la
biblioteca estándar dentro de cada ejecución.

| Caso | Tanda | Biblioteca estándar | Escáner |
|---|---:|---:|---:|
| Básico, 100 entradas | 1 | 66,5 / 76,4 | 68,5 / 162,7 |
| Básico, 100 entradas | 2 | 65,9 / 76,7 | 57,8 / 66,8 |
| Tamaños, carpeta vacía | 1 | 29,8 / 33,4 | 27,1 / 41,3 |
| Tamaños, carpeta vacía | 2 | 46,4 / 70,2 | 26,5 / 39,5 |

El exceso de p95 de la primera tanda no se repitió. Las cifras no bastan
para atribuir una regresión a esta entrega de pruebas.

Tras añadir las cuatro micro-animaciones bajo `self.motion` (apertura y
cambio de pestaña, pulso dorado al soltar y fundido de 60 ms en la fila
enfocada con supresión bajo repetición < 80 ms), se ejecutó `window_probe`
en release con la misma metodología (1.000 archivos sintéticos en NTFS
local, caché caliente, 5 tandas de 2 s por modo,
[CSV completo](2026-12-19/window-motion.csv)):

| Caso | Cambios visibles/s | Intervalo mediano, ms | p95, ms | GPU 3D del proceso |
|---|---:|---:|---:|---:|
| Reposo | 0 | — | — | 0,00 % |
| Desplazamiento con animaciones | 86,04 | 11,121 | 14,468 | 2,61 % |
| Desplazamiento sin animaciones | 86,78 | 11,126 | 14,407 | 2,67 % |
| Paleta con animaciones | 24,50 | 11,174 | 199,355 | 2,67 % |
| Paleta sin animaciones | 4,99 | 200,028 | 205,954 | 2,65 % |

En esta tanda, desplazamiento con y sin animaciones son equivalentes
(11,121 frente a 11,126 ms de mediana; p95 14,468 frente a 14,407 ms;
GPU 3D 2,61 % frente a 2,67 %) y el reposo permanece en 0,00 % GPU 3D.
No mide por separado la latencia de cambio de pestaña ni el pulso al
soltar archivos; tampoco cubre GPU integrada.

## Ventana y GPU del 18 de diciembre de 2026

[Serie completa verificada](2026-12-18/window-checked.csv) con la versión
release de IraFiles en Windows, RTX 4060 y controlador 621.47. Ventana de
1080 × 694, dos carpetas temporales locales en NTFS, caché caliente.
Cada una contenía 1.000 archivos de texto. La sincronización añadió el
subdirectorio de prueba. En cada caso se ejecutaron cinco tandas de dos
segundos. Cada columna muestra la mediana de las cinco cifras por tanda.

| Caso | Cambios visibles/s | Intervalo mediano, ms | p95, ms | GPU 3D del proceso |
|---|---:|---:|---:|---:|
| Reposo | 0 | — | — | 0,00 % |
| Desplazamiento con animaciones | 89,25 | 11,110 | 13,421 | 2,42 % |
| Desplazamiento sin animaciones | 89,76 | 11,112 | 13,157 | 2,72 % |
| Paleta con animaciones | 24,90 | 11,214 | 199,683 | 2,76 % |
| Paleta sin animaciones | 4,99 | 200,075 | 210,950 | 2,69 % |

El ejemplo Rust [window_probe](../ui/examples/window_probe.rs) envía
mensajes Win32 a una instancia con perfil temporal. Con la cabecera de
88 px, pulsa **Actions** en (990, 64) dentro del área cliente de 1080 px
de ancho al 100 % de escala. El punto anterior (990, 127) queda fuera
del botón. Abre F6, busca por
USN, sincroniza y comprueba contenido, directorio vacío y conflicto.
Abre F2 y cancela. Con `$env:IRA_SMOKE_ONLY = '1'` comprueba también el
clic derecho con y sin vista previa, mantiene el menú abierto durante
dos ciclos de actualización y lo cancela sin ejecutar comandos. Ese modo
termina antes de medir rendimiento.

Para desplazar envía una muesca de rueda por muestra,
alternando dirección entre tandas. En la paleta alterna abrir y cerrar
cada 200 ms. Sus intervalos incluyen las pausas programadas. El caso sin
animaciones muestra diez cambios en dos segundos, como se esperaba.

Muestrea 160 × 320 píxeles de la lista después de DwmFlush. Cuenta cambios
del contenido visible y calcula mediana y p95 por rango más próximo entre
cambios consecutivos. Puede perder fotogramas entre muestras. El trazado
DXGI se denegó por permisos. Estas cifras no equivalen a FPS presentados,
latencia de entrada ni una prueba del objetivo de 120 FPS. La GPU procede
del contador PDH GPU Engine, porcentaje de utilización 3D del PID por tanda.
La carga externa y el orden fijo pueden influir. Al desactivar animaciones
el p95 de desplazamiento bajó 0,264 ms y la GPU mediana subió 0,30 puntos.
La diferencia no basta para atribuir un efecto causal.

Se conserva la [primera serie](2026-12-18/window.csv) fuera del resumen.
En la quinta tanda de scroll_toggled cambió la carpeta activa. Se descartó
esa serie completa y se añadió una comprobación del título antes de enviar
mensajes y capturar la ventana.

Para reproducir en una consola de desarrollo x64 desde la raíz, dejar la
ventana visible y sin interacción externa durante un minuto. El directorio
de salida debe ser nuevo. El ejemplo deja capturas y CSV en esa ruta.
La primera fase respeta la configuración de Windows. La segunda la invierte
solo en la sesión de prueba. En esta máquina comenzó con animaciones activas.

```powershell
cargo build --release --locked --manifest-path ui/Cargo.toml
cargo build --release --locked --manifest-path ui/Cargo.toml --example window_probe
ui\target\release\examples\window_probe.exe target\window-new
```

## Validación funcional del 18 de diciembre de 2026

Se ejecutaron las dos variantes rápidas de cargo bench y el ejemplo release
sobre src. Tras una pasada de calentamiento, el listado ordenado con
tamaños de 12 entradas en 31 repeticiones dio una mediana
de 35 µs y un p95 de 62,8 µs. Tras integrar la recuperación y USN,
la repetición dio 32,2 µs y 45,6 µs respectivamente. Es una comprobación de funcionamiento.
Cambió el contenido de src y no se controlaron caché, unidad ni carga
concurrente. No permite atribuir mejoras ni regresiones a esta entrega.

Las mediciones de ventana siguientes son anteriores a la cola y la búsqueda
en vivo. Para repetirlas hay que separar el reposo del buscador abierto,
el coste de refrescar un árbol y la presentación de fotogramas durante el
desplazamiento. La paginación vuelve a evaluar el prefijo de coincidencias.

## Interacción de la ventana GPUI en Windows

Comparación de dos ejecutables release, antes de los cambios visuales y
tras añadir caché de navegación. Se usó una ventana visible de 1080 × 694,
la misma carpeta temporal de 1.000 archivos de texto de 11 bytes, NTFS
local sobre SSD NVMe, con caché caliente tras abrir la carpeta y ensayar
las teclas. Animaciones habilitadas. Veinte tandas por caso, primero el
ejecutable anterior y luego el actualizado, sin controlar otras cargas.

El medidor temporal en Rust usó SendMessageTimeoutW para enviar pulsación
y liberación a la ventana. Sumó el tiempo de ambas llamadas por tecla
sin incluir las pausas. Para el proceso completo tomó los ciclos con
QueryProcessCycleTime y la CPU con GetProcessTimes, incluyendo las pausas.
Las tablas muestran mediana y p95 por rango más próximo, posiciones 10 y
19. Los CSV conservan las tandas en orden, con CPU en ms, despacho en µs y
ciclos. El tiempo de despacho no equivale al tiempo hasta ver el resultado.

| Caso | [Antes](2026-12-16/ui-motion-before.csv) despacho ms | [Después](2026-12-16/ui-motion-after.csv) despacho ms | Antes, millones de ciclos | Después, millones de ciclos |
|---|---:|---:|---:|---:|
| Reposo, 300 ms | — | — | 10,45 / 11,27 | 10,03 / 11,56 |
| 10 pares abajo y arriba, pausa de 24 ms por tecla | 35,97 / 37,84 | 26,77 / 28,06 | 126,91 / 134,39 | 107,65 / 111,69 |
| Dos F6, pausa de 200 ms por tecla | 4,01 / 4,53 | 2,73 / 3,19 | 25,39 / 28,47 | 24,05 / 26,46 |
| F2, Esc, Espacio, Esc, pausa de 180 ms por tecla | 7,09 / 7,84 | 4,87 / 5,46 | 50,67 / 52,82 | 43,56 / 45,85 |

Se descartó animar los paneles completos de renombrado y vista previa
porque aumentaban los ciclos por tanda. El p95 de ciclos en reposo subió
un 2,6 %. El p95 de CPU de reposo y diálogos aumentó un intervalo de
15,625 ms en una medición de resolución gruesa. No se midieron GPU,
fotogramas presentados, la paleta animada ni scroll sostenido. Las cifras
no son comparables con los tiempos de listado del motor.

## Copia verificada · 16 de diciembre de 2026

`cargo bench --bench engine --features profile-memory -- --copy --full`
usa archivos temporales aislados con contenido determinista, en NTFS
local con caché caliente y tipo físico sin reconfirmar. Perfil release,
un calentamiento y 31 repeticiones por tamaño. El intervalo incluye abrir,
copiar, sincronizar, comparar los datos y publicar. El banco relee y
elimina su destino después del intervalo. Se miden asignaciones en una
pasada aparte. Sin `--full` solo se prueban 0 y 4.096 bytes.

| Tamaño | [Antes](2026-12-16/copy-before.csv) mediana / p95 | [Después](2026-12-16/copy-after.csv) mediana / p95 |
|---|---:|---:|
| Vacío | 0,97 / 1,13 ms | 0,87 / 1,15 ms |
| 1 byte | 1,22 / 1,53 ms | 1,43 / 1,99 ms |
| 4 KiB | 1,37 / 1,93 ms | 1,20 / 1,64 ms |
| 64 KiB | 1,32 / 1,82 ms | 1,37 / 2,19 ms |
| 256 KiB | 1,46 / 1,83 ms | 1,39 / 1,64 ms |
| 1 MiB + 1 byte | 2,35 / 2,82 ms | 2,32 / 2,69 ms |

El motivo del cambio es reducir la [memoria temporal](../MEMORY.md).
Se observaron regresiones en 1 byte y 64 KiB, además del p95 en vacío.

## Persistencia por bloques · 16 de diciembre de 2026

`cargo bench --bench engine --features profile-memory -- --cache --full`
usa 100.000 registros sintéticos o 1.000 sin `--full`. Se guarda con
sincronización y publicación, se vuelve a cargar y se comprueba cada
nombre fuera del intervalo. Una ronda de calentamiento y 31 muestras
por operación en release, NTFS local y caché caliente. Tipo de unidad
sin reconfirmar. El perfil de asignaciones usa pasadas separadas.

| Operación | [Control 36fd58d](2026-12-16/cache-control.csv) mediana / p95 | [Por bloques](2026-12-16/cache-confirm.csv) mediana / p95 |
|---|---:|---:|
| Guardar | 8,82 / 10,90 ms | 8,53 / 12,60 ms |
| Leer | 12,65 / 14,46 ms | 12,53 / 15,74 ms |

El control se compiló por separado con el mismo banco. El p95 empeoró
en ambas operaciones. Se conserva el cambio por la [reducción de memoria](../MEMORY.md).
La [primera serie](2026-12-16/cache-before.csv) coincidió con limpieza
de la prueba del millón y se excluye de la comparación principal. Se
conservan también [escritura](2026-12-16/cache-write.csv), [lectura](2026-12-16/cache-stream.csv)
y [repetición](2026-12-16/cache-final.csv).

En la [prueba real con un millón de entradas](2026-12-16/simd-million.csv),
la búsqueda parcial de `-file` tardó 4,60 ms de mediana y 6,82 de p95 frente
a 12,47 y 14,87 ms de la [serie anterior](2026-12-16/packed-scale.csv).
Se usó `--scale --full` con perfil de asignaciones antes de cambiar la
persistencia. La compilación de esa serie contiene el filtro SSE2 y precede
a los cambios de comodines. La búsqueda exacta mantuvo 3,7 µs de mediana.

## Subcadenas y comodines · 16 de diciembre de 2026

`cargo bench --bench engine -- --queries --full` crea una caché sintética
IRAFIDX1 de un millón de nombres cortos con el mismo generador que scale.
Se carga con el lector real y se borra el temporal antes de medir. Sin
`--full` se usan 1.000 nombres. Se cuentan todas las coincidencias sin
crear rutas, en release, con índice en RAM, una ronda previa y 31 rondas
rotando el orden de las consultas. Se comprueba cada recuento. La unidad
física no interviene en la consulta. Estos tiempos no miden Windows Search.

Los identificadores contains_0 a contains_9 corresponden en orden a
`-file`, `ile`, `absent`, `-`, `012`, `東京`, `000003`, `-a`, `999999-` y texto vacío.
En la [referencia](2026-12-16/queries-before.csv) contar 250.000 nombres
con `-file` tardó 9,57 ms de mediana y 11,93 ms de p95. Con el
[filtro SSE2](2026-12-16/queries-simd.csv) tardó 4,59 y 6,35 ms.

Los casos glob_0 a glob_6 son `000*`, `0000??-file`, `*file`, `*東京*`,
`000001*`, `z*` y `000001-año`. En las series [previa](2026-12-16/glob-before.csv)
y [optimizada](2026-12-16/glob-after.csv) el patrón `000*` con 1.000
coincidencias pasó de 5,78 ms a 2,9 µs de mediana y de 8,47 ms a 4,1 µs
de p95. El sufijo `*file` bajó de 20,79 a 6,05 ms de mediana. En ambas
series de patrones se creaban entradas de la prueba de escala en paralelo,
lo que añade variabilidad.

## Actualización por ramas · 16 de diciembre de 2026

Ejecutar `cargo bench --bench engine -- --refresh --full` en Windows.
La [serie final](2026-12-16/refresh.csv) usa NTFS, caché caliente, perfil
release, 32 directorios con 320 archivos cada uno y 31 parejas tras una de
calentamiento. No se reconfirmó la unidad física. Sin `--full` usa 4 × 25.
Se alterna el orden de los dos seguimientos. Se modifica un archivo en
una rama rotatoria o uno en cada rama antes de cronometrar. El intervalo
incluye el envío al trabajador y la espera hasta la nueva vista. Después
se comparan rutas, tipo, fecha, tamaño y orden de ambas con una tercera
reconstrucción. No incluye registrar avisos ni construir el índice inicial.

| Ramas modificadas | Completo, mediana / p95 | Selectivo, mediana / p95 |
|---|---:|---:|
| Una | 7,705 / 9,146 ms | 0,772 / 1,074 ms |
| Todas | 7,754 / 10,344 ms | 7,942 / 9,609 ms |

Con cambios locales la mediana cayó un 90,0 %. Con todas las ramas
modificadas subió un 2,4 %. Ambas estrategias usan IraFiles. La comparación
con Win32 de listado de un nivel mide otra operación.

La [referencia previa](2026-12-16/refresh-before.csv) dio 8,09 ms.
[Reutilizar ramas y ordenar todo](2026-12-16/refresh-sort.csv) dio 2,41 ms.
[Mezclar el orden conservado](2026-12-16/refresh-merge.csv) bajó a 0,75 ms.
Al [corregir fechas de directorios](2026-12-16/refresh-stamps.csv) se
repitió la prueba con 0,77 ms. Estas cuatro series solo cambian una rama.

## Proceso nuevo y memoria residente · 16 de diciembre de 2026

`cargo bench --bench engine -- --resident --full` usa 10.000 entradas
en NTFS con un 10 % de directorios vacíos. Sin `--full` usa 100. El
padre prepara la carpeta y ejecuta el mismo binario release una vez para
calentar y otras 31 veces. El cronómetro empieza al lanzar cada hijo y
termina cuando recibe por tubería la confirmación de la primera entrada.
Incluye el proceso y la comunicación. Se mantiene la caché del sistema
caliente y el tipo físico no se volvió a verificar.

La [serie completa](2026-12-16/resident.csv) dio 14,66 ms de mediana y
16,78 ms de p95. La prueba interactiva mide solo el trabajo dentro de un
proceso ya iniciado. Cada hijo registra cinco muestras de memoria acumulada
con GetProcessMemoryInfo. Primero mide el ejecutable, después la primera
entrada, una vista completa, 32 aperturas de la misma raíz y finalmente
el índice. Cada fase informa de mediana y p95 entre procesos, en bytes.
Se verifica que las vistas comparten memoria. Véase [MEMORY.md](../MEMORY.md).

## Crecimiento del búfer NT según ocupación · 16 de diciembre de 2026

En Windows NTFS con calentamiento, release y 31 rondas, repetir
`cargo bench --bench engine` y la variante `--features profile-memory`.
Tipo físico sin reconfirmar. Solo cambia el lector de producción. Los
controles de `--batches --full` conservan sus tamaños y transiciones.

| Recorrido con tamaños, mediana / p95 | [Antes](2026-12-16/sparse-before.csv) | [Después](2026-12-16/sparse-after.csv) | [Repetición](2026-12-16/sparse-repeat.csv) |
|---|---:|---:|---:|
| Vacío | 32,3 / 66,9 µs | 27,9 / 31,9 µs | 30,3 / 45,5 µs |
| 100 entradas | 64,3 / 68,8 µs | 86,4 / 160,5 µs | 71,2 / 106,0 µs |

Conservamos el cambio por la [reducción del pico](../MEMORY.md) en
directorios vacíos. Hay regresión de latencia con 100 entradas en las dos
series. En la [prueba grande](2026-12-16/sparse-full.csv), 100.000
entradas ordenadas tardaron 44,41 ms de mediana y 53,42 de p95 frente
a 54,84 y 63,56 ms de Win32. La mediana empeoró respecto a los 41,41 ms
anteriores. El control split32 también pasó de 40,85 a 42,92 ms.

## Motor asíncrono e índice compacto · 16 de diciembre de 2026

Series release sobre `3c99c77` con cambios locales. Temporales NTFS,
caché caliente, una ronda previa y 31 muestras. Tipo físico sin reconfirmar.
Cada CSV muestra nanosegundos, mediana y p95. Se excluyen impresión y
preparación de archivos. Reproducción desde la raíz en Windows

```powershell
cargo bench --bench engine -- --interactive --full
cargo bench --bench engine --features profile-memory -- --scale --full
cargo bench --bench engine -- --batches --full
```

`--interactive` usa 100 entradas o 10.000 con `--full`, una carpeta por
cada diez nombres. Incluye la espera del resultado en las tareas. Compara
[hilos al construir](2026-12-16/eager.csv), [hilos diferidos](2026-12-16/lazy.csv)
y [versión final](2026-12-16/interactive.csv). Son series independientes.

| Operación | Mediana inicial | Mediana final | p95 final |
|---|---:|---:|---:|
| Construcción y primera entrada dentro del proceso | 431,9 µs | 218,1 µs | 289,6 µs |
| Primeras 50 sin ordenar | 115,2 µs | 166,6 µs | 228,9 µs |
| Invalidar y abrir con ordenación | 4,615 ms | 4,592 ms | 5,815 ms |
| Mil consultas de una vista retenida | 54,2 µs | 54,3 µs | 54,4 µs |
| Construir índice | 62,07 ms | 61,69 ms | 69,59 ms |
| Leer índice persistente | 759,5 µs | 763,6 µs | 1174,7 µs |
| Buscar las primeras 20 rutas con -file | 17,6 µs | 16,7 µs | 16,9 µs |
| Miniatura BMP de 256 a 64, sin caché propia | 5,65 ms | 5,38 ms | 6,82 ms |
| Miniatura con caché propia y consulta de metadatos | 38,6 µs | 34,8 µs | 62,2 µs |

El primer bloque empeoró en ambas repeticiones. La ganancia en arranque
justifica mantener los hilos diferidos. La caché del proveedor puede estar
caliente. `actions_1000` solo elige acciones por tipo. El banco excluye
arranque de proceso, extensiones del Explorador y presentación de pestañas.

La [serie de un millón](2026-12-16/packed-scale.csv) se ejecutó al integrar
persistencia, antes de añadir cancelación a las búsquedas. La mediana exacta
pasó de 3,6 a 3,7 µs con p95 estable en 5,7 µs. Cargar tardó 90,05 ms
(p95 101,01). Contar las 250.000 coincidencias de -file tardó 12,47 ms
(p95 14,87). La fila load mide asignaciones de lectura. Las demás usan
las de construcción del índice. Ver [memoria](../MEMORY.md).

La [comparación con Win32](2026-12-16/engine-batches.csv) rota el orden
de los lectores. La columna vs_win_pct agrega diferencias emparejadas y
puede diferir del cociente de las dos medianas.

La [confirmación final](2026-12-16/final-batches.csv) dio los siguientes
tiempos con 100.000 entradas y la misma carga para cada pareja.

| Operación | IraFiles mediana / p95 | FindFirstFileExW mediana / p95 |
|---|---:|---:|
| Primera entrada | 33 / 57,5 µs | 39 / 90,4 µs |
| Recorrido con tamaños | 26,32 / 30,66 ms | 38,04 / 44,62 ms |
| Rutas y ordenación | 41,41 / 48,23 ms | 53,35 / 63,31 ms |

Con 10.000 entradas el listado tardó 4,29 frente a 5,46 ms. El p95 de
la primera entrada fue peor con IraFiles (59,2 frente a 41,3 µs).
En la prueba rápida de carpetas vacías, la mediana con tamaños fue de
41,9 µs frente a 34,5 µs de la biblioteca estándar y se reservaron
32 KiB de búfer. La ventaja depende del tamaño de la carpeta.

## Referencia inicial

Medición del 16 de diciembre de 2026 con el motor de `158fcc5` y el
[banco de pruebas](../benches/engine.rs) de la fase 0.3. Windows 10.0.26300,
Intel Core i5-12400F, SSD NVMe, volumen C con NTFS, Rust 1.94.1 y perfil
optimizado de Cargo. Las pruebas tienen calentamiento. No medimos caché fría.

## Integración del lector NT · 16 de diciembre de 2026

Mediciones en modo release sobre `1400575` con los cambios locales de la
integración. Se mantienen los CSV anteriores. No se vació la caché del
sistema ni se reinició Windows. Crear datos locales y volver a abrirlos
no permite garantizar caché fría.

```powershell
cargo bench --bench engine -- --matrix --full
cargo bench --bench engine --features profile-memory -- --matrix --full
cargo bench --bench engine -- --million --full
cargo bench --bench engine -- --batches --full
```

Sin `--full`, la comprobación usa 100 entradas. `--matrix` compara los
lectores forzados `std` y `nt` sobre el mismo directorio en ese orden.
Mide 100, 1.000, 10.000 y 100.000 entradas con la distribución habitual.
Además mide 10.000 archivos de nombre corto sin carpetas, 10.000 nombres
con 169 caracteres adicionales y una carpeta con un 90 % de subdirectorios.
Se verifica igualdad de rutas nativas, orden, tipo y tamaño antes de medir.
En esta matriz `first` es básico y excluye el cierre. `sizes` solicita
tamaños y `list` incluye la ordenación. Cada caso usa un calentamiento y
31 muestras, sin alternar lectores. El orden puede favorecer al segundo.

`--million --full` crea un millón de entradas. Una vez medidos los
tiempos, invoca Cargo en modo offline para medir asignaciones en otro
binario sobre los mismos datos, antes de limpiar la carpeta. El proceso
principal es el único propietario de la limpieza. Los modos generan
históricos locales con sufijos `-matrix` y `-million`.

### Un millón de entradas

[Tiempos y CPU](2026-12-16/million-timing.csv) y
[asignaciones](2026-12-16/million-allocations.csv) del lector integrado
antes de añadir la cancelación cooperativa. Mediana / p95 en ms.

| Operación | Estándar | NT |
|---|---:|---:|
| Primera básica | 0,0399 / 0,0488 | 0,0437 / 0,0582 |
| Recorrido con tamaños | 559,16 / 613,55 | 466,32 / 762,73 |
| Listado ordenado | 832,11 / 2.853,73 | 811,52 / 1.356,50 |

El listado consumió 27,73 y 23,84 s de CPU acumulada en las 31 muestras,
respectivamente. Ambos lectores alcanzaron 133.220.274 bytes de pico en
el listado. La primera entrada y el p95 del recorrido con tamaños empeoraron
con NT. No extrapolar la mejora de 100.000 entradas a este tamaño.

### Otras cargas

La [matriz inicial](2026-12-16/matrix-before-cancel.csv) registró una
pequeña regresión con 100 entradas (0,0944 a 0,0962 ms de mediana del
listado). Ver también [las asignaciones](2026-12-16/matrix-allocations.csv)
y la [comparación directa inicial](2026-12-16/windows-integrated.csv).
Estas series preceden a la incorporación de `scan_until`.

La [matriz final](2026-12-16/matrix-final.csv) incluye la cancelación
cooperativa. Mediana / p95 del listado ordenado en ms. La pequeña
regresión con 100 entradas reaparece. La primera entrada básica con
10.000 también tardó más en esta serie (47,3 frente a 32,2 µs).

| Perfil | Entradas | Estándar | NT |
|---|---:|---:|---:|
| Mixto | 100 | 0,160 / 0,194 | 0,168 / 0,189 |
| Mixto | 1.000 | 0,750 / 1,192 | 0,480 / 0,643 |
| Mixto | 10.000 | 7,150 / 9,695 | 5,130 / 6,710 |
| Mixto | 100.000 | 62,450 / 78,273 | 42,821 / 47,167 |
| Nombres cortos | 10.000 | 4,378 / 5,020 | 2,874 / 3,499 |
| Nombres largos | 10.000 | 20,592 / 26,761 | 12,824 / 16,784 |
| 90 % de carpetas | 10.000 | 5,904 / 7,060 | 4,425 / 6,745 |

Con 100.000 entradas el listado consumió 2,078 s de CPU acumulada con
el lector estándar y 1,406 s con NT. El pico adicional del listado fue
14.690.050 bytes en ambos lectores en la serie de asignaciones. Los
tiempos de la matriz y de la comparación por parejas se deben interpretar
por separado, ya que el orden y las operaciones de referencia cambian.

### Comparación de la API pública con Win32

En la [serie final por parejas](2026-12-16/native-paired.csv) se rotan las
variantes sobre el mismo directorio. Se usa el mismo algoritmo de ordenación
en ambas columnas. Los resultados incluyen el cierre en la primera lectura
con tamaños. Medianas y p95 en ms, 100.000 entradas.

| Operación | IraFiles automático | Win32 | Variación mediana por pareja |
|---|---:|---:|---:|
| Primera entrada | 0,0303 / 0,0338 | 0,0351 / 0,0495 | −13,71 % |
| Recorrido con tamaños | 26,242 / 29,322 | 37,444 / 46,742 | −30,00 % |
| Listado ordenado | 43,278 / 54,795 | 53,284 / 72,143 | −20,13 % |

Con 10.000 entradas la mediana del listado fue 4,258 ms para IraFiles
y 5,411 ms para Win32. La variación por pareja se calcula antes de ordenar
las muestras. No equivale al cociente de las medianas independientes.
No se midió el Explorador ni Windows Search.

## Experimento NT por lotes

```powershell
cargo bench --bench engine -- --batches
cargo bench --bench engine -- --batches --full
```

La prueba rápida usa 100 entradas y la completa 10.000 y 100.000 en
directorios locales NTFS. Se alterna el orden de las variantes en 31
rondas después del calentamiento. La referencia `win` usa
`FindFirstFileExW` sin lectura ampliada. `ira` identifica el motor actual.
Las variantes `nt4` a `nt64` llaman a
[`NtQueryDirectoryFile`](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntquerydirectoryfile)
con búferes de 4 a 64 KiB. `adaptive` empieza en 4 KiB y pasa a 64 KiB.
`fast` empieza en 4 KiB y pasa a 16 KiB. `split32` pasa de 4 a 32 KiB.
Solo se amplía al pedir otro lote.

Todos los recorridos entregan nombre nativo, tipo y tamaño. Se comprueba
el conjunto de entradas antes de cronometrar. `first` incluye el cierre,
`sizes` consume todo sin ordenar y `list` construye rutas y ordena.
En `list` se validan también las rutas nativas y el orden exacto. Se usa
la misma agrupación y reserva de rutas en todas las variantes, a diferencia
del control Win32 de `--windows`. Comparar dentro de una misma serie.
La columna `vs_win_pct` calcula la mediana de la variación de cada opción
respecto a Win32 en la misma ronda. Un valor negativo favorece a la opción.
Los CSV de este modo se guardan con el sufijo `-batches.csv`.

### Evolución de la prueba

Se usaron directorios temporales estables por tamaño, con la mezcla de
nombres y tipos indicada en el método general. Las primeras cuatro series
se ejecutaron el 16 de diciembre sobre `86e555b` con cambios locales.
Las variantes se añadieron según los resultados. La tercera y cuarta
comparten las mismas filas. Tras la integración, `std` fuerza la ruta
estándar, `ira` usa la API pública automática y `split32` mide el código
de lotes directamente sobre datos sin puntos de reanálisis.

1. La [primera serie](2026-12-16/batches-initial.csv) comparó 4, 16 y
   64 KiB y la transición de 4 a 64 KiB. Con 100.000 entradas, 16 KiB
   redujo la mediana del recorrido a 27,73 ms frente a 40,73 ms de Win32.
   El búfer de 64 KiB empeoró la primera respuesta hasta 0,208 ms.
2. La [serie ampliada](2026-12-16/batches-expanded.csv) incorporó 8 y
   32 KiB, el paso de 4 a 16 KiB y el listado ordenado. Con 32 KiB
   fijos se recorrieron 100.000 entradas en 25,68 ms de mediana, pero
   la primera entrada tardó 64,3 µs frente a los 35,9 µs de Win32.
3. La [tercera serie](2026-12-16/batches-split.csv) incorporó el paso
   de 4 a 32 KiB y midió también la ordenación con ambos modos de 32 KiB.
   El listado de 100.000 entradas pasó de 57,74 ms con Win32 a 44,07 ms
   con el cambio de tamaño. El p95 pasó de 78,29 a 62,86 ms. Con 10.000
   entradas las medianas fueron 7,42 y 5,18 ms, respectivamente.

4. La [confirmación](2026-12-16/batches-confirm.csv) repitió las mismas
   variantes. Medianas y p95 en ms con 100.000 entradas:

| Operación | IraFiles actual | Win32 | NT de 4 a 32 KiB |
|---|---:|---:|---:|
| Primera entrada | 0,0360 / 0,0478 | 0,0356 / 0,0476 | 0,0307 / 0,0413 |
| Recorrido con tamaños | 47,025 / 53,769 | 39,847 / 45,535 | 27,482 / 32,590 |
| Listado ordenado | 63,890 / 81,286 | 58,763 / 69,739 | 43,670 / 50,549 |

Con 10.000 entradas el listado adaptado tardó 4,189 ms frente a 5,534 ms
de Win32. Para 100.000, la reducción mediana por pareja del listado frente
a Win32 fue del 24,23 % y del 25,24 % en las dos últimas series.
El búfer fijo de 32 KiB tuvo menor mediana de recorrido sin ordenar en
la confirmación (26,160 ms), pero tardó 62,8 µs en la primera entrada.
Conviene evaluar el cambio de tamaño en el iterador antes de integrarlo.
Los resultados no cubren unidades de red, carpetas con enlaces, caché
fría ni una comparación con el Explorador de archivos.

## Comparación con Windows y escala del índice

Las siguientes variantes usan 100 entradas si se omite `--full`. La prueba
de escala completa crea un millón de entradas reales en el directorio
temporal. Reservar espacio y dejar que termine la limpieza antes de lanzar
otra serie. Los históricos locales se guardan en `benchmarks/history`
por revisión con sufijos `-windows`, `-scale` y `-paths`.

```powershell
cargo bench --bench engine -- --windows --full
cargo bench --bench engine --features profile-memory -- --scale --full
cargo bench --bench engine -- --paths --full
cargo bench --bench engine --features profile-memory -- --paths --full
```

En Windows se alternan tres implementaciones en la misma carpeta durante
31 rondas tras una de calentamiento. `ira` usa IraFiles. `win` llama
directamente a `FindFirstFileExW` con `FindExInfoBasic` y `FindNextFileW`.
`large` activa también `FIND_FIRST_EX_LARGE_FETCH`. Se verifican nombres,
tipos, tamaños, rutas y orden antes de medir. La columna `ira_vs_case_pct`
es la mediana de la diferencia porcentual por pareja. Un valor negativo
favorece a IraFiles. Son comparaciones con código Win32 de referencia,
sin medir la interfaz ni los servicios de búsqueda de Windows.

- `first` incluye el cierre del recorrido y solicita tamaños. Difiere de
  la serie inicial de primera entrada, que excluye cierre y tamaños.
- `sizes` consume todas las entradas sin ordenar. `list` incluye rutas y
  ordenación por tipo y nombre en las tres variantes.
- `lookup` devuelve nombre, tipo y tamaño del mismo archivo existente.
  IraFiles reutiliza una instantánea en memoria. Win32 consulta el nombre
  directamente en disco con caché caliente. La construcción del índice
  se informa por separado. Estas consultas tienen distinta frescura.
- `--scale` mide las asignaciones de una construcción completa y vuelve a
  construir el índice para comparar 31 búsquedas lineales y binarias por
  nombre con acierto, alternando el orden. Se mide hasta el primer resultado,
  sin reconstruir la ruta. El contador de memoria está activo en ambas
  variantes. El índice es compartido y las columnas de memoria se repiten.
- `--paths` comprueba la igualdad de las rutas nativas y ejecuta el listado
  con `join`, reserva previa y reserva con agrupación, en ese orden. Las series
  de tiempos y asignaciones se ejecutan por separado.

### Resultados del 16 de diciembre de 2026

Mediana / p95 en milisegundos para 100.000 entradas del mismo directorio,
con caché caliente y perfil release. El [CSV final](2026-12-16/windows-grouped.csv)
incluye también 10.000 entradas. Se conserva la [primera serie](2026-12-16/windows-reserved.csv)
con reserva de capacidad y sin separar directorios al ordenar.

| Operación | IraFiles | Win32 | Win32 con lectura ampliada |
|---|---:|---:|---:|
| Primera con cierre | 0,036 / 0,047 | 0,0345 / 0,047 | 0,1758 / 0,199 |
| Recorrido con tamaños | 43,811 / 50,439 | 38,108 / 51,259 | 42,056 / 48,232 |
| Listado ordenado | 60,591 / 73,297 | 60,201 / 70,913 | 63,614 / 74,517 |
| Nombre exacto | 0,0006 / 0,0007 | 0,0252 / 0,0274 | 0,0252 / 0,0300 |

El listado queda cerca de Win32. La diferencia mediana por pareja fue
−0,49 %, aunque la mediana independiente de IraFiles fue superior. No
hay una ventaja estable. Con 10.000 entradas las medianas del listado
fueron 6,329 y 6,020 ms respectivamente. Win32 sin lectura ampliada
ganó la enumeración en ambos tamaños. El índice acelera consultas repetidas.
Su construcción inicial costó 70,148 y 752,669 ms para 10.000 y 100.000
entradas respectivamente en una sola observación por tamaño. La consulta
en memoria no representa una búsqueda desde cero con la consola.

Sobre [un millón de entradas](2026-12-16/scale.csv), el tiempo hasta el
primer acierto fue 3,6 µs de mediana y 5,7 µs de p95 por búsqueda binaria.
El recorrido lineal del índice tardó 3,652 y 4,493 ms. La muestra de
nombres es determinista y no cubre consultas sin aciertos ni subcadenas.
Se retuvieron [88,75 bytes por entrada](../MEMORY.md). La prueba de escala
partió de `d37f233`, con cambios locales y verificaciones durante la
preparación de la carpeta. Las series de Windows y rutas se ejecutaron
secuencialmente sobre `35bc103` con cambios locales.

En [la comparación de rutas](2026-12-16/paths.csv) la mediana / p95
en ms para 100.000 entradas pasó de 67,261 / 73,288 con `join` a
64,449 / 73,396 al reservar capacidad y 59,520 / 66,584 al separar
directorios. Con 10.000 hubo una regresión de 6,119 / 6,970 a
6,297 / 8,790 ms. Se conserva la agrupación por la mejora en la carga
grande. Las [llamadas al asignador](2026-12-16/paths-allocations.csv)
bajaron de 375.021 a 275.034 en la carpeta grande y el pico de
19.540.050 a 14.690.050 bytes. La agrupación añade 13 llamadas frente
a la reserva sola. El diagnóstico por etapas también incluye la agrupación
y reserva desde este cambio. Tratar su serie anterior como histórica.

## Resultados iniciales

Medianas en milisegundos. La primera columna temporal incluye la apertura
y la obtención de nombre y tipo, o la detección de fin si no hay entradas.

| Entradas | Primera | Básico | Con tamaños | Listado de IraFiles | p95 del listado |
|---:|---:|---:|---:|---:|---:|
| 0 | 0,0338 | 0,038 | 0,038 | 0,034 | 0,043 |
| 100 | 0,0302 | 0,081 | 0,077 | 0,213 | 0,286 |
| 1.000 | 0,0315 | 0,456 | 0,457 | 2,827 | 3,710 |
| 10.000 | 0,0298 | 4,563 | 4,504 | 39,018 | 42,878 |
| 100.000 | 0,0339 | 52,346 | 48,191 | 478,125 | 743,890 |

Las tres primeras operaciones usan `std::fs` sin ordenar. Solo `list` mide
el motor, que devuelve todas las rutas ordenadas con tamaños. Con 100.000
entradas alcanzó 209.150 entradas/s y un pico adicional de 19.340.158 bytes
solicitados al asignador. El coste individual de construir rutas y ordenar
queda por aislar. Las pequeñas diferencias entre recorridos requieren
repeticiones independientes antes de atribuirlas a los metadatos.

El escenario de RAM construyó un millón de registros a partir de nombres
existentes en 40,12 ms de mediana, con 67.500.000 bytes adicionales. Excluye
la fuente de nombres y cualquier acceso al disco.

### Verificación del comparador Rust

En la repetición del 16 de diciembre con cambios locales sobre `158fcc5`,
el listado de 100.000 entradas registró 468,05 ms de mediana, 580,93 ms
de p95 y 19.540.159 bytes de pico adicional. Las referencias iniciales
se conservaron. Ninguna métrica de asignaciones ni del listado de IraFiles
superó el umbral del 10 %.

Hubo seis alertas de tiempo en los recorridos de referencia de `std::fs`.
La mediana subió en `basic` y `first` con 10.000 entradas. El p95 subió
en `first` con 0 y 10.000 entradas y en `sizes` con 100 y 100.000.
Una sola repetición no permite separar ruido del sistema y regresiones.

## Escáner V1 · 16 de diciembre de 2026

Series release sobre `9855372` antes de cambiar el motor y con cambios
locales después. Misma carga sintética en carpetas temporales independientes
sobre NTFS, con calentamiento y 31 repeticiones por caso. El equipo de
referencia figura como SSD NVMe. No se pudo verificar de nuevo el tipo físico.
Cada celda muestra mediana / p95 en ms.

| Listado ordenado | 10.000 entradas | 100.000 entradas |
|---|---:|---:|
| Antes | 30,980 / 32,687 | 400,748 / 454,422 |
| Primera serie con iterador | 29,797 / 34,863 | 390,617 / 452,838 |
| Repetición con otras validaciones en paralelo | 34,783 / 40,302 | 464,386 / 668,486 |
| Repetición sin otras pruebas del proyecto | 34,938 / 47,315 | 591,729 / 1.289,869 |

Comparación en la última serie. Ambos recorridos usan la misma carpeta,
sin ordenar ni construir rutas completas.

| Operación | Entradas | std::fs | scan |
|---|---:|---:|---:|
| Primera | 10.000 | 0,0346 / 0,0851 | 0,0333 / 0,0367 |
| Básico | 10.000 | 4,303 / 7,407 | 4,425 / 7,485 |
| Con tamaños | 10.000 | 4,637 / 6,054 | 4,221 / 4,945 |
| Primera | 100.000 | 0,0396 / 0,0843 | 0,0803 / 0,2985 |
| Básico | 100.000 | 48,571 / 61,448 | 123,838 / 202,797 |
| Con tamaños | 100.000 | 44,088 / 49,687 | 145,565 / 219,227 |

La primera entrada de 10.000 cumplió el objetivo de mediana inferior a
1 ms en las tres series (0,0318, 0,0321 y 0,0333 ms). Con 100.000, el
recorrido básico de `scan` pasó de 44,474 y 44,933 ms en las dos primeras
series a 123,838 ms en la tercera. También empeoró `list` (+47,7 % en
mediana y +183,8 % en p95 frente al punto de partida en la última serie).
El orden fijo de ejecución y la variabilidad entre series impiden atribuir
el cambio al iterador. Conviene alternar implementaciones en la misma
carpeta y aislar la construcción de rutas y la ordenación.

El CSV principal conserva su formato. El segundo CSV, con sufijo
`-scan.csv`, contiene `first`, `basic` y `sizes` del iterador. El banco
lo compara durante la ejecución con las filas equivalentes de `std::fs`
y muestra los resultados adicionales en la salida de error. Para comparar
dos históricos del iterador, usar `--compare` y `--baseline` con dos
archivos de ese sufijo, modalidad y alcance iguales.

## Diagnóstico por parejas · 16 de diciembre de 2026

Antes de optimizar el orden, el diagnóstico ejecutó una copia del algoritmo
de `9855372` y el primer `list` basado en `scan` sobre la misma carpeta temporal.
Tras una pareja de calentamiento alterna el orden en 31 parejas. Conserva
el primer resultado mientras mide el segundo. Comprueba longitud, orden,
rutas, tipos y tamaños fuera del cronómetro. Usa la carga sintética anterior
en NTFS, caché caliente y perfil release. El tipo físico de la unidad no
se pudo verificar de nuevo.

| Operación | 10.000 mediana / p95 (ms) | 100.000 mediana / p95 (ms) |
|---|---:|---:|
| Listado anterior | 36,390 / 40,943 | 462,807 / 523,429 |
| Listado actual | 36,713 / 40,800 | 463,146 / 524,008 |
| Enumerar con tamaños y guardar nombres | 5,274 / 7,264 | 48,810 / 59,486 |
| Construir rutas y vector de entradas | 1,464 / 2,401 | 16,247 / 19,090 |
| Ordenar por tipo y ruta | 30,091 / 35,093 | 400,051 / 450,254 |

La mediana de los cambios porcentuales calculados dentro de cada pareja
fue +1,87 % con 10.000 entradas y +0,74 % con 100.000. El cálculo conserva
el orden de las parejas antes de ordenar los cocientes. La subida anterior
del 47,7 % no se reprodujo. La causa de aquella variación sigue abierta.

Las tres últimas filas proceden de una pasada adicional por pareja.
Se retienen los nombres para construir rutas sin repetir la lectura y se
ordena ese vector en el orden recibido del sistema. En producción `list`
intercala lectura y construcción. Las medianas de estas etapas no son
aditivas. La ordenación dominaba en ambos tamaños.

## Ordenación por nombre nativo · 16 de diciembre de 2026

El [diagnóstico actual](../benches/common/diagnose.rs) usa `scan` con tamaños
en ambas variantes. Compara el listado que ordenaba rutas completas con el
que ordena nombres y los sustituye por sus rutas en el mismo vector.
Se mantuvieron el equipo, NTFS, release, la carga, el calentamiento y las
31 parejas alternadas. En todas coincidieron las rutas, tipos, tamaños y orden.

| Operación | 10.000 mediana / p95 (ms) | 100.000 mediana / p95 (ms) |
|---|---:|---:|
| Listado por ruta | 32,038 / 35,722 | 445,703 / 524,933 |
| Listado por nombre | 6,709 / 10,599 | 80,193 / 100,708 |
| Enumerar y guardar nombres | 4,919 / 6,969 | 54,908 / 66,734 |
| Ordenar nombres | 0,533 / 0,691 | 8,038 / 11,192 |
| Construir rutas | 1,222 / 1,962 | 15,640 / 20,744 |

La reducción mediana por pareja fue del 79,22 % y del 82,37 % respectivamente.
Las tres etapas se miden en una pasada adicional. Ahora domina la enumeración.
El CSV de diagnóstico cambió de casos y solo es comparable con el mismo método.
Los CSV principales conservan su formato y las referencias históricas.

En las series completas de asignaciones antes y después, con 100.000
entradas se mantuvieron las 375.021 llamadas y los 19.540.032 bytes retenidos.
El pico pasó de 19.540.159 a 19.540.050 bytes. Con 10.000 entradas hubo
37.518 llamadas en ambos casos y el pico pasó de 2.117.630 a 2.117.522 bytes.
La traducción de los textos del programa conserva los nombres Unicode
generados y la longitud de las rutas del experimento de memoria.

```powershell
cargo bench --bench engine -- --diagnose
cargo bench --bench engine -- --diagnose --full
```

La variante rápida usa 100 entradas. El diagnóstico solo mide tiempos.
Guarda medianas y p95 en nanosegundos en un CSV con sufijo `-diagnose.csv`
y muestra la variación por parejas en la terminal. Para comparar históricos
usar dos CSV de diagnóstico del mismo alcance con `--compare` y `--baseline`.

## Repetir y comparar

Desde la raíz, `cargo bench --bench engine` permite una comprobación rápida
con 0 y 100 entradas y 1.000 registros en memoria. Para ejecutar las dos
series completas con comparación automática, usar

```powershell
cargo bench --bench engine -- --full
cargo bench --bench engine --features profile-memory -- --full
```

El programa escribe el CSV en la salida estándar y avisa por separado de la
ruta guardada en `benchmarks/history/<revisión>/`. El nombre incluye el
instante Unix en nanosegundos, el alcance y la modalidad. El sufijo `-dirty`
indica cambios locales o estado de Git desconocido. El historial se excluye
de Git y las referencias originales permanecen intactas.

El comparador Rust marca incrementos superiores al 10 % en mediana, p95,
pico o llamadas al asignador. Las alertas invitan a repetir la prueba y
no provocan un error de ejecución. Para analizar un CSV guardado sin crear
archivos de prueba, sustituir `actual.csv` por su ruta en estos ejemplos

```powershell
cargo bench --bench engine -- --compare actual.csv --threshold 15
cargo bench --bench engine --features profile-memory -- --compare actual.csv
```

Se puede añadir `--baseline anterior.csv` para elegir otra referencia.
Ambos CSV deben contener las mismas parejas de operación y cantidad, sin
duplicados. La prueba rápida solo se compara con otra rápida de forma
explícita. Para investigar cambios, registrar el equipo, la revisión y las
condiciones de cada prueba antes de sustituir las referencias.

## Estadísticas de las nuevas ejecuciones

El análisis se ejecuta después de detener el cronómetro. Los CSV nuevos
conservan las columnas antiguas y añaden la media, la desviación estándar
muestral, el p99 y los límites del intervalo para la mediana en nanosegundos.
Los CSV iniciales carecen de las muestras necesarias para recalcularlos.

Con 31 muestras ordenadas, la mediana ocupa la posición 16, el p95 la 30
y el p99 la 31. El p99 es el máximo de la serie y resulta sensible a una
sola pausa. Los límites de la mediana en las posiciones 10 y 22 tienen
una cobertura teórica aproximada del 97,1 % para observaciones independientes
de una misma distribución continua. La caché y la carga del equipo pueden
correlacionar las repeticiones. El intervalo es orientativo.

## Método y límites

- Cada pasada crea una carpeta temporal por tamaño. Hay un 10 % de
  directorios, un 40 % de archivos vacíos y un 50 % de archivos de tres bytes.
  Los nombres alternan ASCII, acentos, japonés y emoji. Se comprueban listado
  y recuentos antes y después de las mediciones. La limpieza usa los nombres
  generados y deja intactos los elementos inesperados.
- [Tiempos](timing.csv) recoge una serie de 31 muestras tras un calentamiento
  por caso. Se excluyen preparación, validación del listado, impresión y
  destrucción del resultado devuelto. Las tasas usan la mediana.
  `cpu_batch_ns` suma tiempo de usuario y núcleo del proceso durante la serie,
  incluida la liberación de resultados. La resolución observada de Windows
  fue de 15,625 ms. Un cero puede indicar una medida inferior a esa resolución.
- [Asignaciones](allocations.csv) recoge una muestra adicional por caso tras
  calentamiento en otra ejecución. Cuenta reservas y redimensionamientos
  de Rust, bytes retenidos al devolver el resultado y pico adicional. Excluye
  memoria interna del sistema, pila, sobrecarga del asignador y picos dentro
  de una reasignación. La longitud de la ruta temporal afecta a los resultados.
