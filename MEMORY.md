# Fase 0.2 · Memoria del escáner

En el explorador, `Folder` almacena una raíz, un bloque de nombres nativos con posiciones de 32 bits y dos vectores de metadatos. `entry` e `iter` prestan los nombres. `entries` materializa todas las rutas una vez y la caché estima ese coste desde el principio. Las vistas provisionales copian solo el prefijo leído. El banco de asignaciones del escáner sigue midiendo otra capa. Para comparar memoria del proceso completo, ver [medición de ventanas](benchmarks/README.md).

**Decisión para V1.** Guardar una sola raíz por recorrido y entregar nombre
nativo y tipo por entrada, con tamaño opcional. Para quien necesite el
listado completo, ordenar los nombres y sustituirlos por sus rutas en el
mismo vector. El [diagnóstico de ordenación](benchmarks/README.md) mide
el listado real. Las cifras de abajo corresponden al experimento sintético.

## Memoria del proceso y vistas compartidas

En la [prueba de 31 procesos](benchmarks/2026-12-16/resident.csv) con
10.000 entradas, las medianas en bytes fueron las siguientes.

| Estado acumulado | Conjunto residente | Memoria privada comprometida |
|---|---:|---:|
| Antes de crear el motor | 8.863.744 | 1.650.688 |
| Tras la primera entrada | 9.019.392 | 1.744.896 |
| Una vista completa | 10.829.824 | 3.854.336 |
| 32 vistas de la misma raíz | 10.829.824 | 3.854.336 |
| Vistas más índice recursivo | 11.223.040 | 4.243.456 |

El ejecutable de medición, las bibliotecas y los hilos están incluidos.
WorkingSetSize mide páginas residentes, algunas compartidas. PrivateUsage
mide compromiso privado, incluidas páginas que pueden estar fuera de RAM.
Las vistas comparten la misma asignación según Arc::ptr_eq. Que coincidan
las medianas no implica coste cero por referencia ni permite extrapolar a
32 carpetas distintas. El procedimiento figura en [benchmarks](benchmarks/README.md).

## Enumeración NT de un millón de entradas

El lector de la serie original reservaba 4 KiB al abrir y 32 KiB al solicitar
el siguiente lote. Ahora exige una ocupación mínima del 75 % para crecer.
En carpetas vacías la [serie inicial](benchmarks/2026-12-16/sparse-before-memory.csv)
registró tres llamadas y 32.768 bytes de pico. La [nueva serie](benchmarks/2026-12-16/sparse-after-memory.csv)
registró dos llamadas y 4.096 bytes. Con 100 entradas la lectura con
tamaños mantuvo 32.788 bytes. El millón no se repitió para este ajuste.

El [perfil de asignaciones](benchmarks/2026-12-16/million-allocations.csv)
registró 32.788 bytes de pico adicional durante el recorrido sin ordenar
frente a 364 del lector estándar. Se mide el asignador Rust y se excluyen
los búferes del sistema. Ambos listados completos alcanzaron 133.220.274
bytes de pico. Los nombres sobreviven al iterador sin retener su búfer.

## Copia verificada

El pico adicional del asignador pasó de 524.752 a 1.166 bytes con un
archivo vacío y a 8.656 bytes con 4 KiB de datos. Para archivos de 256 KiB
o mayores se mantiene en 524.752 bytes. Se incluye el trabajo de rutas,
temporal y publicación. La preparación de la muestra y su lectura de
control quedan fuera del contador. Véanse las [series de copia](benchmarks/README.md).

## Persistencia por bloques

Se usó el contador de asignaciones de Rust con 100.000 nombres sintéticos
y una caché de aproximadamente 4,95 MB. Las cifras excluyen el índice
de origen y la caché del sistema. [Control](benchmarks/2026-12-16/cache-control.csv)
y [confirmación](benchmarks/2026-12-16/cache-confirm.csv) con el mismo banco.

| Operación | Pico inicial | Pico por bloques | Retenido al terminar |
|---|---:|---:|---:|
| Guardar | 7.471.407 B | 66.863 B | 0 B |
| Leer | 9.700.113 B | 4.815.580 B | 4.750.044 B |

El guardado evita una copia completa y la lectura solo suma 65.536 bytes al
índice retenido con estos nombres. Las llamadas al asignador para guardar
bajaron de 32 a 13. La serie real de un millón de nombres es anterior a
la persistencia por bloques.

## Actualización por ramas

Durante una actualización selectiva conviven las dos vistas, una tabla
temporal de cuatro bytes por fila anterior y un vector de posiciones de
filas recién leídas. La capacidad inicial replica el tamaño anterior.
Se añaden hasta 65 identificadores de notificación por árbol. El perfil
residente anterior corresponde al motor sin seguimiento selectivo.

