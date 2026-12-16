use irafiles::{Index, Kind, Query, list};
use std::{env, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    // Keep the native path until display, even if it is not valid UTF-8.
    let mut args = env::args_os().skip(1).peekable();
    if args.len() == 3 && args.peek().is_some_and(|s| s == "--find") {
        args.next();
        let root = PathBuf::from(args.next().unwrap());
        let name = args.next().unwrap();
        let index = match Index::accessible(&root) {
            Ok(index) => index,
            Err(error) => {
                eprintln!("Could not index {}: {error}", root.display());
                return ExitCode::FAILURE;
            }
        };
        for hit in index.search(Query {
            name: Some(&name),
            ..Default::default()
        }) {
            println!("{}", hit.path().display());
        }
        for (path, error) in index.skipped() {
            eprintln!("Skipped {}: {error}", path.display());
        }
        return if index.skipped().is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let path = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    if args.next().is_some() {
        eprintln!("Usage: irafiles [directory] | --find directory name");
        return ExitCode::FAILURE;
    }
    let entries = match list(&path) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("Could not read {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };
    println!("{} ({} entries)", path.display(), entries.len());
    for entry in entries {
        let label = match entry.kind {
            Kind::Directory => "Directory",
            Kind::File => "File",
            Kind::Symlink => "Symlink",
            Kind::Other => "Other",
        };
        let size = entry.bytes.map(|n| format!("{n} B")).unwrap_or_default();
        println!(
            "{label:9} {size:>16}  {}",
            entry.path.file_name().unwrap_or_default().to_string_lossy()
        );
    }
    ExitCode::SUCCESS
}
