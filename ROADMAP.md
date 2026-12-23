# Plan de desarrollo de IraFiles

El objetivo inmediato es medir y mejorar el recorrido de directorios en
Windows sin perder precisión ni exigir permisos de administrador. El alcance
y los contratos están en [ARCHITECTURE.md](ARCHITECTURE.md).

Listados progresivos, orden natural opcional y vigilancia compartida disponibles. Falta validar la latencia con un millón de entradas y sobre SMB.

Búsqueda guardada por raíz y paginación con comodines disponibles. La lectura mapeada queda en el banco interactivo.

Implementados los límites de concurrencia por medio en la copia verificada. Medidos lotes pequeños en SSD. Pendientes archivos grandes, HDD y SMB.

## 0.1 Arquitectura inicial · documentada

Ya existen el listado de un nivel, la consola, pruebas de integración y una medición
del listado completo. La arquitectura describe cómo conservar ese comportamiento
al añadir lectura progresiva. Los demás componentes siguen en diseño.

## 0.2 Modelo de memoria · medido en memoria sintética

- [x] Medir cuánto ocupan las entradas actuales con rutas cortas y largas.
- [x] Comparar la representación actual con una raíz compartida y nombres
  nativos. Incluir nombres Unicode, archivos vacíos y carpetas profundas.
- [x] Medir por separado el coste de reconstruir todas las rutas y el de
  consumir únicamente nombres y tipos.

**Decisión.** Usar nombres nativos con raíz compartida para el recorrido
progresivo. Véanse las [mediciones y límites](MEMORY.md). El índice persistente
se decidirá en la fase 2.

## 0.3 Benchmarks reproducibles · referencia con calentamiento completada

[Procedimiento y resultados](benchmarks/README.md) para el motor de la
revisión `158fcc5`. El escenario de caché fría queda sin medir.

- [x] Medir apertura, recorrido básico y tamaños con la biblioteca estándar,
  y listado ordenado con rutas mediante IraFiles.
- [x] Registrar entorno, distribución de entradas, repeticiones y caché.
- [x] Separar el perfil de asignaciones de la medición temporal y registrar
  el tiempo de CPU acumulado en Windows.
- [x] Validar el listado contra datos conocidos fuera del cronómetro.
- [x] Probar la limpieza de datos temporales y conservar archivos inesperados.
- [x] Calcular en Rust media, desviación muestral, percentiles e intervalo
  para la mediana. Conservar históricos por revisión y comparar las series
  completas con los CSV de referencia sin depender de scripts externos.

## 1.0 Escáner de solo lectura · integrado en Windows

- [x] Comparar el iterador progresivo de IraFiles con las referencias equivalentes.

- [x] Implementar el iterador con `std::fs`, detalle opcional y parada anticipada.
- [x] Adaptar `list` sin cambiar su salida ni su tratamiento de errores.
- [x] Comparar ambos listados por parejas y [medir por separado](benchmarks/README.md)
  la enumeración, la construcción de rutas y la ordenación.
- [x] Ordenar por tipo y nombre nativo, comprobar equivalencia y medir
  tiempos y asignaciones al construir las rutas después de ordenar.
- [x] Probar filtros, lotes, carpetas vacías, rutas inexistentes, errores
  simulados de acceso y cambios durante la lectura.
- [x] Verificar acceso denegado real, uniones NTFS y liberación de recursos en Windows.
- [x] Integrar la lectura NT de 4 a 32 KiB con alternativa estándar y
  cancelación entre entradas. Probar errores parciales y nombres UTF-16.
- [x] Medir en caliente entre 100 y un millón de entradas, incluidas
  cargas de nombres largos y carpetas con predominio de directorios.
- [ ] Verificar enlaces simbólicos en un entorno que permita crearlos.
- [x] Comparar con `FindFirstFileExW` y valorar `NtQueryDirectoryFile` solo
  si el perfil muestra que la enumeración sigue limitando el rendimiento.

**Criterio de cierre.** Verificar equivalencia del listado, liberación de
recursos al cancelar y funcionamiento sin elevación. Publicar en el repositorio
las mediciones antes y después, incluidas las regresiones.

## Estado de las fases posteriores

Las fases 2 a 4 cuentan con índice por raíz o volumen, consulta
progresiva, avisos de directorio y reconciliación por sondeo. Se probaron árboles conocidos,
enlaces duros, ciclos por unión NTFS, permisos y recuperación tras pérdida
de eventos. Queda medir MFT y comparar el coste del modo USN con el escaneo completo.
El motor no necesita leer el volumen en bruto.

La fase 5 implementa copias verificadas del flujo principal, movimientos
en un volumen, cambio de nombre y eliminación sin recursión. Se comprobaron
cancelación, conflictos durante la copia y restauración por movimiento.
La copia ajusta memoria al tamaño y comprueba la longitud verificada.
Quedan fuera la recuperación automática tras un cierre abrupto y la copia
de árboles y atributos de seguridad.

| Fase | Entrega | Cómo comprobarla |
|---|---|---|
| 2.0 | Índice por volumen y evaluación de MFT | Comparar cobertura con un árbol conocido, probar enlaces duros y reconstruir un índice dañado. |
| 3.0 | Búsqueda por nombre, extensión, tamaño y fecha | Comparar con un recorrido de referencia y medir primer resultado y consulta completa. |
| 4.0 | Monitorización, invalidación de caché y evaluación de USN Journal | Simular pérdida de eventos y comprobar que el índice vuelve a coincidir con el disco. |
| 5.0 | Copiar, mover, renombrar y eliminar | Probar conflictos, interrupciones y recuperación en datos desechables. Verificar el contenido de las copias. |
| 6.0 | Optimización según los perfiles obtenidos | Medir el efecto de cada cambio por separado y conservar una referencia reproducible. |

