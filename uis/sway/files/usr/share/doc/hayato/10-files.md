# Files & Filer

Browse folders, search filenames or contents, manage drives, and drag-and-drop files using Hayato's terminal **Files** hub or GTK4 **Filer** window.

## At a glance

| Tool | Shortcut | CLI | Best for |
|---|---|---|---|
| **Files** (TUI hub) | **`Alt+Ctrl+F`** | `hayato menu files` | Fast keyboard browsing, live preview, `fd` search, `rg` grep, and drives |
| **Files · Find** | **`Alt+Ctrl+G`** | `hayato menu files --tab find` | Jumping straight into live filename search over `$HOME` |
| **Filer** (GTK4 window) | **`Alt+Shift+F`** | `hayato-filer "$HOME"` | Mouse workflows, multi-select, drag-and-drop, staging shelf, and tabs |

Both tools read the filesystem directly (no index, no background daemon) and follow live theme switches automatically (`hayato theme set` signals open `hayato-filer` windows over `SIGUSR1`).

## Files TUI hub (`Alt+Ctrl+F`)

Switch tabs with **`Ctrl+1`–`Ctrl+4`**, **`Ctrl+PgDn` / `Ctrl+PgUp`**, gamepad **`F23`**, or by clicking any tab pill:

| Tab | Key | CLI alias | What it does |
|---|---|---|---|
| **Browse** | `Ctrl+1` | `hayato menu files --tab browse [DIR]` | Folder browser with live preview, `bat`/`imv`/`mpv`/`papers`/`foliate` opening, and **Tab** file actions |
| **Find** | `Ctrl+2` | `hayato menu files --tab find` (`hayato menu find`) | Live filename search powered by `fd` (opened directly by **`Alt+Ctrl+G`**) |
| **Contents** | `Ctrl+3` | `hayato menu files --tab contents` (`hayato menu grep`) | Live text search inside files powered by `rg` |
| **Places** | `Ctrl+4` | `hayato menu files --tab places` (`hayato menu places`) | XDG folders, mounted drives, Eject, Auxiliary swap, and Format drive |

### File intent routing

Pressing **Enter** on a file opens it with `hayato open`: text in `bat`, images in `imv`, videos in `mpv`, PDFs in `papers`, and EPUBs in `foliate`. Unhandled types — `.deb` packages, archives (`.zip`, `.tar.*`, `.7z`, `.rar`), disk images (`.iso`/`.img`), Office documents when no suite is installed, or foreign installers (`.exe`/`.dmg`) — route to the **File Intent Router** (`hayato menu open`) offering guarded installation, safe extraction, or curated [Software](04-software.md) alternatives.

In **Browse**, press **Tab** on a file for context actions: annotate/sign PDFs in `xournalpp`, read EPUBs in `foliate`, cast videos via [Streaming](13-streaming.md), edit text in `nvim`, or share via [Share](12-share.md).

## GTK4 Filer (`Alt+Shift+F`)

**Filer** (`hayato-filer`) is a native GTK4 file manager styled by `~/.config/hayato/filer.css` using Font Awesome glyphs from the session font set.

### Layout

- **Header**: sidebar toggle, back/forward, breadcrumb path (`Ctrl+L` to type), filter (`Ctrl+F`), grid/list switch (`Ctrl+1`/`Ctrl+2`), sort menu, hidden files toggle (`Ctrl+H`), staging shelf toggle, and **New Tab**.
- **Tab bar**: appears with two or more tabs; hover a tab during drag to spring-load it.
- **Sidebar**: **PLACES** (Home, XDG folders, Trash, pinned bookmarks saved in `~/.config/hayato/filer-bookmarks.json`) and **DEVICES** (removable drives with usage bar, mount/eject, and right-click **Format Drive…**). Drag any folder onto **PLACES** to pin it.
- **Canvas**: icon grid or resizable list view (`NAME | SIZE | MODIFIED | PERMS | OWNER`, persisted in `~/.config/hayato/filer-state.json`). Open folders auto-refresh via `inotify`.
- **Shelf**: bottom staging tray holding file references across folders and tabs until you drag the whole batch to a destination.
- **Status bar**: item count, selected size, free space, and transfer/archive progress.

### Keyboard shortcuts (Filer)

| Key | Action |
|---|---|
| `Enter` | Open folder or file |
| `Ctrl+Left` / `Ctrl+Right` / `Ctrl+Up` (`Backspace`) | Back / forward / parent folder |
| `Space` | Quick Look preview (`↑`/`↓`/`PgUp`/`PgDn` scroll text; `←`/`→` step items) |
| `Ctrl+I` | Quick Properties (size, perms, owner, MIME, symlink target, SHA-256, executable toggle) |
| `Ctrl+Z` | Undo last rename, move, trash, copy, or folder creation |
| `F2` | Rename in place |
| `Delete` / `Shift+Delete` | Move to Trash / delete permanently (prompts first) |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste files |
| `Ctrl+H` | Toggle hidden files |
| `Ctrl+A` | Select all |
| `Ctrl+T` / `Ctrl+W` | New tab / close tab (`Ctrl+Tab`, `Ctrl+PgUp`/`Ctrl+PgDn` cycle) |
| `Ctrl+F` | Filter current folder as you type |
| `Ctrl+L` | Type a path directly |
| `Ctrl+B` / `F9` | Toggle sidebar |
| `Ctrl+R` / `F5` | Reload folder |
| `Ctrl+Shift+N` | New folder |
| `Ctrl+Shift+T` | Open `foot` terminal in current folder |
| `Ctrl+Y` / `Ctrl+Shift+C` | Copy selected path(s) |
| `Ctrl+Shift+S` | Send selection via [Hayato Share](12-share.md) |
| `Esc` | Clear filter, then selection (does not close window) |
| `Ctrl+Q` | Close Filer |

Middle-click opens a folder in a new tab. Right-click opens context actions (**Extract Here**, **Compress to `.zip`/`.tar.gz`/`.tar.xz`**, **Share**, **Play in Cassette**, **Scan / OCR**, **Search Inside Folder**, **Pin to Sidebar**).

### Drag-and-drop, archives & safety

- **Move vs. copy**: dragging within the same filesystem moves (undoable with `Ctrl+Z`); dragging across filesystems or from another app copies.
- **Cross-device moves**: data is flushed (`sync_all`) before removing the source, preserving timestamps, permissions, ownership, and `xattrs` where supported; special files (FIFOs, sockets, device nodes) stop safely with an error.
- **Spring-loading**: hover a drag over a tab or folder for ~0.5 s to switch/enter without dropping.
- **Atomic settings**: Filer state (`~/.config/hayato/filer-state.json`) and bookmarks are written atomically; a malformed JSON edit is moved aside as `<name>.bad` rather than overwritten.
- **Trash & unmount**: Trash uses FreeDesktop paths (`~/.local/share/Trash/{files,info}`) with no `gvfs` daemon. Mount/unmount/eject use `udisksctl`, and busy-device refusals call `fuser` to name the blocking process.
