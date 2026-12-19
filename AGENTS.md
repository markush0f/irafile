# IraFiles

Estas instrucciones se aplican a todo el repositorio. Responde en español.

## Inicio automático de cada sesión

Desde el primer turno, sin esperar una petición del usuario, sigue estos pasos
salvo indicación suya en contrario.

1. Lee las versiones locales de [Ponytail](.agents/skills/ponytail/SKILL.md)
   y [Caveman](.agents/skills/caveman/SKILL.md). Aplica Ponytail en modo
   `full` al programar y revisar. Usa Caveman para responder en español
   con la conclusión primero. Conserva los riesgos, las garantías de integridad
   y los resultados de validación.
2. Usa `ctx_resume` de Context Mode una vez al inicio. Si ya se ejecutó,
   aprovecha el resumen. Usa `ctx_execute` para analizar salidas extensas
   y `ctx_search` para recuperar detalles.
3. Usa [RTK](RTK.md) en los comandos compatibles. En las comprobaciones
   iniciales invoca RTK directamente, incluso si el hook aún no está activo.
   Si falta alguna herramienta, continúa con los recursos disponibles
   e indica la limitación.

## Continuidad entre sesiones

Al comenzar una sesión en este repositorio

1. Lee [STATUS.md](STATUS.md) para localizar la tarea pendiente y las limitaciones.
2. Consulta [ROADMAP.md](ROADMAP.md) y [ARCHITECTURE.md](ARCHITECTURE.md)
   para comprobar el alcance y los criterios de cierre.
3. Ejecuta `rtk git status --short --branch` y `rtk git log -5 --oneline`. Revisa los
   cambios locales antes de editar. Si el resumen está desactualizado, contrástalo
   con el código y Git sin sobrescribir trabajo ajeno.
4. Da prioridad al encargo actual. Si el usuario pide continuar, retoma el
   primer paso pendiente que siga siendo aplicable.

Al cerrar una tarea que introduzca cambios

1. Ejecuta las validaciones pertinentes y revisa el diff.
2. Actualiza los Markdown afectados y deja en `STATUS.md` la fase actual,
   las decisiones y sus motivos, pruebas ejecutadas, limitaciones, cambios
   pendientes y el siguiente paso verificable. Sustituye la información obsoleta.
3. Si vas a hacer un commit, incluye los documentos correspondientes y
   comprueba después el estado de Git. Usa Git para consultar el historial
   completo y el estado actual del árbol de trabajo.

## Alcance

IraFiles es un motor de gestión de archivos en Rust para Windows, con NTFS
como primer objetivo. Prioriza la integridad de los datos, la latencia y el
consumo de recursos. Mantén el motor independiente de cualquier interfaz gráfica.

- Si el usuario pide discutir o planificar, limita la respuesta al diseño.
  No modifiques archivos ni ejecutes pruebas que generen datos en ese caso.
- La primera etapa consiste en medir el listado de directorios y mejorar
  el escáner de solo lectura. Quedan para etapas posteriores la indexación,
  la búsqueda y las operaciones de escritura.
- Trata MFT, USN Journal, SIMD y paralelismo como opciones que requieren
  mediciones. Conserva una vía funcional sin privilegios de administrador.

## Código

- En cada cambio revisa y actualiza los Markdown afectados en la misma
  entrega. Mantén sincronizados los contratos en ARCHITECTURE.md, el estado
  en ROADMAP.md y los comandos y métodos en benchmarks/README.md. Actualiza
  MEMORY.md si cambia el experimento de memoria.

- Escribe todo el código en inglés, incluidos identificadores, comentarios,
  documentación de la API, pruebas, mensajes y ejemplos. Conserva los datos
  Unicode necesarios para las pruebas. Responde y redacta los documentos
  Markdown del proyecto en español.
- Documenta los contratos públicos y comenta las decisiones
  difíciles de deducir, especialmente las que afectan a rendimiento, errores
  o seguridad. Evita repetir lo que ya expresa el código.

- Mantén la lógica reutilizable en la biblioteca de Rust. Reserva el binario
  para invocarla desde la terminal y presentar resultados.
- Empieza con la biblioteca estándar. Justifica las dependencias nuevas por
  funcionalidad, seguridad o resultados medidos.
- Conserva las rutas en tipos nativos como Path, PathBuf y OsString. Limita
  las conversiones con pérdida a la presentación.
- Aísla las llamadas específicas de Windows. Documenta las condiciones de
  seguridad de cada bloque unsafe y prueba las rutas de error.
- Distingue los errores de acceso de las carpetas vacías. Si un recorrido
  devuelve resultados parciales, permite que el consumidor detecte los errores.
- Evita seguir enlaces y puntos de reanálisis por defecto en recorridos
  recursivos. Prevé ciclos y salidas del árbol solicitado.

## Rendimiento

Mantén la medición, las estadísticas y la comparación en Rust. Ejecuta el
análisis fuera de los intervalos medidos. Conserva los CSV de referencia
al generar históricos. Si cambia el método, explica qué sigue siendo comparable.

Para comparar cambios, ejecuta la misma carga antes y después en modo release.
Usa una carpeta estable y registra el número de entradas, el tipo de unidad,
el estado de la caché, las repeticiones, la mediana y el percentil 95.
Indica qué datos se desconocen.

Separa el tiempo hasta la primera entrada del tiempo de recorrido completo.
Compara operaciones equivalentes en ordenación, metadatos y construcción de
rutas. Excluye la impresión en consola del intervalo medido. Distingue los
objetivos de las mediciones y señala cualquier regresión.

## Validación

Añade pruebas de regresión al corregir fallos y cubre los comportamientos
nuevos. Agrupa las pruebas de integración de la API pública en `tests/` y
las unitarias junto al módulo que prueban mediante `#[cfg(test)]`. Las
pruebas de rendimiento se ejecutan por separado de las de corrección.

Desde la raíz, tras modificar código Rust, ejecuta los comandos pertinentes.

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench --bench engine
cargo bench --bench engine --features profile-memory
cargo run --release --example bench -- .\src
```

El ejemplo sobre src comprueba que la medición funciona. Para evaluar velocidad,
usa una carga representativa. Aísla los datos sintéticos en un directorio
temporal único y limpia solo los archivos creados por la prueba. Nunca uses
archivos personales para probar operaciones destructivas.

## Git

Revisa el estado y el diff antes de confirmar cambios. Conserva Cargo.lock
en el repositorio. Excluye target, las rutas locales de Visual Studio en
.cargo/config.toml y los datos temporales de las pruebas.

@RTK.md