La fase 6 incluye crecimiento del búfer NT según ocupación,
comparación con Win32, reserva de capacidad y agrupación
previa. En Windows el escáner intenta primero `NtQueryDirectoryFile` y
mantiene disponible la implementación estándar. Se ha medido SSE2 en
búsqueda de nombres. Falta certificar el rendimiento en frío y en red.
Los [resultados](benchmarks/README.md) incluyen regresiones y alcance.

## Ampliación del motor sin interfaz

| Fase | Entregado | Comprobación pendiente |
|---|---|---|
| 7 | Índice por bloques, CRC incremental y publicación por temporal con cancelación | Simular corte de corriente y medir lectura en frío |
| 8 | Avisos, actualización selectiva por ramas, USN V2 con invalidación por referencia y prueba real sin elevación | Validar rotación real y medir alta frecuencia de cambios |
| 9 | Enumeración opcional de MFT por páginas | Medir en volumen de pruebas con permisos y enlaces duros antes de integrarla |
| 10 | Prefijos binarios, comodines y filtros cancelables en segundo plano | Comparar búsquedas equivalentes con Windows Search |
| 11 | Nombres compactados, cachés limitadas y memoria residente medida con 32 vistas | Medir árboles con rutas largas y carpetas distintas |
| 12 | Colas aisladas, arranque diferido, miniaturas y SSE2 medido para nombres cortos | Probar SMB con latencia y desconexiones y medir proveedores |

La comparación actual mide una API Win32 y operaciones propias. Los tiempos
del Explorador completo, sus menús y sus pestañas siguen sin medirse.

## Objetivos experimentales

Son hipótesis para orientar las mediciones. Se revisarán tras obtener
una referencia reproducible en el equipo de prueba.

| Métrica | Meta inicial | Condiciones |
|---|---:|---|
| Mediana hasta la primera entrada | < 1 ms | Carpeta local de 10.000 entradas, modo básico, con calentamiento |
| Mediana hasta el primer resultado | < 5 ms | Índice en memoria de un millón de entradas y consultas con coincidencias |
| Memoria media por entrada indexada | < 100 bytes | Índice estable, incluidos nombres y estructuras auxiliares |

Registrar también el p95 de las latencias. Las mediciones del motor se
mantienen separadas de la interfaz gráfica.

## Aplicación de escritorio

La [aplicación GPUI](ui/README.md) compila como ejecutable Windows GUI
(`ui\target\release\irafiles-ui.exe`) con `ira-files.png` incrustado solo
como icono del ejecutable (no en la interfaz). Integra la selección múltiple, pestañas
y doble panel, arrastre, filtros e índice recursivo bajo demanda, vistas
virtualizadas, miniaturas, vista previa, vigilancia, paleta y sesión local.
El arrastre saliente ofrece solo copia al salir de la ventana, sin Alt.
El clic derecho abre un menú rápido en filas, fondo y barra lateral.
El menú completo de **More options...** se prepara en segundo plano
mientras está abierto el menú rápido.
El receptor OLE propio permite volver a la ventana tras salir. Probado con
datos sintéticos. Falta verificar la entrega a VS Code, ChatGPT, navegador y Explorador.
Grafito es el tema inicial. Queda medir el coste gráfico frente a Marfil.
La cabecera de dos filas agrupa navegación y filtro. Las acciones
secundarias siguen disponibles en Ctrl + K, también en doble panel.
Espacio alterna el panel derecho de vista previa con Markdown formateado,
resaltado de sintaxis y contenido multimedia.
Incluye creación, renombrado por lotes con historial, ZIP, comandos del
Shell y copia verificada entre paneles.

Disponible la [integración por usuario](ui/README.md#integración-con-el-explorador-de-windows)
con **Abrir en IraFiles** en **Mostrar más opciones**, apertura predeterminada
de carpetas y unidades, reasignación de `Win+E` y restauración del registro.
El menú principal de Windows 11 requiere una extensión con identidad de paquete.

La interfaz incorpora transiciones breves, controles adaptados a ventanas
estrechas y caché de navegación. Se midió el despacho de teclas con
una ventana visible y 1.000 entradas. Véanse las [mediciones](benchmarks/README.md).

Integrados el historial de renombrados y movimientos con identidad,
la cola de copia verificada con reintento manual, las cuotas ZIP, las búsquedas
paginadas y las instantáneas explícitas. La paleta incluye análisis de espacio,
duplicados, comparación y copia de archivos ausentes del nivel actual.

El modo USN en vivo actualiza ramas por referencia en NTFS. La sincronización
recursiva crea carpetas y copia archivos ausentes al otro panel. Un lote
interrumpido puede reanudar su archivo tras comparar el prefijo guardado.
Se probó una terminación de proceso. El medidor de ventana registra GPU
3D y cambios visibles durante desplazamiento y apertura de la paleta.

Validada la sincronización por SMB 3.1.1 local. Se simularon cambio de
diario, cursor caducado, pérdida de bloques y registro truncado.
Pendientes rotación real, pérdida de alimentación, varias instancias y
desconexión SMB entre equipos. Repetir la medición a otras escalas y contrastar
los cambios visibles con eventos de presentación cuando haya permisos.
