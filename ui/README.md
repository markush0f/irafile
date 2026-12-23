# IraFiles para Windows

Aplicación de escritorio en Rust y GPUI. El motor y la consola de la raíz
siguen compilando sin descargar GPUI. La aplicación usa su propio manifiesto
y su propio Cargo.lock.

![Vista anterior en OLED Black con archivos de ejemplo](preview.png)

## Apariencia y movimiento

Grafito (**Graphite**) es el tema predeterminado si no hay una preferencia
guardada. La pestaña activa es lavanda con texto oscuro. El listado tiene
fondo gris oscuro, la selección violeta lleva un borde de 1 px y el lateral
usa iconos monocromos para los accesos.
Para cambiarlo, pulsa **Ctrl + K**, busca **Theme** y ejecuta la acción.
El ciclo es OLED Black → Graphite → Ivory → OLED Black. Marfil (**Ivory**)
conserva el fondo claro y la selección verde. OLED Black mantiene el
subrayado y el contorno blancos.
Los documentos conservan el fondo oscuro para el resaltado de sintaxis.
Los iconos mantienen el 80 % de
opacidad. El botón + abre otra pestaña. En ventanas estrechas la ruta
muestra el último tramo y el menú **Actions** se reduce a tres puntos.

Ctrl + K ofrece **Sort by name** y **Sort by size** en cualquier vista.
**Toggle selection details** muestra u oculta la información inferior.
**Details** cambia la vista a columnas.

El clic derecho muestra un menú rápido para la selección, el fondo o la
barra lateral. Mientras eliges una acción, IraFiles prepara el menú de
Windows con sus extensiones para **More options...**. Si aún se está
preparando, Esc cancela la espera. Mayús + clic derecho sobre archivos o carpetas abre
directamente el menú extendido. El menú usa el tema oscuro nativo cuando
está disponible y respeta el alto contraste.

Las entradas de la paleta, los favoritos, la edición de ruta, el filtro,
los detalles y la confirmación de copia de ruta
duran 100 ms. Las pestañas nuevas entran en 90 ms, la línea activa de
pestaña cambia en 80 ms, soltar archivos en una carpeta o pestaña muestra
un pulso dorado de 140 ms y el contorno de selección hace un fundido de
60 ms en cambios discretos (se omite al mantener pulsada una tecla).
La barra bajo la ruta aparece tras 180 ms de espera.
Al arrastrar, una línea ámbar anticipa la apertura de la carpeta. La barra
de una copia verificada muestra su progreso y cambia de color al pausar.

Al iniciar, IraFiles respeta la preferencia de animaciones de Windows.
Para cambiarla solo durante esta sesión, abre **Actions** con Ctrl + K,
escribe **animations** y elige **Turn off animations** o **Turn on animations**.
La selección, los avisos y el progreso de copia siguen visibles.

## Desarrollo con recarga automática

Desde PowerShell en la raíz del repositorio, ejecutar

```powershell
.\ui\build.ps1 -Watch
.\ui\build.ps1 -Watch -Folder .\src
```

El modo de desarrollo compila en debug y vigila `src/`, `ui/src/`,
`ui/build.rs`, `ira-files.png` y los manifiestos y archivos de bloqueo de Cargo. Tras guardar un cambio
que compila, reinicia la ventana desde la carpeta inicial. Las pestañas
y la selección se reinician. Si falla la compilación, la ventana
anterior sigue disponible. Pulsa Ctrl+C para terminar la vigilancia.

## Abrir la aplicación

Desde la raíz del repositorio en PowerShell, con Rust para MSVC x64,
Visual Studio Build Tools con C++ y el SDK de Windows instalados, ejecutar

```powershell
.\ui\build.ps1 -Run
.\ui\build.ps1 -Run -Folder .\src
```

El script localiza Visual Studio mediante vswhere. La primera compilación
descarga y compila GPUI. Sin `-Run` solo se compila. El ejecutable de
producción es `ui\target\release\irafiles-ui.exe` (subsistema Windows GUI,
sin consola). En compilación Windows, `ui/build.rs` convierte `ira-files.png`
en un icono multi-resolución (16 a 256 px) y lo incrusta solo en el binario
`irafiles-ui` como recurso `#1`; el logo no se muestra dentro de la interfaz.
El ejecutable admite una ruta inicial y restaura la sesión al abrir sin
argumentos. Si aún no hay sesión, usa la carpeta de trabajo. El parámetro
-Folder tiene prioridad.

