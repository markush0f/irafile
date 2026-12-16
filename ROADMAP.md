# Plan de desarrollo de IraFiles

El objetivo inmediato es medir y mejorar el recorrido de directorios en
Windows sin perder precisión ni exigir permisos de administrador. El alcance
y los contratos están en [ARCHITECTURE.md](ARCHITECTURE.md).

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

## 0.3 Benchmarks reproducibles

Siguiente paso del proyecto.

El [ejemplo actual](examples/bench.rs) hace una pasada de calentamiento y
31 mediciones. Comprueba el recuento y muestra mediana y p95. Para comprobar
que funciona desde la raíz del proyecto, ejecutar en PowerShell

```powershell
cargo run --release --example bench -- .\src
```

La carpeta de código solo sirve como prueba rápida. Preparar las siguientes
cargas en un entorno temporal aislado, fuera del intervalo medido.

| Carga | Qué permite evaluar |
|---|---|
| 0, 100 y 1.000 entradas reales | Coste de abrir una carpeta y latencia habitual |
| 10.000 y 100.000 entradas reales | Escalado, ordenación y memoria máxima |
| 1.000.000 de registros en memoria | Coste del modelo de datos sin atribuir tiempos al disco |

- [ ] Separar apertura hasta primera entrada, recorrido básico completo,
  recorrido con tamaños y listado ordenado con rutas. Para carpetas vacías,
  medir el tiempo hasta detectar el fin.
- [ ] Registrar revisión, Windows, Rust, CPU, unidad, sistema de archivos,
  distribución de nombres y tipos, repeticiones y estado de caché. Marcar
  como desconocido lo que no se pueda verificar.
- [ ] Medir en release sin impresión. Separar pruebas con calentamiento de
  las de caché fría y recoger CPU, memoria y asignaciones en pasadas de perfilado.
- [ ] Verificar el contenido contra un conjunto conocido fuera del cronómetro.
  Comprobar nombres, tipos, tamaños y orden cuando el contrato lo exija.
- [ ] Eliminar solo los datos temporales creados por la prueba.

**Criterio de cierre.** Otra ejecución debe poder reproducir las cargas y
comparar resultados contra la referencia. Incorporar las métricas progresivas
en cuanto exista el primer prototipo de la fase 1.

## 1.0 Escáner de solo lectura

- [ ] Implementar el iterador con `std::fs`, detalle opcional y parada anticipada.
- [ ] Adaptar `list` sin cambiar su salida ni su tratamiento de errores.
- [ ] Probar filtros, lotes, carpetas vacías, rutas inexistentes, permisos,
  enlaces y cambios durante la lectura.
- [ ] Comparar con `FindFirstFileExW` y valorar `NtQueryDirectoryFile` solo
  si el perfil muestra que la enumeración sigue limitando el rendimiento.

**Criterio de cierre.** Verificar equivalencia del listado, liberación de
recursos al cancelar y funcionamiento sin elevación. Publicar en el repositorio
las mediciones antes y después, incluidas las regresiones.

## Fases posteriores

| Fase | Entrega | Cómo comprobarla |
|---|---|---|
| 2.0 | Índice por volumen y evaluación de MFT | Comparar cobertura con un árbol conocido, probar enlaces duros y reconstruir un índice dañado. |
| 3.0 | Búsqueda por nombre, extensión, tamaño y fecha | Comparar con un recorrido de referencia y medir primer resultado y consulta completa. |
| 4.0 | Monitorización, invalidación de caché y evaluación de USN Journal | Simular pérdida de eventos y comprobar que el índice vuelve a coincidir con el disco. |
| 5.0 | Copiar, mover, renombrar y eliminar | Probar conflictos, interrupciones y recuperación en datos desechables. Verificar el contenido de las copias. |
| 6.0 | Optimización según los perfiles obtenidos | Medir el efecto de cada cambio por separado y conservar una referencia reproducible. |

## Objetivos experimentales

Son hipótesis para orientar las mediciones. Se revisarán tras obtener
una referencia reproducible en el equipo de prueba.

| Métrica | Meta inicial | Condiciones |
|---|---:|---|
| Mediana hasta la primera entrada | < 1 ms | Carpeta local de 10.000 entradas, modo básico, con calentamiento |
| Mediana hasta el primer resultado | < 5 ms | Índice en memoria de un millón de entradas y consultas con coincidencias |
| Memoria media por entrada indexada | < 100 bytes | Índice estable, incluidos nombres y estructuras auxiliares |

Registrar también el p95 de las latencias. Mantener la interfaz gráfica
fuera de estas fases.
