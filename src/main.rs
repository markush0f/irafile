use irafiles::{Kind, list};
use std::{env, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    // Conservar la ruta nativa hasta mostrarla, incluso si no es UTF-8 válido.
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    if args.next().is_some() {
        eprintln!("Uso: irafiles [carpeta]");
        return ExitCode::FAILURE;
    }
    let entries = match list(&path) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("No se pudo leer {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };
    println!("{} ({} entradas)", path.display(), entries.len());
    for entry in entries {
        let label = match entry.kind {
            Kind::Directory => "Carpeta",
            Kind::File => "Archivo",
            Kind::Symlink => "Enlace",
            Kind::Other => "Otro",
        };
        let size = entry.bytes.map(|n| format!("{n} B")).unwrap_or_default();
        println!(
            "{label:8} {size:>16}  {}",
            entry.path.file_name().unwrap_or_default().to_string_lossy()
        );
    }
    ExitCode::SUCCESS
}
