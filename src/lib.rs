use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Directory,
    File,
    Symlink,
    Other,
}

#[derive(Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    pub bytes: Option<u64>,
}

/// Lee un nivel de la carpeta sin seguir enlaces de las entradas.
/// Si falla alguna lectura, devuelve el error en vez de un listado incompleto.
pub fn list(path: impl AsRef<Path>) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(path)? {
        let item = item?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_one_level_with_directories_first() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("irafiles-{}", std::process::id()));
        fs::create_dir(&root)?;
        fs::create_dir(root.join("z"))?;
        fs::write(root.join("z/inside"), b"")?;
        fs::write(root.join("a"), b"abc")?;
        let result = list(&root);
        fs::remove_dir_all(&root)?;
        let entries = result?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].kind, Kind::Directory);
        assert_eq!(entries[0].bytes, None);
        assert_eq!(entries[1].path, root.join("a"));
        assert_eq!(entries[1].bytes, Some(3));
        Ok(())
    }

    #[test]
    fn reports_missing_directory() {
        assert_eq!(
            list("Cargo.toml.missing-dir").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
}
