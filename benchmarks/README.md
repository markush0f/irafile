# Referencia de rendimiento de IraFiles

Medición del 16 de diciembre de 2026 con el motor de `158fcc5` y el
[banco de pruebas](../benches/engine.rs) de la fase 0.3. Windows 10.0.26300,
Intel Core i5-12400F, SSD NVMe, volumen C con NTFS, Rust 1.94.1 y perfil
optimizado de Cargo. Las pruebas tienen calentamiento. No medimos caché fría.

## Resultados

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