### Integración con el Explorador de Windows

Desde la raíz, ejecuta en PowerShell con tu cuenta habitual.

```powershell
.\ui\build.ps1
.\ui\windows-integration.ps1 -Action Install
.\ui\windows-integration.ps1 -Action EnableDefault
.\ui\windows-integration.ps1 -Action Status
```

`Install` actualiza `%LOCALAPPDATA%\Programs\IraFiles\IraFiles.exe` y añade
**Abrir en IraFiles** al clic derecho de carpetas, unidades y fondo de una
carpeta. En Windows 11 está en **Mostrar más opciones**. Cierra las ventanas de
IraFiles antes de actualizar la instalación.

`EnableDefault` activa la apertura de carpetas y unidades con IraFiles.
También registra el comando de `Win+E` para abrir la carpeta de tu perfil.
Windows puede ignorar esa asociación al pulsar el atajo. Los cuadros **Abrir**
y **Guardar** y las carpetas virtuales siguen gestionados por Windows.
**Mostrar en carpeta** puede fallar cuando una aplicación pide al Explorador
seleccionar un archivo mediante `SHOpenFolderAndSelectItems`. En Windows 11
compilación 26300, la llamada devolvió `E_ABORT` con IraFiles predeterminado
y funcionó tras ejecutar `DisableDefault`.

```powershell
.\ui\windows-integration.ps1 -Action DisableDefault
.\ui\windows-integration.ps1 -Action RemoveIntegration
```

`DisableDefault` conserva el menú y restaura los valores anteriores de
apertura. `RemoveIntegration` retira también el menú y conserva la instalación
y la sesión. Tras activar la integración, `ui\tests\windows-integration.ps1`
comprueba la apertura mediante el Shell. Su opción `-VerifyRollback` retira
las asociaciones y las reactiva al terminar. `-NetworkFolder` permite probar
una carpeta UNC accesible.

En una consola de desarrollo x64 también se puede usar Cargo directamente.

```powershell
cargo run --release --locked --manifest-path ui/Cargo.toml -- .
cargo fmt --manifest-path ui/Cargo.toml --check
cargo clippy --locked --manifest-path ui/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path ui/Cargo.toml
```

## Manejo

Abre **Actions** con Ctrl + K. Escribe parte del nombre en inglés y pulsa
Intro para ejecutar la primera coincidencia. Escape cierra la paleta.
La barra inferior muestra el estado, la selección y los errores.

| Acción | Control |
|---|---|
| Abrir archivo o carpeta | Doble clic o Intro |
| Seleccionar, alternar o ampliar rango | Clic, Ctrl + clic, Mayús + clic, flechas, `Home`, `End`, `RePág`, `AvPág` |
| Seleccionar por rectángulo | Arrastrar desde márgenes o espacio vacío inferior |
| Seleccionar todo el listado filtrado | Ctrl + A |
| Abrir carpeta en otra pestaña o cerrar pestaña | Botón central sobre la carpeta, acceso lateral o pestaña |
| Atrás y adelante | Botones laterales o Alt + izquierda/derecha |
| Subir | Alt + arriba o Retroceso |
| Editar ruta absoluta, también UNC | Ctrl + L o Alt + D, Tab para completar carpeta, Intro |
| Abrir o soltar archivos en segmento de ruta | Clic o arrastrar sobre el segmento |
| Duplicar, cambiar, cerrar y recuperar pestaña | Ctrl + T, Ctrl + Tab / Ctrl + Mayús + Tab, Ctrl + 1..9, Ctrl + W, Ctrl + Mayús + T |
| Abrir nueva ventana (caché compartida) | Ctrl + Mayús + W |
| Mostrar u ocultar la barra lateral (con árbol de carpetas) | Ctrl + B (arrastrar el borde derecho para redimensionar) |
| Reordenar pestañas | Arrastrar una pestaña sobre otra |
| Mostrar dos pestañas a la vez | F6. Clic en la ruta del panel para activarlo |
| Filtrar el nivel actual | Escribir directamente o Ctrl + F |
| Indexar y buscar en el árbol actual | Ctrl + Mayús + F (admite `ext:`, `kind:`, `size:`, `modified:` y `*`/`?`) |
| Recargar carpeta y unidades | F5 (los discos USB se detectan automáticamente) |
| Copiar, cortar, pegar y duplicar archivos | Ctrl + C, Ctrl + X, Ctrl + V, Ctrl + D |
| Copiar la ruta activa | Ctrl + Mayús + C |
| Crear archivo o carpeta | Ctrl + N o Ctrl + Mayús + N |
| Renombrar selección (inline en 1 archivo, lote en 2+) | F2 |
| Deshacer o rehacer renombrados y movimientos entre paneles | Ctrl + Z o Ctrl + Y |
| Papelera directa o eliminación permanente confirmada | Supr o Mayús + Supr |
| Menú rápido, menú extendido, menú de Windows y propiedades | Clic derecho, Mayús + clic derecho, Mayús + F10 y Alt + Intro |
| Alternar vista previa derecha (con ZIP y metadatos) | Espacio o botón junto al filtro. Esc cierra el panel |

