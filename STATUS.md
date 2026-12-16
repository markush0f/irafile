# IraFiles · Estado al 16 de diciembre de 2026

**Fase 1.0 en curso.** El iterador de solo lectura y la adaptación de
`list` están implementados. Consultar Git para comprobar la revisión y los
cambios locales antes de editar.

## Por dónde continuar

1. Verificar en Windows la liberación del identificador de directorio al
   cancelar y el acceso denegado real en una carpeta temporal controlada.
   Ejecutar `cargo test --test scan dangling_link_is_not_followed -- --ignored`
   donde se permita crear enlaces. Este entorno devolvió el error 1314.
2. Revisar los criterios de [fase 1.0](ROADMAP.md) antes de evaluar API
   nativas. Quedan fuera del alcance la interfaz, el índice y las escrituras.

## Decisiones

- El código, la documentación Rust, las pruebas y los mensajes se escriben
  en inglés. Los Markdown del proyecto y la conversación siguen en español.
- El [diagnóstico por parejas](benchmarks/README.md) confirmó que ordenar
  nombres antes de expandir rutas reduce el tiempo del listado. Con 100.000
  entradas en NTFS y caché caliente la mediana bajó de 445,70 a 80,19 ms
  sin aumentar las llamadas al asignador. En la nueva pasada por etapas
  domina la enumeración. La causa del pico histórico aislado sigue abierta.
- [scan](src/scan.rs) usa `std::fs::read_dir` y comparte la raíz prestada
  para evitar construir rutas completas al enumerar. Cada nombre es nativo.
  `scan_filtered` filtra antes de consultar tamaños. Los fallos de apertura
  son inmediatos y cada fallo posterior llega como elemento del iterador.
- [list](src/lib.rs) conserva su API, orden y primer error. El banco guarda
  los resultados de `scan` por separado para conservar las referencias CSV.

## Verificación y límites

Pasaron formato, Clippy, 22 pruebas, documentación Rust, la consola y el
ejemplo release sobre `src`, ambos benchmarks rápidos, el diagnóstico
completo y las series completas de asignaciones antes y después.
Una prueba de enlaces quedó omitida en Windows. Los errores de permisos
se simularon. No se midió caché fría. Cargo avisó de que no pudo resolver
la ruta de la carpeta del usuario sin impedir las validaciones.
