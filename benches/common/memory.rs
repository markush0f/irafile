use irafiles::Kind;
use std::{ffi::OsString, io};

// La fuente ya existe al comenzar la muestra. Se mide la copia con nombres propios.
pub fn run(csv: &mut String, n: usize) -> io::Result<()> {
    let names: Vec<OsString> = (0..n).map(|i| crate::fixtures::name(i).into()).collect();
    let build = || {
        names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let (kind, bytes) = match i % 10 {
                    0 => (Kind::Directory, None),
                    2 | 4 | 6 | 8 => (Kind::File, Some(0_u64)),
                    _ => (Kind::File, Some(3)),
                };
                (name.clone(), kind, bytes)
            })
            .collect::<Vec<_>>()
    };
    let check = build();
    assert_eq!(check.len(), n);
    for (i, (name, kind, bytes)) in check.iter().enumerate() {
        assert_eq!(name, &names[i]);
        assert_eq!(*kind == Kind::Directory, i % 10 == 0);
        assert_eq!(*bytes, (i % 10 != 0).then_some((i % 2 * 3) as u64));
    }
    drop(check);
    crate::metrics::measure(csv, "memory", n, || Ok(build()))
}
