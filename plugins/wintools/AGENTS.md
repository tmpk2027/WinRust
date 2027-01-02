# wintools

One exe (`wintools.exe`) that holds Notepad, Calculator, Registry Editor, Event Viewer, Device Manager, Disk Management, the media
player, the notification card, OCR, the translator and action flows; the first argument picks the tool
(`wintools <notepad|calc|regedit|events|devices|disks|player|notify|ocr|translate|flow> [args]`).
`ocr`/`translate`/`flow` are not in the icon table (app.rc ids 1..8): they run with `gui::ICON` 0 and the default icon.
The installer also registers it as the stand-in for the Windows programs through IFEO (`redirect.rs`; `mmc.exe` only for
eventvwr/devmgmt/diskmgmt.msc, the rest passes through).
Test with `scripts\check.ps1 -p wintools`.

Disk and registry tools change a real system: `disks/` formats and deletes partitions, `regedit/` and `regperm.rs` write the
registry. Do not run those paths to try a change; test pure logic only. Every registry delete is backed up to a `.reg` first: keep that.

| File under `src/` | What |
|---|---|
| `main.rs` | argument dispatch; tool order = icon resource ids in `app.rc` |
| `gui/` | the Win32 wrappers every tool uses: window, controls (`controls.rs`), dialogs (`dialogs.rs`) |
| `theme/`, `anim.rs`, `draw.rs`, `look_order.rs` | painting in the style from `common::style` (`theme/mod.rs`, `theme/paint.rs`); motion; hand-painted surfaces; RichEdit look order |
| `notepad/`, `richedit.rs` | tabbed RichEdit editor (`mod.rs`, `actions.rs`, `codec.rs`, `conflict.rs`, `context.rs`, `face.rs`, `moves.rs`, `place.rs`, `state.rs`, `tabs.rs`, `wrap.rs`) and the declarations `windows-sys` lacks |
| `calc/` | standard, scientific, programmer, converter (`mod.rs`, `eval.rs`, `history.rs`: the list of results and its menu, `keys.rs`: what the buttons type, `num.rs`: whole numbers kept exact, `ui.rs`) |
| `regedit/`, `regsearch.rs`, `regperm.rs` | registry editor (`mod.rs`, `ops.rs`, `value.rs`, `multi.rs`, `address.rs`: the path field, `context.rs`: the right-click menu), search, permissions |
| `events.rs`, `events/copy.rs`, `events/message.rs` | event log viewer, an event on the clipboard and the right-click menu, the publisher's text of an event |
| `devices.rs`, `devices/menu.rs`, `disks/` | Device Manager and its right-click menu, Disk Management (`disks/mod.rs`, `disks/ops.rs`, the picture in `disks/map.rs`, the right-click menu in `disks/menu.rs`) |
| `player/` | audio and video through Media Foundation (MFPlay): `mod.rs`, `gdip.rs`, `icons.rs`, `layout.rs`, `media.rs`, `paint.rs`, `playlist.rs`, `state.rs`, `wndproc.rs` |
| `notify/` | `notify <title> <text> [--open <file or link>]` card and history (`mod.rs`, `centre.rs`, `history.rs`, `toast.rs`) |
| `ocr/` | `ocr [image file]`: offline recognition of the clipboard image (DIB or PNG) or the file (`Windows.Media.Ocr` from the user's profile languages, language shown; `decode.rs` WIC-decodes upright incl. webp/heic with their codec, `engine.rs` shrinks to the engine limit and composites transparency over white) |
| `translate/` | `translate [text…]`: translation window; the free MyMemory API over WinINet (`api.rs`: script detection, chunking, answer parsing) — the text leaves the PC, the window says so |
| `flow/` | `flow`: user-built action flows (open/wait/type/keys/url/copy) in `%APPDATA%\WinRust\flows.txt` (`model.rs` format + key names, `run.rs` executor on its own thread) |
| `redirect.rs` | standing in for Windows programs (IFEO) |
