<p align="center">
  <img src="ira-files.png" width="128" height="128" alt="IraFiles app icon">
</p>

<h1 align="center">IraFiles</h1>

IraFiles is a Windows file manager built with Rust and GPUI. Browse large folders,
search a directory tree, and compare or copy files between two panes. The Rust
engine also runs independently as a library and a command-line tool.

![IraFiles in Graphite with the sidebar and a detailed list of sample files](ui/preview.png)

## Run the desktop app

Install the **Rust x64 MSVC toolchain**, **Visual Studio Build Tools** with the
**Desktop development with C++** workload, and the **Windows SDK**. From the
repository root, run this command in PowerShell.

```powershell
.\ui\build.ps1 -Run
```

The first build downloads and compiles GPUI. To start in a specific folder,
run `.\ui\build.ps1 -Run -Folder .\src`. To build without opening a window,
run `.\ui\build.ps1`. The release executable is
`ui\target\release\irafiles-ui.exe`.

[Windows Explorer integration](ui/README.md#windows-explorer-integration)
is optional. You can try IraFiles without changing your default file manager.

## Try it out

| Task | How |
| --- | --- |
| Find a command | Press **Ctrl + K** and type part of its name. |
| Filter the current folder | Start typing in the file list. |
| Search subfolders | Press **Ctrl + Shift + F** and try `*.rs` or `ext:txt`. |
| Preview a file | Press **Space**, then use the arrow keys to browse. |
| Compare folders | Open two tabs, press **F6**, then choose **Compare files** in the command palette. |
| Resume a verified copy | Reopen both folders, activate the source pane, and choose **Retry interrupted copies**. |

**Verified copy** checks the main data stream byte by byte and skips occupied
destinations. It omits permissions, timestamps, and alternate data streams,
including Windows download origin information. Use it only with trusted files.

See the [desktop guide](ui/README.md) for all shortcuts, search options,
transfer safeguards, and session settings.

## Use the command line

The engine and CLI build without GPUI. Run these commands from the repository
root to list a folder and search its tree for an exact file name.

```powershell
cargo run --release --locked -- .\src
cargo run --release --locked -- --find .\src engine.rs
```

Search reports skipped paths on standard error and returns a nonzero exit
code if any part of the tree was inaccessible.

## Development

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
.\ui\build.ps1 -Watch
```

The desktop app has its own Cargo manifest and lockfile. See the
[desktop development instructions](ui/README.md#development) for UI checks.

Technical notes in Spanish cover the [architecture](ARCHITECTURE.md),
[benchmarks](benchmarks/README.md), and [roadmap](ROADMAP.md).
