# IraFiles for Windows

IraFiles is a Rust desktop app built with GPUI. The app has its own Cargo
manifest and lockfile, so the engine and CLI can build without downloading GPUI.

![IraFiles in Graphite with the sidebar and a detailed list of sample files](preview.png)

## Build and run

Install Rust for x64 MSVC, Visual Studio Build Tools with C++ support, and
the Windows SDK. Run either command in PowerShell from the repository root.

```powershell
.\ui\build.ps1 -Run
.\ui\build.ps1 -Run -Folder .\src
```

The script uses `vswhere` to locate Visual Studio. The first build downloads
and compiles GPUI. Omit `-Run` to build without launching the app.

The release executable, `ui\target\release\irafiles-ui.exe`, opens without a
console window. Pass a folder path to start there. With no arguments, IraFiles
restores your last session or opens the working directory if there is no saved
session. An explicit `-Folder` takes precedence.

### Windows Explorer integration

**Optional.** Close all IraFiles windows before updating the installed copy.
From the repository root, run these commands under your regular Windows account.

```powershell
.\ui\build.ps1
.\ui\windows-integration.ps1 -Action Install
.\ui\windows-integration.ps1 -Action Status
```

`Install` updates `%LOCALAPPDATA%\Programs\IraFiles\IraFiles.exe` and adds
**Abrir en IraFiles** (Open in IraFiles) to the context menu for folders,
drives, and folder backgrounds. On Windows 11, look under **Show more options**.

To make IraFiles the default for folders and drives, run the following command.

```powershell
.\ui\windows-integration.ps1 -Action EnableDefault
```

This also registers a **Win + E** command for your profile folder. Windows
may ignore the shortcut association. Windows still handles **Open** and
**Save** dialogs and virtual folders.

**Known issue.** Some applications use `SHOpenFolderAndSelectItems` for
**Show in folder**. On Windows 11 build 26300, this call returned `E_ABORT`
with IraFiles as the default. Running `DisableDefault` restored the behavior.

Choose the rollback command that fits your needs.

```powershell
.\ui\windows-integration.ps1 -Action DisableDefault
.\ui\windows-integration.ps1 -Action RemoveIntegration
```

`DisableDefault` restores the previous associations and keeps the context menu.
`RemoveIntegration` also removes the menu. Both keep the app and saved session.

After enabling integration, `ui\tests\windows-integration.ps1` checks that the
Windows Shell can open folders. Its `-VerifyRollback` option temporarily
removes and restores the associations. Use `-NetworkFolder` to test an
accessible UNC folder.

## Keyboard and mouse shortcuts

Press **Ctrl + K** to open **Actions**. Type part of a command name and press
**Enter** to run the first match. Press **Esc** to close the palette. The
status bar shows the current selection, progress, and errors.

| Action | Shortcut or gesture |
| --- | --- |
| Open a file or folder | Double-click or Enter |
| Select, toggle, or extend a range | Click, Ctrl + click, Shift + click, arrows, Home, End, Page Up, Page Down |
| Select a rectangle | Drag from a margin or the empty area below the list |
| Select all filtered entries | Ctrl + A |
| Open a folder in another tab | Middle-click the folder or sidebar shortcut |
| Close a tab | Middle-click the tab or press Ctrl + W |
| Go back or forward | Mouse side buttons or Alt + Left / Right |
| Go up one level | Alt + Up or Backspace |
| Edit an absolute path, including UNC paths | Ctrl + L or Alt + D, Tab to complete a folder, Enter to open |
| Open a path segment or drop files there | Click or drag onto the segment |
| Duplicate the current tab | Ctrl + T |
| Switch tabs | Ctrl + Tab, Ctrl + Shift + Tab, or Ctrl + 1 through 9 |
| Reopen a closed tab | Ctrl + Shift + T |
| Open a new window with a shared cache | Ctrl + Shift + W |
| Toggle the sidebar and folder tree | Ctrl + B. Drag the right edge to resize it. |
| Reorder tabs | Drag a tab onto another tab |
| Show two tabs side by side | F6. Click a pane's path to activate it. |
| Filter the current folder | Start typing or press Ctrl + F |
| Index and search the current tree | Ctrl + Shift + F |
| Reload folders and drives | F5. USB drives are detected automatically. |
| Copy, cut, paste, or duplicate files | Ctrl + C, Ctrl + X, Ctrl + V, Ctrl + D |
| Copy the active path | Ctrl + Shift + C |
| Create a file or folder | Ctrl + N or Ctrl + Shift + N |
| Rename one item inline or several in a batch | F2 |
| Undo or redo renames and moves between panes | Ctrl + Z or Ctrl + Y |
| Send to the Recycle Bin | Delete |
| Permanently delete after confirmation | Shift + Delete |
| Open the quick menu, extended menu, Windows menu, or properties | Right-click, Shift + right-click, Shift + F10, Alt + Enter |
| Toggle the preview pane | Space or the button next to the filter. Esc closes it. |