El editor escribe al final. Ctrl + A prepara el reemplazo completo.
El filtro local y el autocompletado ignoran el caso ASCII. La búsqueda
recursiva muestra 200 rutas por página con Previous y Next. Consulta las
notificaciones de Windows cada 450 ms. Si falla la vigilancia intenta un
índice temporal estático. Para guardar una instantánea usa **Rebuild and
replace saved search index** sobre una carpeta que no contenga la caché.
Cada raíz guarda su índice en %LOCALAPPDATA%\IraFiles\search-<clave>.idx.
Si aún no existe, la apertura intenta leer el antiguo search.idx.
**Search saved index** exige la misma raíz. Puede mostrar rutas antiguas.

**Live NTFS search with USN Journal** abre una búsqueda en vivo separada.
En NTFS compatible registra las referencias del árbol e invalida las ramas
afectadas por el diario. Este paso aumenta el coste al abrir el buscador.
El indicador USN confirma que está activo. Ante un fallo vuelve al escaneo
completo. No requiere activar el diario ni cambia el índice guardado.

## Análisis desde Ctrl + K

- **Analyze folder space** muestra hasta 500 elementos por tamaño lógico,
  con barras relativas al mayor. Los enlaces duros cuentan por ruta.
- **Find duplicate contents** compara archivos no vacíos del árbol por
  tamaño, CRC32 y contenido. Muestra hasta 500 rutas. No borra archivos.
- **Compare files** compara archivos directos de ambos paneles por contenido.
  **Copy all missing files** copia los ausentes del panel activo al otro.
  No recorre subcarpetas, sustituye archivos ni elimina diferencias.
  Ambas acciones trabajan con el flujo principal.
- **Sync tree to other pane** sincroniza en una dirección. Abre otra carpeta
  con F6 y elige el panel de origen. Se crean las subcarpetas ausentes,
  incluso vacías, y se encolan copias verificadas de archivos ausentes.
  Se omiten enlaces y destinos ocupados. No actualiza archivos distintos
  de igual nombre ni elimina elementos del otro panel. La preparación
  puede dejar directorios vacíos si falla. Usa árboles separados, estables
  y de confianza. Solo se conserva el flujo de datos principal.

## Archivos y transferencias

- Dentro de IraFiles, soltar sobre una carpeta, pestaña o panel mueve en el
  mismo volumen y copia entre volúmenes. Ctrl fuerza copia y Mayús fuerza
  movimiento. Mantener el puntero sobre una carpeta durante 750 ms la abre.
  Acercarse al borde desplaza el listado. Se aceptan rutas externas.
- Para enviar archivos a otra aplicación, arrastra la selección fuera de la
  ventana sin pulsar Alt. Windows ofrece solo copia. Esc cancela el gesto.
  Al arrastrar un archivo sin seleccionar, se resalta ese archivo. Si ya
  estaba seleccionado, se conserva el grupo y se muestra el número de elementos.
  Si vuelves a la ventana tras salir, se mantiene la oferta de solo copia.
  Soltar sobre la propia carpeta de origen en ese caso no crea duplicados.
  El destino decide si acepta carpetas, formatos y tamaños. Recibe las rutas
  originales, así que suelta los archivos solo en aplicaciones de confianza.
- Windows gestiona las transferencias ordinarias, los conflictos y las
  opciones disponibles para omitir, reemplazar o conservar ambas copias.
  La papelera depende de la unidad. Revisar las advertencias de Windows.
