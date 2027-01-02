# rust-explorer

The file manager, Recycle Bin and desktop. `main.rs` wires modules, re-exports shared state and runs `main()`; `state.rs` holds shared types/TLS state, `wndproc.rs` holds the main window procedure, `wall.rs` paints desktop wallpaper, `main_helpers.rs` holds startup/fullscreen helpers, and `main_tests.rs` holds tests. Test with `scripts\check.ps1 -p rust-explorer`; look at it with `scripts\shot-window.ps1 rust-explorer out.png C:\Windows`.

| Path under `src/` | What |
|---|---|
| `actions/` | open, new, rename, paste (`pasted.rs`: select what came), properties and ZIP handling (`mod.rs`, submodules). |
| `appchooser/` | the "Choose an app" window of "Open with…" (#667): search field, handlers + Start menu programs, "Browse…" last. |
| `ask_delete.rs` | the question before files go to the Recycle Bin, switched by Windows' own setting (#1931). |
| `batch_rename/` | Rename (F2, toolbar, menus): the name box on one item, a window for several with every rule at once — base name, find/replace, case, prefix/suffix, numbering (start/digits), extension — live preview, conflicts refused, undoable, never in a collection (`mod.rs`, `dialog.rs`, `texts.rs`; pure: `layout.rs` where its parts are, `plan.rs` new names and conflicts, `steps.rs` order and swaps). |
| `checksum.rs` | "SHA-256 checksum" of one file: progress, result and the comparison with the checksum on the clipboard, in one task dialog on its own thread. |
| `collage/` | "Make a collage…" (right-click 2-12 pictures): layout (row/column/grid) and spacing/background preset in two command-link boxes, WIC decode (EXIF-upright) + scale + PNG encode on its own thread (`mod.rs` boxes/orchestration, pure `plan.rs` geometry, `wic.rs` codec); PNG lands in the pictures' folder under a free name, skipped pictures are named in the result. Pictures only — no document/PDF/PPT merge. |
| `clipcue.rs` | the cue on files waiting on the clipboard (#681): cut = dimmed icon, copy = outline. |
| `desk/` | desktop icon layout, drag-and-drop and Wallpaper Engine host. |
| `desk_alpha/` | Unified Windows 11-style 32-bit ARGB desktop compositor (`mod.rs`, `font.rs`, `label.rs`, `render.rs`, `input.rs`). |
| `desk_icons.rs` | High-DPI desktop shell icon extraction (SHIL_LARGE / EXTRALARGE / JUMBO with GDI+ bicubic scaling) and translucent drag ghost bitmaps. |
| `desk_metrics.rs` | Desktop icon metrics: the icon size, the grid cell and the label font, in DIP. |
| `desktop/` | the desktop: icon options and its background menu; `widgets.rs`/`widget_data.rs`/`widget_weather.rs` are the desktop widgets (clock, monitor, weather, to-dos, note, countdown; placement in `desktop-groups.txt`, data from the topbar's files), hosted by `desk/widget_host.rs`, painted by `desk_alpha/widgets_draw.rs`. |
| `dnr/` | fixed drive rail on the left + the full file list on the right (optional dnr plugin: no component, no rail; View menu / Ctrl+O toggles, `--dnr` from dnr.exe): click a drive to open it on the right, F1-F10, Insert marking, Alt+F1/F2 drives, Alt+F7 top search (`text:` content, `all:` names+content), command line. |
| `details/` | the preview / details pane on the right of the list, on by default (toolbar / Alt+P closes it, remembered): a clicked file previews scaled-down whole — picture/icon/video fitted, document page thumbnail or extracted text page, text first page shrunk to fit, other files' icon large (`mod.rs`, `content.rs` kind + text extraction, `snapshot.rs`, `layout.rs`, `paint.rs`, `window.rs`). |
| `file_lock/` | "Who is using this file" (right-click, one file/folder): Restart Manager owners via `in_use`, deep-black window on its own thread, end a confirmed ordinary process (`in_use/end.rs` revalidates). No shortcut. |
| `edits.rs` | the subclassed edit boxes. |
| `exact.rs` | std::fs for files whose name an ordinary path cannot say (`foo.`, `nul`): file jobs use it as `fs`; a row's file is `row_path`, never `dir.join(name)`. |
| `explorer_pins.rs` | Windows Explorer's pinned Quick access folders, read from its `.automaticDestinations-ms` Jump List (`DestList` stream) so a first run can import them (#1109). |
| `finding/` | search, folder sizes, network drives and the pane's "Recent files" (`mod.rs`, `gone.rs`, `indexed.rs` = answers of the rust-search service, on workers, `net.rs`, `recent.rs`, `scope.rs`, `local.rs`, `sizes.rs`). |
| `folders.rs` | what is remembered about each folder: its sort order and how often it is opened (`folders.txt`). |
| `handlers/` | the big arms of the window procedure. |
| `jobs/` | Background file jobs (`mod.rs`, `walk.rs`, `volume.rs`, `copy.rs`, `delete.rs`, `archive.rs`, `tar_rar.rs`). |
| `labels.rs` | colour labels of folders (#2191): the file, the menu, the "Favorites" of the left pane. |
| `layouts/` | desktop icon history, manual checkpoints and undo restore. |
| `listing/` | reading a folder into rows, sorting and grouping them; `reader.rs` reads away from the UI thread (`start` = the window's first folder, `front` = the tab left in front after one closed, both with an empty "Loading…" list if it takes long; `go`, `go_tab`, `reload`; work that needs the new rows goes into `go_then`/`reload_then`), `refresh.rs` is the 1.5 s poll, takes changed files in place and leaves a folder deleted elsewhere for its nearest parent, `load` reads at once, `relist` lays out the rows already read; `icon_groups.rs` fills the grouped icon view by differences, `pictures.rs` keeps pictures across reloads (128 MB at most). |
| `main.rs` | module declarations, re-exports and `fn main()`. |
| `main_helpers.rs` | `namespace_target`, `bin_wanted`, `focus_is_text_input`, `toggle_fullscreen`. |
| `main_tests.rs` | unit tests moved out of `main.rs`. |
| `menu/` | WinRust menu drawing on top of native, keyboard-accessible popup menus. |
| `menus/` | the context menus and "open terminal here" (`fix_name.rs`: the confirmed rename of a mojibake name to the repaired name shown; rows always carry the real name, `shown_name` repairs only the display, `edit_name` is what the rename box opens on). |
| `navigate/` | going to folders, the address bar, tabs and drive names. |
| `newfile/` | "New" submenu: registry ShellNew file types with their icons, plus "Shortcut…" (`shortcut.rs`, #1888) and "New file type…". |
| `openwith.rs` | "Open with…" (#667): Windows' picker when Explorer is the shell, else our own list of the file type's programs (`IAssocHandler`) and "Choose another app…". |
| `ownstyle.rs` | the file manager's own theme (#1426, "Theme" in the View menu): as the bar, as Windows' app mode, or a fixed style. |
| `pins.rs` | Rust Explorer's ordered Quick access list, independent of the Windows Shell's pins; also the shared edit lock and `preserve_aside` (temp file, `sync_all`, rename to `.txt.over`) the other text stores use. |
| `places.rs` | wallpaper, the saved window place and where the desktop icons may go. |
| `power.rs` | The shut-down box behind Alt+F4 on the desktop (#189). |
| `preview.rs` | A bigger picture next to the pointer while it rests on a picture or a video (#139). |
| `progress/` | Windows 11 style file-operation progress dialog and `panel.rs`. |
| `recycle/` | rust-explorer --bin: the Recycle Bin window (reads `$Recycle.Bin\<SID>\$I*`; `follow.rs`: the open window follows the bin). |
| `ocr_menu.rs` | "Extract text (OCR)" on one picture + "Extract text from clipboard image" on empty space (own and shell background menus): hands over to `wintools ocr [file]`, read-only so collections keep it; a missing wintools is named, never silent. |
| `collections.rs` | virtual collections (Ctrl+Shift+L, View menu): named lists of references in `collections.txt`, shown like search hits; Delete/Shift+Delete only removes the reference, cut/rename/paste/new/drag/DNR-move are refused in a collection (`menus/collections_menu.rs`), missing references stay listed and are counted in the title; an over-caps file is only shrunk after the whole original is flushed to `collections.txt.over` (then `-1`, …) and that path is shown, and a no-change edit writes nothing. |
| `shelf.rs` | the shelf: files picked in different folders (right-click, "Add to shelf"), pasted together from the folder menu; pure list logic (injected path rules, unit-tested) + text-file store beside Quick access, menu/clipboard adapter in `menus/shelf_menu.rs`, paste goes through the ordinary paste; a foreign/over-cap file is preserved aside (`.txt.over`, path shown) before a rewrite, and a no-change edit writes nothing. |
| `rowicons.rs` | the icons of the file list: the general icon at once, a file's own read by background threads, the row drawn last first. |
| `sh/` | Shell COM integration: file ops, portable/MTP, clipboard/thumbs, context menu, drag-and-drop (`mod.rs`, `portable.rs`, `fileop.rs`, `rename_sink.rs`, `clip.rs`, `menu_util.rs` = path rules for verbs (working folder, missing files, printing), `verb_guard.rs` = what is answered before a verb runs, `menu.rs`, `bg_menu.rs`, `drop_util.rs`, `drop.rs`, `tab_drop.rs`, `async_drop.rs` = pathless items — a phone, virtual files — transferred on a worker via IAsyncOperation). |
| `share/` | Windows share dialog integration. |
| `shellwin.rs` | Makes the file manager findable as a shell window (`SHOpenFolderAndSelectItems`). |
| `slideshow.rs` | Windows' desktop slideshow (`slideshow.ini`, `Desktop Slideshow` key), moved on by a background thread while Explorer is not the shell (#1934). |
| `startup.rs` | the command line and handing a folder to an open window. |
| `state.rs` | shared types (`Row`, `Hist`, `Tab`, `State`), constants (`MENU_*`, `BIN`) and TLS state. |
| `thumbq.rs` | which picture of a folder is made next: on-screen rows first (pure, tested). |
| `ui/` | window look and controls (`mod.rs`, `frame.rs`, `thumb_rename.rs`, `list_draw.rs`, `overlays.rs` = shortcut arrows and item check boxes (#2759), `groups.rs`, `columns.rs`, `marquee.rs`, `list_proc.rs`, `layout.rs`, `paint.rs`, `status.rs`, `tips.rs`, `chrome.rs`, `nav_pins.rs`, `drives.rs`, `drive_tiles.rs`, `nav_layout.rs`, `nav_paint.rs`, `tests.rs`). |
| `undo/` | Ctrl+Z / Ctrl+Y undo and redo of file operations; `menu.rs` = their rows in the folder's menu. |
| `viewmode.rs` | the named views (extra large, large, medium, small icons, details) and their menu. |
| `wall.rs` | desktop wallpaper painting. |
| `wndproc.rs` | main window procedure (`proc`). |
| `zipx/` | Our own ZIP engine (`mod.rs`, `huffman.rs`, `deflate.rs`, `inflate.rs`, `write.rs`, `read.rs`, `names.rs`). |

`picker/src/` holds the file-only Open dialog: `lib.rs` (public API, `View`, `run`, `open`), `window.rs` (window procedure, layout, controls, navigation, shortcuts), `listing.rs`, `paint.rs` and `main.rs`.