## Índice real de un millón de entradas

La [primera ejecución](benchmarks/2026-12-16/scale.csv) del 16 de diciembre
de 2026 usó `--scale --full` con un millón
de entradas en NTFS, incluidas 100.000 carpetas vacías. La construcción
registró 2.550.047 llamadas al asignador, 88.750.062 bytes retenidos y
101.502.230 bytes de pico adicional. Los **88,75 bytes por nombre** incluyen
la raíz, los registros, sus nombres propios, la capacidad y el vector de
posiciones para búsqueda binaria. Cumple la meta de menos de 100 bytes
retenidos en esta distribución de nombres cortos. El pico la supera.

Estas cifras excluyen memoria interna del sistema y del asignador. Una
reconciliación puede retener dos índices simultáneamente. Nombres largos,
permisos parciales y árboles de otra forma pueden cambiar los resultados.
El experimento sintético anterior sigue siendo un control independiente.

La [segunda serie](benchmarks/2026-12-16/packed-scale.csv) conserva la
carga y guarda los nombres juntos con posiciones de 32 bits. Se midieron
47.500.062 bytes retenidos (47,50 por entrada, un 46,5 % menos) y un pico
de 62.732.134 bytes durante la construcción. Las llamadas al asignador
subieron a 2.550.069. Abrir la copia persistente requirió siete llamadas
y alcanzó 97.000.149 bytes de pico al convivir el archivo con la vista.

El presupuesto de `Engine` cubre capacidades de rutas y vectores de
listados. Las miniaturas añaden hasta la mitad de ese presupuesto en
píxeles. Quedan fuera claves, estructuras de control, hilos, tareas en
curso, vistas en manos del consumidor e índices independientes.

## Resultados para 10.000 entradas

| Raíz | Representación | Bytes por entrada | Reservas y redimensionamientos | Pico adicional en bytes |
|---|---|---:|---:|---:|
| 4 bytes | Ruta completa | 72,50 | 30.001 | 725.000 |
| 4 bytes | Raíz compartida | 67,50 | 10.002 | 675.004 |
| 220 bytes | Ruta completa | 496,00 | 20.001 | 4.960.000 |
| 220 bytes | Raíz compartida | 67,52 | 10.002 | 675.220 |

El ahorro fue del 6,9 % con la raíz corta y del 86,4 % con la profunda.
Al conservar el vector compacto y reconstruir además todas las rutas
profundas se suman 4.960.000 bytes, hasta 5.635.220 bytes entre ambos.
Consumir nombres y tipos no requirió reservas adicionales en ningún caso.

### Tiempo por conjunto en microsegundos

Cada celda indica mediana / p95. Las dos últimas columnas describen la
longitud de la raíz en bytes de la representación interna.

| Operación | 4 bytes | 220 bytes |
|---|---:|---:|
| Construir rutas completas desde los datos de entrada | 2892 / 3431 | 3934 / 5537 |
| Copiar nombres y raíz compartida | 465 / 1048 | 565 / 938 |
| Obtener nombre y tipo desde las rutas | 228 / 326 | 432 / 820 |
| Obtener nombre y tipo desde los nombres guardados | 4,9 / 5,2 | 7,9 / 39,7 |
| Reconstruir todas las rutas desde la copia compacta | 2922 / 4307 | 2333 / 3452 |

Construir y reconstruir rutas ejecuta la misma función sobre colecciones
equivalentes. La diferencia entre ambas filas muestra variabilidad entre
pasadas. La lectura entrega referencias a `black_box` sin procesar el texto.
Los tiempos excluyen la destrucción del resultado, la ordenación y el disco.
El rendimiento real del explorador queda por medir.

## Reproducción

```powershell
cargo run --release --example memory
cargo run --release --example memory --features profile-memory
```

Entorno de referencia del 16 de diciembre de 2026 con Rust 1.94.1, Windows
10.0.26300 e Intel Core i5-12400F. El [ejemplo](examples/memory/main.rs)
genera datos en RAM, con 2.000 directorios, 2.000 archivos vacíos y 6.000
archivos con tamaño positivo. Alterna nombres ASCII, acentuados, japoneses
y con emoji. La raíz profunda añade 24 segmentos. Verifica los datos antes
de medir. La unidad y la caché del sistema de archivos no intervienen.

La primera ejecución calienta una vez cada operación y mide 31 repeticiones.
La segunda utiliza un [contador](benches/common/counter.rs) en un solo hilo
y toma una muestra por operación. Cuenta bytes solicitados al asignador
por encima de la base previa. El pico coincidió con los bytes retenidos al
devolver el resultado. Excluye la fuente sintética, la pila, la sobrecarga
interna del asignador y los posibles picos internos de una reasignación.
El proceso puede consumir más RAM que la cifra indicada.
