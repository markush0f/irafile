use std::{fs, io, path::PathBuf};

// Cada carga es determinista. El prefijo numérico también fija el orden esperado.
pub fn name(i: usize) -> String {
    format!("{i:06}-{}", ["file", "año", "東京", "📁"][i % 4])
}

pub struct Fixture {
    pub root: PathBuf,
    created: usize,
}

impl Fixture {
    pub fn new(count: usize) -> io::Result<Self> {
        let root =
            std::env::temp_dir().join(format!("irafiles-bench-{}-{count}", std::process::id()));
        // La creación exclusiva evita reutilizar una carpeta ajena o de una ejecución interrumpida.
        fs::create_dir(&root)?;
        let mut fixture = Self { root, created: 0 };
        for i in 0..count {
            let path = fixture.root.join(name(i));
            if i.is_multiple_of(10) {
                fs::create_dir(path)?;
            } else {
                let mut file = fs::File::create_new(path)?;
                fixture.created += 1;
                if i % 2 == 1 {
                    io::Write::write_all(&mut file, b"abc")?;
                }
                continue;
            }
            fixture.created += 1;
        }
        Ok(fixture)
    }

    // Retirar solo las entradas creadas, incluso si la preparación falló a medias.
    pub fn clean(&mut self) -> io::Result<()> {
        while self.created > 0 {
            let i = self.created - 1;
            let path = self.root.join(name(i));
            if i.is_multiple_of(10) {
                fs::remove_dir(path)?;
            } else {
                fs::remove_file(path)?;
            }
            self.created = i;
        }
        fs::remove_dir(&self.root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if (self.created > 0 || self.root.exists())
            && let Err(e) = self.clean()
        {
            eprintln!("No se pudo limpiar {:?}: {e}", self.root);
        }
    }
}
