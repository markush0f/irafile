# IraFiles · Estado al 16 de diciembre de 2026

**Fase 0.3 completada con caché caliente. La siguiente tarea es implementar
el iterador de solo lectura del Scanner V1.** La biblioteca actual solo ofrece
el listado completo y ordenado mediante [list](src/lib.rs).

## Por dónde continuar

1. Añadir en `tests/scan.rs` pruebas para carpeta vacía, ruta inexistente,
   nombres Unicode, archivos de cero bytes y parada tras la primera entrada.
   Comprobar el contenido sin asumir el orden del sistema de archivos.
2. Implementar `scan` con `std::fs::read_dir` según el
   [contrato del escáner](ARCHITECTURE.md). Devolver errores de apertura al
   crear el iterador y errores de lectura al consumirlo. Ofrecer nombre y tipo
   con tamaños opcionales. Soltar el iterador debe liberar el recorrido.
3. Adaptar `list` conservando las garantías de [sus pruebas](tests/list.rs).
   Comparar el iterador con las operaciones equivalentes de la biblioteca
   estándar y revisar los criterios restantes del [plan](ROADMAP.md).

## Decisiones vigentes

- Usar Rust y la biblioteca estándar como punto de partida. La raíz compartida
  reduce la memoria al recorrer rutas profundas según el [experimento](MEMORY.md).
  Falta aplicar esa representación al escáner.
- Mantener la interfaz gráfica, la indexación y las escrituras fuera de esta
  fase. Evaluar las API nativas de Windows cuando haya mediciones comparables.
- Documentar en español y añadir pruebas con cada cambio según [AGENTS.md](AGENTS.md).

## Verificación y límites

La revisión `1ef7bc3` incluye el banco de pruebas, el análisis estadístico y
las referencias CSV. Pasaron 14 pruebas con `cargo test`, el formato y Clippy.
Se ejecutaron las series completas de tiempos y asignaciones. Los históricos
locales en `benchmarks/history/` se excluyen de Git deliberadamente.

La referencia de `list` con 100.000 entradas fue de 478 ms de mediana.
Las seis alertas de tiempos de la repetición afectaron a operaciones de
`std::fs`. La caché fría sigue sin medir. Consultar el
[procedimiento y los resultados](benchmarks/README.md) antes de comparar.

No quedan cambios de la fase 0.3 pendientes de commit. Al retomar, comprobar
el estado real con `git status --short --branch`.
