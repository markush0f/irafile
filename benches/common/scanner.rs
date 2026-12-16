use crate::fixtures::{Fixture, name};
use std::{fs, hint::black_box, io, path::Path};

// Consume las entradas sin retener el directorio completo ni imprimir en consola.
fn walk(root: &Path, sizes: bool) -> io::Result<usize> {
    let mut count = 0;
    for item in fs::read_dir(root)? {
        let item = item?;
        let kind = item.file_type()?;
        let bytes = if sizes && kind.is_file() {
            Some(item.metadata()?.len())
        } else {
            None
        };
        black_box((item.file_name(), kind, bytes));
        count += 1;
    }
    Ok(count)
}

fn verify(root: &Path, count: usize) -> io::Result<()> {
    use irafiles::Kind;
    let entries = irafiles::list(root)?;
    assert_eq!(entries.len(), count);
    // El orden esperado sale del generador, sin reutilizar el comparador del motor.
    let dirs = (0..count).step_by(10);
    let files = (0..count).filter(|i| i % 10 != 0);
    for (entry, i) in entries.iter().zip(dirs.chain(files)) {
        assert_eq!(entry.path, root.join(name(i)));
        let (kind, bytes) = match i % 10 {
            0 => (Kind::Directory, None),
            2 | 4 | 6 | 8 => (Kind::File, Some(0)),
            _ => (Kind::File, Some(3)),
        };
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.bytes, bytes);
    }
    assert_eq!(walk(root, false)?, count);
    assert_eq!(walk(root, true)?, count);
    Ok(())
}

pub fn run(csv: &mut String, n: usize) -> io::Result<()> {
    let mut data = Fixture::new(n)?;
    let root = &data.root;
    verify(root, n)?;
    crate::metrics::measure(csv, "first", n, || {
        let mut dir = fs::read_dir(root)?;
        let item = dir.next().transpose()?;
        assert_eq!(item.is_some(), n > 0);
        let first = item
            .map(|e| Ok::<_, io::Error>((e.file_name(), e.file_type()?)))
            .transpose()?;
        // Devolver el iterador deja el cierre del directorio fuera del cronómetro.
        Ok((dir, first))
    })?;
    crate::metrics::measure(csv, "basic", n, || walk(root, false))?;
    crate::metrics::measure(csv, "sizes", n, || walk(root, true))?;
    crate::metrics::measure(csv, "list", n, || irafiles::list(root))?;
    verify(root, n)?;
    data.clean()
}
