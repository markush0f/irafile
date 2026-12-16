# IraFiles para Windows

Aplicación de escritorio en Rust y GPUI. El motor y la consola de la raíz
siguen compilando sin descargar GPUI. La aplicación usa su propio manifiesto
y su propio Cargo.lock.

## Abrir la aplicación

Desde la raíz del repositorio en PowerShell, con Rust para MSVC x64,
Visual Studio Build Tools con C++ y el SDK de Windows instalados, ejecutar

```powershell
.\ui\build.ps1 -Run
.\ui\build.ps1 -Run -Folder .\src
```

El script localiza Visual Studio mediante vswhere. La primera compilación
descarga y compila GPUI. Sin `-Run` solo se compila. El ejecutable de
producción es `ui\target\release\irafiles-ui.exe`. Admite una ruta inicial
y toma el directorio de trabajo si no se proporciona.

En una consola de desarrollo x64 también se puede usar Cargo directamente.

```powershell
cargo run --release --locked --manifest-path ui/Cargo.toml -- .
cargo fmt --manifest-path ui/Cargo.toml --check
cargo clippy --locked --manifest-path ui/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path ui/Cargo.toml
```

## Manejo

| Acción | Control |
|---|---|
| Abrir carpeta o archivo con la aplicación de Windows | Doble clic o Intro sobre una selección |
| Seleccionar | Clic o flechas arriba y abajo |
| Atrás y adelante | Alt + izquierda o derecha |
| Subir | Alt + arriba o Retroceso fuera del editor |
| Escribir una ruta absoluta | Ctrl + L y luego Intro |
| Filtrar la carpeta actual | Ctrl + F |
| Reemplazar el texto o pegar | Ctrl + A o Ctrl + V |
| Salir de la edición o borrar el filtro | Escape |
| Copiar ruta del elemento o de la carpeta | Ctrl + C fuera del editor |
| Duplicar, cambiar y cerrar pestaña | Ctrl + T, Ctrl + Tab y Ctrl + W |
| Recargar desde disco | F5 |
| Ordenar por nombre o tamaño | Clic en Name o Size |

La selección y el desplazamiento se conservan al cambiar de pestaña.
El filtro busca subcadenas ignorando diferencias de mayúsculas ASCII.
Se conservan los nombres nativos para navegar. Los campos editables son
básicos, con escritura al final y reemplazo completo.

La ventana muestra iconos por tipo y evita abrir enlaces. Se requiere una
acción explícita para lanzar un archivo con su asociación de Windows.
La interfaz aún no expone operaciones de escritura, miniaturas, búsqueda
recursiva ni monitorización automática. Usar F5 tras cambios externos.
La validación de la RAM y los tiempos del motor no incluye el coste de GPUI.
