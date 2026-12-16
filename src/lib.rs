use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// El orden de las variantes define la prioridad de cada grupo en el listado.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Directory,
    File,
    Symlink,
    Other,
}

#[derive(Debug)]
pub struct Entry {
    /// Ruta relativa o absoluta según la carpeta recibida por [list].
    pub path: PathBuf,
    pub kind: Kind,
    /// Un archivo vacío tiene `Some(0)`. Los demás tipos usan `None`.
    pub bytes: Option<u64>,
}

/// Lee un nivel de la carpeta sin seguir enlaces de las entradas.
/// Si falla alguna lectura, devuelve el error en vez de un listado incompleto.
pub fn list(path: impl AsRef<Path>) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(path)? {
        let item = item?;
        // Consultar la entrada conserva el tipo del enlace sin seguir su destino.
        let metadata = item.metadata()?;
        let kind = if metadata.is_symlink() {
            Kind::Symlink
        } else if metadata.is_dir() {
            Kind::Directory
        } else if metadata.is_file() {
            Kind::File
        } else {
            Kind::Other
        };
        entries.push(Entry {
            path: item.path(),
            kind,
            bytes: metadata.is_file().then_some(metadata.len()),
        });
    }
    entries.sort_unstable_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.path.cmp(&b.path)));
    Ok(entries)
}