- **Verified copy** copia archivos regulares al otro panel sin sobrescribir.
  Verifica byte a byte el flujo principal. Omite marcas de tiempo, permisos
  y flujos alternativos, incluida la información de procedencia de Internet.
  Usar solo para datos de confianza. Los lotes se ejecutan en orden y
  admiten pausa, reanudación y cancelación. En serie se indica velocidad
  y fase. En paralelo se cuentan archivos terminados, hasta cuatro copias
  simultáneas en SSD y dos en red. Los registros de reanudación se guardan
  por archivo. Los lotes antiguos se recuperan en serie.
  Cancelar deja intactos los archivos ya publicados.
  El lote activo guarda sus rutas en %LOCALAPPDATA%\IraFiles\transfers.
  Tras un error o cierre inesperado, abre los mismos paneles con el mismo
  origen activo y elige **Retry interrupted copies** para recuperar un lote.
  Si hay un temporal con registro, comprueba la identidad de origen y
  temporal, compara el prefijo guardado y continúa desde su longitud real.
  Antes de publicar comprueba de nuevo todo el flujo. Una discrepancia
  detiene el reintento. Los archivos aún no iniciados se leen desde cero.
  Cancelar de forma explícita descarta el temporal de la copia activa.
  Omite destinos ocupados sin comprobar su contenido. No recupera lotes
  en espera. Pueden quedar archivos temporales tras un cierre forzado.
- F2 conserva la extensión. Para varios archivos, usar por ejemplo
  **Foto-{n}-{name}** o **^IMG_ => Viaje_** para sustituir mediante regex.
  F2 muestra los primeros 100 nombres previstos. Se comprueban todos los
  destinos antes de empezar. **Move selected files** mueve archivos
  regulares al otro panel en el mismo volumen. Ctrl + Z/Y comprueba la
  identidad de cada origen y conserva los pasos pendientes si hay un error.
  Al cerrar normalmente se guardan hasta 50 lotes por pila en session.json.
  El historial es global, incluso al abrir con una ruta explícita.
  No se deshacen operaciones del Shell.
- **Compress ZIP** crea un archivo nuevo. **Extract ZIP** toma el primer
  archivo seleccionado y crea una carpeta con sufijo .extracted. Se
  rechazan enlaces y rutas no válidas. Trabajar en carpetas de confianza
  con espacio suficiente. El límite por ZIP es de 100.000 entradas y 16 GiB extraídos.
- Ctrl + V también guarda imágenes compatibles con la extensión correspondiente.
  **Open with** abre el selector de Windows. **Terminal here** abre PowerShell.

## Vista y sesión

En Actions se eligen List, Grid o Details, tamaño de iconos, extensiones,
ocultos, orden por fecha de modificación o extensión y ancho y posición de
las columnas Type y Size.
Grid pide miniaturas a Windows para las filas visibles.
**Sort by natural name** ordena grupos de cifras por valor. En la vista
predeterminada pueden aparecer filas provisionales durante la lectura.
La selección espera al listado definitivo. Al mantener el puntero 150 ms
sobre una carpeta local apta, IraFiles puede anticipar su lectura.

### Vista previa derecha

Selecciona un archivo y pulsa **Espacio**. El panel sigue la selección con
las flechas o el ratón y permite desplazarse por el documento. **Esc**, la
cruz o **Espacio** lo cierran. Mientras está abierto, la lista oculta las
columnas de tipo y tamaño para dejar sitio a los nombres.

![Markdown y código en el panel derecho](preview-markdown.png)

Markdown muestra títulos, listas, citas, énfasis y bloques de código. Los
lenguajes reconocidos tienen resaltado de sintaxis. El visor no modifica
los archivos, ejecuta HTML ni descarga recursos externos. El texto se limita
a los primeros 64 KiB. Las líneas de más de 2048 bytes desactivan el
resaltado del bloque. También se muestran imágenes, la primera página de
un PDF u ocho fotogramas sin audio según los códecs disponibles.

El botón Favorite añade o retira la carpeta actual. Las pestañas, el
panel secundario, los favoritos y el historial de renombrados y movimientos se guardan en
%LOCALAPPDATA%\IraFiles\session.json al cerrar. Las vistas y el
desplazamiento se recuerdan por carpeta dentro de cada pestaña durante
la sesión. El archivo de sesión contiene rutas locales sin cifrar.
