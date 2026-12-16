use std::{fs, io, path::PathBuf};

// The numeric prefix makes the expected order deterministic.
pub fn name(i: usize) -> String {
    format!(
        "{i:06}-{}",
        ["file", "a\u{f1}o", "\u{6771}\u{4eac}", "\u{1f4c1}"][i % 4]
    )
}

pub struct Fixture {
    pub root: PathBuf,
    created: usize,
    name_fn: fn(usize) -> String,
    directory: fn(usize) -> bool,
}

impl Fixture {
    pub fn new(count: usize) -> io::Result<Self> {
        Self::custom(count, name, |i| i.is_multiple_of(10))
    }

    pub fn custom(
        count: usize,
        name_fn: fn(usize) -> String,
        directory: fn(usize) -> bool,
    ) -> io::Result<Self> {
        let root =
            std::env::temp_dir().join(format!("irafiles-bench-{}-{count}", std::process::id()));
        // Exclusive creation avoids reusing an existing directory after an interrupted run.
        fs::create_dir(&root)?;
        let mut fixture = Self {
            root,
            created: 0,
            name_fn,
            directory,
        };
        for i in 0..count {
            let path = fixture.root.join(name_fn(i));
            if directory(i) {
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

    // Remove only the entries created so far, even after partial setup.
    pub fn clean(&mut self) -> io::Result<()> {
        while self.created > 0 {
            let i = self.created - 1;
            let path = self.root.join((self.name_fn)(i));
            if (self.directory)(i) {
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
            eprintln!("Could not clean up {:?}: {e}", self.root);
        }
    }
}