Right-click a selection, the folder background, or the sidebar to open the
quick menu. IraFiles prepares the Windows menu and its extensions in the
background for **More options...**. Press **Esc** to stop waiting. Shift +
right-click a file or folder to open the extended menu directly. The menu
uses native dark mode when available and respects high contrast.

## Search

The editor appends text at the end. Use **Ctrl + A** to replace everything.
Local filtering and folder completion ignore ASCII case.

Recursive search supports `ext:`, `kind:`, `size:`, `modified:`, and the
wildcards `*` and `?`. Use **Previous** and **Next** to browse 200 paths per
page. Search checks Windows notifications every 450 ms. If monitoring fails,
IraFiles tries to build a temporary static index.

To save a snapshot, choose **Rebuild and replace saved search index** on a
folder that does not contain the cache. Each root has its own
`%LOCALAPPDATA%\IraFiles\search-<key>.idx` file. If it is missing, IraFiles
tries the legacy `search.idx`. **Search saved index** requires the same root.
Saved results can include outdated paths.

**Live NTFS search with USN Journal** opens a separate live search. On
supported NTFS volumes, it records file references and invalidates branches
affected by journal entries. This adds work when opening search. The **USN**
indicator confirms that journal tracking is active. If tracking fails, search
falls back to a full scan. IraFiles leaves the journal settings and saved
index unchanged.

## Folder analysis and synchronization

Open **Actions** with **Ctrl + K**.

- **Analyze folder space** shows up to 500 items by logical size. Bars are
  relative to the largest item. Each hard link counts once per path.
- **Find duplicate contents** checks nonempty files by size, CRC32, and
  byte content. It displays up to 500 paths and never deletes files.
- **Compare files** compares the contents of direct children in both panes.
  **Copy all missing files** copies missing files from the active pane to the
  other pane. Both commands use the main data stream and skip subfolders.
  Existing files stay in place.
- **Sync tree to other pane** works in one direction. Press **F6** and activate
  the source pane. IraFiles creates missing folders, including empty ones,
  and queues verified copies of missing files. It skips links and occupied
  destinations, even when the contents differ. It never deletes extra items.
  A failed preparation can leave empty folders behind. Use separate, stable,
  trusted trees. Only the main data stream is preserved.

## Files and transfers

### Drag and drop

Within IraFiles, drop files onto a folder, tab, or pane. The default is to
move files on the same volume and copy them across volumes. Hold **Ctrl** to
copy or **Shift** to move. Hover over a folder for 750 ms to open it. Drag near
an edge to scroll. IraFiles also accepts paths from other applications.

To send files to another app, drag the selection outside the window without
holding Alt. Windows offers a copy. Press **Esc** to cancel. Dragging an
unselected file highlights that file. Dragging a selected file keeps the
group together and shows the item count.

If you return to IraFiles during the same drag, the operation stays in copy
mode. Dropping onto the original folder in this case creates no duplicates.
The receiving app decides which folders, formats, and sizes it accepts. It
gets the original paths, so use trusted apps only.

Windows handles ordinary transfers, conflicts, and available choices to skip,
replace, or keep both copies. Recycle Bin support varies by drive. Review
Windows warnings before continuing.

### Verified copy

**Verified copy** copies regular files to the other pane without overwriting
existing destinations. It checks the main data stream byte by byte.

**Use trusted files only.** Verified copies omit timestamps, permissions, and
alternate data streams, including Windows download origin information.

Batches run in order. You can pause, resume, or cancel them. Serial mode
shows speed and the current phase. Parallel mode counts completed files,
with up to four concurrent copies on SSDs and two on network drives. Each
file has a separate recovery record. Older batches resume in serial mode.

The active batch stores its paths in `%LOCALAPPDATA%\IraFiles\transfers`.
After an error or unexpected exit, reopen the same folders, activate the
original source pane, and choose **Retry interrupted copies**.

If a checkpoint and temporary file exist, IraFiles checks the identities of
the source and temporary file, compares the saved prefix, and resumes at the
actual length of the temporary file. It checks the entire stream again before
publishing the file. A mismatch stops the retry. Files that never started are
copied from the beginning.

Canceling discards the active temporary copy and leaves completed files intact.
Recovery skips occupied destinations without checking their contents. It does
not recover queued batches. A forced exit can leave temporary files behind.

### Rename, move, and archive

- **F2** preserves the extension. For batch renames, try `Photo-{n}-{name}`
  or the regular expression replacement `^IMG_ => Trip_`. IraFiles previews
  the first 100 names and checks every destination before starting.
- **Move selected files** moves regular files to the other pane on the same
  volume. Undo and redo check each source's identity and keep pending steps
  after an error. On normal exit, IraFiles saves up to 50 batches per stack
  in `session.json`. History is global, even when you start with an explicit
  path. Undo does not cover Windows Shell operations.
- **Compress ZIP** creates a new archive. **Extract ZIP** extracts the first
  selected archive into a new folder ending in `.extracted`. IraFiles rejects
  links and invalid paths. Use a trusted folder with enough free space.
  Each archive is limited to 100,000 entries and 16 GiB of extracted data.
- **Ctrl + V** can also save supported clipboard images with the matching
  extension. **Open with** opens the Windows app picker. **Terminal here**
  opens PowerShell.

## Views and appearance

Use **Actions** to switch between **List**, **Grid**, and **Details**, adjust
icon size, toggle extensions and hidden files, and resize or reorder the
**Type** and **Size** columns. **Toggle selection details** controls the
information at the bottom. Grid requests Windows thumbnails for visible rows.

Sort by name, size, modification date, or extension. **Sort by natural name**
compares digit groups by value, so `file2` precedes `file10`. The default view
can show provisional rows while loading. Selection becomes available when the
listing is complete. Hovering over an eligible local folder for 150 ms can
start reading it in advance.

**Graphite** is the default theme. It uses a floating violet tab with a lavender
folder outline, a dark gray list, a violet selection with a one-pixel border, and
monochrome sidebar icons. Press **Ctrl + K** and search for **Theme** to cycle
through OLED Black, Graphite, and Ivory. Ivory uses a light background and a
green selection. OLED Black uses white outlines and underlines. Documents
keep a dark background for syntax highlighting.

The top row groups navigation arrows, tabs, **+** for a new tab, and **Actions**.
The second row shows the path with the current folder in bold. Click the
magnifying glass to filter the folder in place. The two buttons to its right
toggle the preview pane and cycle through views. When space is tight, the path
shows only the current folder and **Actions** becomes a three-dot menu.

### Motion

IraFiles reads the Windows animation preference at startup. For a session-only
override, search for **animations** in **Actions** and choose **Turn off
animations** or **Turn on animations**. Selection, alerts, and copy progress
remain visible with animations off.

The palette, favorites, path editor, filter, details, and path-copy confirmation
use 100 ms transitions. New tabs appear in 90 ms and the active tab indicator
changes in 80 ms. The selection outline fades over 60 ms, except while a key
is held down. A progress bar appears under the path after 180 ms of waiting.

During a drag, an amber line indicates when a folder is about to open.
Dropping files on a folder or tab triggers a 140 ms gold pulse. The verified
copy progress bar changes color while paused.

### Preview pane

Select a file and press **Space**. The preview follows keyboard and mouse
selection. Scroll inside the pane to read a document. Press **Esc** or
**Space**, or click the close button, to dismiss it. While the pane is open,
the list hides the type and size columns to make room for file names.

![Markdown and source code in the preview pane](preview-markdown.png)

Markdown previews support headings, lists, quotes, emphasis, and code blocks.
Recognized languages get syntax highlighting. The viewer leaves files
unchanged, never executes HTML, and never downloads external resources.
Text previews read the first 64 KiB. Lines longer than 2,048 bytes disable
highlighting for the block. The pane also supports images, the first page of
a PDF, and eight silent video frames when the required codecs are available.

### Session data

Click **Favorite** to add or remove the current folder. On exit, IraFiles saves
tabs, the second pane, favorites, and rename and move history to
`%LOCALAPPDATA%\IraFiles\session.json`. **This file contains unencrypted local
paths.** Each tab remembers its view and scroll position per folder during
the session.

## Development

Run either command in PowerShell from the repository root for automatic reloads.

```powershell
.\ui\build.ps1 -Watch
.\ui\build.ps1 -Watch -Folder .\src
```

Watch mode builds in debug mode and monitors `src/`, `ui/src/`, `ui/build.rs`,
`ira-files.png`, and the Cargo manifests and lockfiles. After a successful
rebuild, the window restarts in the initial folder and resets tabs and
selection. If compilation fails, the previous window stays open. Press
**Ctrl + C** to stop watching.

On Windows, `ui/build.rs` converts `ira-files.png` into a multi-resolution
icon (16–256 px) and embeds it as resource `#1` in the desktop executable
only. The app does not draw the logo inside the window.

From an x64 developer shell, you can also run Cargo directly.

```powershell
cargo run --release --locked --manifest-path ui/Cargo.toml -- .
cargo fmt --manifest-path ui/Cargo.toml --check
cargo clippy --locked --manifest-path ui/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path ui/Cargo.toml
```
