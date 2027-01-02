# topbar

The taskbar replacement. `main.rs` declares modules, Win+X tables, and `main`, while `bar_state.rs`, `layout_state.rs`, `bar_proc.rs`, `bar_timer.rs`, `bar_input.rs`, `bar_click.rs`, and `startup.rs` hold the bar's core state, dispatch, and startup loop; `fly/mod.rs` is the flyouts (Start, Wi-Fi, volume, calendar). Do not start the bar to try a change unless asked: it hides the Windows taskbar. Test with `scripts\check.ps1 -p topbar`.

| File under `src/` | What |
|---|---|
| `agent/` | Claude Code in the island: `topbar --hook` (the client, run by Claude Code with the user's rights) talks to the elevated bar over a named pipe (`pipe.rs`), `event.rs` (pure), `hooks.rs` (settings.json; written only by `topbar --claude-hooks on/off`, never elevated). The card is `island/card.rs`. No answer always means "ask in the terminal". |
| `activate/` | bringing a window to the front, opening and closing apps. |
| `alt_order.rs` | Alt+Tab order for the switcher |
| `anim.rs` | easing, hover and press animation, the bar sliding in and out. |
| `grow.rs` | hover/click feedback: the element's own icon/text grows past its cell/capsule, no background fill (flyout/menu rows keep their highlight via `glow`); island buttons and Launchpad tiles grow their glyph/icon the same way. Capsule gaps hit nothing (`buttons/layout.rs`, `second/layout.rs` Side gap). Colour-glow flow is screen-paced ~30 fps (`paint::flow_due`, timer 51 on primary and secondary bars). |
| `curves.rs` | the shared window-transition curves (ease-out arriving, ease-in leaving, ease-out-back panel rise), pure. |
| `dragbar.rs` | dragging the bar by an empty spot: snap to any edge (side.txt) or leave it floating (`topbar-bar-pos.txt`, no reserved strip); panels open toward the roomier half. |
| `edge.rs` | the pointer at the screen's edge: when the hidden dock comes back or leaves. |
| `assist/` | Tools3000-style helpers: OCR/translate/flow keys launching wintools, text expansion (`expand.txt`), keyboard remapping (`remap.txt`, mouse not mapped), file-dialog folder jump; typing features off by default, hook reads a cache and injects via a worker (`mod.rs`, `rules.rs` pure, `act.rs`, `dialog.rs`). Settings rows are `settings/tools_rows.rs`. |
| `hotcorner.rs` | hot corners: the pointer resting in a screen corner (every monitor, a dwell first, off by default) runs an action; the settings rows are `settings/hotcorner_rows.rs`. |
| `app_icon.rs` | The app-icon size rule, kept free of Windows calls so it can be tested on any host. |
| `appmenu/` | the right click menu of a button and moving the bar between monitors. |
| `apps/` | programs, shortcuts, package ids and their icons. |
| `arrange.rs` | cascade/stacked/side-by-side + undo, and Lock Dock icons (`Opt::LockDockIcons`, DeskGlaze): `arrange::locked()` gates every drag-reorder/group/ungroup of bar buttons, tray icons (bar + overflow) and Start pinned tiles; clicks still open. Legacy `topbar-lock.txt` migrates in `options.rs`. Secondary/Mac-secondary bars have no button drag-reorder to gate. |
| `bar_click.rs` | primary bar click dispatch. |
| `bar_input.rs` | mouse, wheel, button drag, and capture handlers for the main bar window. |
| `bar_proc.rs` | main bar window procedure (`wndproc`). |
| `bar_state.rs` | core bar constants, option table, and shared thread-local/atomic state. |
| `bar_timer.rs` | `WM_TIMER` dispatch for the main bar window. |
| `buttons/` | the window list, the buttons, their order, layout and hit testing. |
| `clip.rs` + `clip/` | Win+Shift+S: interactive snip overlay (`actions.rs`, `capture.rs`, `draw.rs`, `input.rs`, `paint_view.rs`, `wnd.rs`), Region/Window/Full, inline annotations (Pen/Box/Arrow/Blur), Pin, Edit, Save, Copy. Win+Shift+R opens it on Video: the selection is recorded by `rec.rs`. `topbar --clip [video]` opens it without a bar. Its Board button (or `topbar --board`) opens `clip/board.rs`: full-screen demo whiteboard on the pointer monitor (transparent/white/black/picture background, pen/eraser, mouse pass-through with a separate toolbar window, PNG snapshot, recording through `rec.rs`). |
| `clip/ui.rs` | Pure layout, hit-testing, and geometry for the snip overlay (host-tested). |
| `clock.rs` | clock texts, their settings, and the Discord badge. |
| `days.rs` | Days off, moved working days and day names of the calendar flyout, from the user's `%APPDATA%\topbar-days.txt` (format: `docs/calendar-days.md`) |
| `dim/` | optional idle taskbar dimming (`mod.rs`, `state.rs`): smoothstep fade after mouse leaves, reveal on hover/keys/flyouts/menus, paused under fullscreen |
| `discord.rs` | Discord's unread count, read from its window title ("(3) Discord \| Friends"). Under Explorer the app's own ove |
| `emoji.rs` | Win+. / Win+; without Explorer (#581): borderless Windows 11 Fluent emoji & symbol picker. Captures the foregr |
| `emoji_data.rs` | Generated from Unicode emoji-test.txt (fully-qualified, base emojis). |
| `events.rs` | window events and the keyboard hook helpers. |
| `file_manager.rs` | The old File Explorer shortcut and the default Rust shortcut are aliases only while Rust Explorer handles fold |
| `fit.rs` | how long the bar must be to fit its buttons (pure, tested) |
| `fly/mod.rs` | Own flyouts instead of the stock Windows ones: Start, Wi-Fi, volume, battery, calendar (`state.rs`, `sync.rs`, `layout.rs`, `pos.rs`, `panel.rs`, `open.rs`, `actions.rs`, `actions_panel.rs`, `wnd.rs`, `wnd_mouse.rs`, `wnd_key.rs`). |
| `fly/appicons.rs` | loading icons of the Start list in the background. |
| `fly/calendar.rs` | the month grid and reminders. |
| `fly/rem_rows.rs` | which reminders of the picked day are in view, and the wheel over them. |
| `fly/draw.rs` | drawing the flyouts. |
| `fly/hover.rs` | which rows of Start a moving pointer repaints. |
| `fly/menus.rs` | context menus and the output device list. |
| `fly/radio/` | Wi-Fi networks, the radio and brightness. |
| `fly/start/` | Start: the app list, groups, search scoring and pins (`mod.rs`, `catalog.rs`, `favorites.rs`, `filter.rs`, `layout.rs`, `loader.rs`, `pins_io.rs`, `start_tests.rs`). `cmd.rs`: keyword commands in the search box (`timer 10`, `calc 1+2`, `gh`/`yt`/`web` + words) as one synthetic row before the apps. |
| `fly/start_pins_ui/` | Start pinned-page layout, drag-and-drop, open group overlay, and inline group rename (`mod.rs`, `drag.rs`, `drag_drop.rs`, `group.rs`, `layout.rs`, `nav.rs`, `rename.rs`). |
| `fly/tiles.rs` | the quick settings tiles, sliders and the media card. |
| `fly/uninstall.rs` | "Uninstall" of Store apps in the right click menu of Start: which packages may go, the question, the removal. |
| `fullscreen/` | getting out of the way of full screen windows. |
| `genie.rs` | Muelle-style Genie minimize into the button and unfold on restore from the bar (Opt::GenieMin, off by default): DWM thumbnail strips, frame-paced, any failure falls back to the system transition. |
| `ontop.rs` | Always on top (Win+Ctrl+T, `BarAlwaysOnTop` in the shortcut registry): pins/unpins the foreground window, island toast says which; our own windows and the desktop are refused out loud. |
| `gesture.rs` | three-finger touchpad swipes: which gesture a stream of contacts (in mm) is, per direction the bar takes (pure, tested). |
| `geometry.rs` | where the bar and its parts go: sides, floating mode, DPI scaling and widths. |
| `grouping.rs` | Which taskbar buttons windows share. One button per app, but a generic host process (Store apps in Application |
| `launchpad/` | Launchpad (Ctrl+Alt+L, `BarLaunchpad`): a full-screen app grid over Start's own app list and icon cache (`fly::pad_apps`), typing filters with Start's ranking (`ime.rs`: preedit in the pill, candidate list under it, composing keys are the IME's); `grid.rs` is pure. Ctrl+Alt+H (`BarDesktopIcons`) hides/shows Explorer's desktop icons (`desk_icons::toggle_icons`). The countdown pill is a life widget (`widgets/life.rs`, `topbar-countdown.txt`). |
| `hist/` | Clipboard history, Alt+V (DeskBox; Win+V fallback while Explorer is down, #171): texts, images and copied files (`CF_HDROP`), typing searches text/paths and pictures by offline-OCR words (`Windows.Media.Ocr`, index in `%APPDATA%\topbar-clip-ocr.txt`, sensitive reads masked, unsearchable, and in no category but All). Category tabs All/Text/Images/Files/Colors (click, Ctrl+Tab, Left/Right; a copy that is only a colour — `#RGB(A)`/`#RRGGBB(AA)`/`rgb()`/`hsl()` — is a colour card with a swatch, derived at display time so old history/pins need no migration). Files: `mod.rs`, `classify.rs`, `clipboard.rs`, `files.rs`, `ocr.rs`, `search.rs`, `keys.rs`, `card.rs`, `draw.rs`, `layout.rs`, `pack.rs`, `panel.rs`, `persist.rs`, `store.rs`, `trash.rs`, `wnd.rs`, `hist_tests.rs`. |
| `icon_contrast.rs` | readable variants of tray and app icons |
| `island/` | the Dynamic Island (`mod.rs`, `draw.rs`, `feed.rs`, `gfx.rs`, `layout.rs`, `tick.rs`, `wnd.rs`): a pill (or a notch hanging from the top edge) in the middle of the top of the primary screen. HUD changes carry a priority (`Prio` in `mod.rs`): reminder / verification code > screenshot > notification > volume / brightness; a lower one never covers a higher one still showing |
| `lang.rs` | the keyboard layout button |
| `launch.rs` | starting our other programs and media keys. |
| `layout_state.rs` | layout structs, drag/slide state, shell hook helpers, and attention blink state. |
| `link.rs` | Which network icon the bar shows: the connection in use, not just any adapter that happens to be connected. Pu |
| `lowbat.rs` | The low battery notice while Explorer (which shows Windows' own) is not there: once at 15 % and once at 10 % in a discharge |
| `mac/anim.rs` | macOS dock periodic tick and bounce animations. |
| `mac/corner.rs` | macOS dock hot-corner window and window overlap helpers. |
| `mac/draw.rs` | macOS dock paint pass. |
| `mac/icons.rs` | macOS dock GDI+ icon bitmap cache and drawing. |
| `mac/labels.rs` | macOS dock app names, hover labels, and clock text. |
| `mac/mod.rs` | macOS dock sizing, status layout, bell, width animation, and submodule re-exports. |
| `mac/shapes.rs` | macOS dock rounded primitives and vector glyphs. |
| `mac/system.rs` | macOS dock welcome page, user avatar, DIB helper, and update-aware power actions. |
| `notif.rs` | The notifications under the calendar (#126): Windows keeps them, UserNotificationListener reads and dismisses |
| `options.rs` | the settings files and use counters. |
| `paint/` | drawing the bar (`mod.rs`, `bar.rs`, `icons.rs`, `logo.rs`, `surface.rs`, `vertical.rs`, `paint_tests.rs`). |
| `pinmatch.rs` | Which pin a window belongs to: the rule that puts a window on a pinned button, kept apart from the Win32 code |
| `pins.rs` | pinned apps: load, pin, unpin, drop a file on the bar. |
| `placement/` | the work area and how windows fit around the bar. |
| `popups.rs` + `popups/` | the small flyout popup and the hover tooltips (`bright_osd.rs`, `fly_wnd.rs`, `notice.rs`, `notice_draw.rs`, `overflow.rs`, `tip_wnd.rs`, `vol_osd.rs`). |
| `power.rs` | the power button, its menus and the keys in front of the pins. |
| `preview_material.rs` | Per-pixel background for the two window preview popups. A normal DWM window, rather than a layered window, kee |
| `progress.rs` | an app's progress on its button (ITaskbarList3), drawn over the icon's lower edge. |
| `ptp.rs` | a precision touchpad's HID reports put together into frames of contacts in mm (pure, tested). |
| `quick/` | the quick settings states and switches |
| `quiet.rs` | "Do not disturb": the switch `common::quiet` as the bar sees it. Ask `quiet::on()` before showing anything the user did not ask for. |
| `rec.rs` | screen recording: the session, its frame and the small window with the time, Pause and Stop. Recording tests need an unlocked desktop: `cargo test -p topbar --bin topbar recording_ -- --ignored --test-threads 1` |
| `rec/gpu.rs` | the pictures through Desktop Duplication, all on the graphics card (a 4K screen is too slow through GDI, the fallback in `rec.rs`) |
| `rec/mp4.rs` | the MP4 file through Media Foundation (its DLLs are loaded by hand: "N" editions have none) |
| `rec/plan.rs` | sizes, bit rate, clock, filling silence, mixing the two sounds, where the small window goes (pure, tested) |
| `rec/sound.rs` | what the computer plays (WASAPI loopback) and, when it is switched on, the default microphone |
| `rem.rs` | Reminders of the calendar flyout: added for a day with "HH:MM text", kept in `%APPDATA%\topbar-reminders.txt`; `rem/text.rs`: a reminder as a line of the file; `rem/repeat.rs`: the days a repeating one falls on and its next time |
| `run/` | the keyboard hook and the Win-key shortcuts (`mod.rs`, `desktops.rs`, `hook.rs`, `hook_match.rs`, `hook_shortcuts.rs`, `synth.rs`, `run_tests.rs`) |
| `second/` | a bar on every other monitor (#124), like Windows 11's (`mod.rs`, `dock.rs` and `dock_mouse.rs`: the Oxid dock there, `draw.rs`, `layout.rs`, `monitors.rs`, `wnd.rs`, `second_tests.rs`); the ordinary and vertical bars carry the network icon between tray and clock (the main bar's click and right-click menu, hidden with it by `Opt::NoNet`). |
| `settings/dock_rows.rs` | Bar mode choice (Dock/islands/taskbar, `common::style::try_set_bar_mode`) and, in Dock mode, its position (bottom/left/right), auto-hide, hover magnification, Recycle Bin entry, size and opacity — all the shared settings, no duplicate state. Bottom Dock is the macOS shelf (`mac/`), left/right is the vertical bar. |
| `settings/` | the bar's settings window (the gear, "Bar settings" in the bar's right-click menu): sections on the left, the |
| `shared.rs` | shared helpers. Start threads with its `spawn` / `spawn_one`: `std::thread::spawn` ends the bar when Windows is out of memory. |
| `shot/` | PrtSc screenshots without Explorer |
| `slider.rs` | The quick-panel sliders' arithmetic, on its own so the rules can be tested without Windows. / The brightness a |
| `snap/` | snapping, sticking and tiling windows. |
| `tiler/` | automatic tiling while switched on (Win+Alt+Y): `layout.rs` (geometry) and `store.rs` (the saved file) are pure, `places.rs` which window goes where, `windows.rs` is the Win32 side, `actions.rs` the keys and drags, `anim.rs` its own thread that glides windows (Hyprland's curve; off with Windows' animation effects), `ring.rs` the gradient ring around the tile in front, `mod.rs` the state and layout. Synced from `refresh_buttons`; puts every window back when switched off or the bar closes. `%APPDATA%\topbar-tiler.txt` keeps the switch, layout and places from before tiling. |
| `snip.rs` | which capture hotkey the bar takes for itself |
| `start_pins/` | Start menu Pinned Start Apps and Pinned Groups: pure data model, persistence, and drop-zone math (tested on the host). |
| `startup.rs` | process startup, CLI modes (`--restore`, `--shot`, `--clip`, `--preview`), and main message loop. |
| `start_program.rs` | the program that Start and the Win key open instead of our Start (a setting). |
| `status/` | volume, battery, network and other status readings |
| `swipes.rs` | Windows' own three-finger swipe setting and the directions the bar takes over from Explorer; the backup file and how a run that was killed is recovered (pure, tested). |
| `switcher.rs` | the Alt+Tab grid. |
| `taskbar.rs` | hiding the stock Windows taskbar and bringing it back. |
| `thumbs/` | window cards with live DWM previews for Alt+Tab and app-button hover (#92) (`mod.rs`, `cards.rs`, `icons.rs`, `preview_click.rs`, `preview_draw.rs`, `preview_state.rs`, `preview_wnd.rs`, `thumbs_tests.rs`). |
| `touchpad/` | the swipes taken over from Explorer (`mod.rs`, `setting.rs`, `input.rs`): while the bar runs it sets those directions to "Nothing" in Windows' setting and tells Explorer (its settings cache, as Settings does), the user's values come back on exit / `--restore`; Raw Input, frames, acting on a swipe. `live_swipe_setting` (ignored; two tests, one with a hidden window in the bar's place) tests the close, kill and restore paths against the real registry and Explorer. |
| `tray/hover.rs` | tray icon hover tooltip state and delayed refresh. |
| `tray/mod.rs` | the tray host window lifecycle and Explorer watcher (`msg`, `proc`, `order`, `hover` submodules). |
| `tray/msg.rs` | `Shell_NotifyIcon` tray icon message parsing and updates. |
| `tray/order.rs` | tray icon clicks, bar vs overflow ordering, and persisted overflow order. |
| `tray/proc.rs` | tray host window procedure, appbar queries, and icon bounds. |
| `tray_icon.rs` | The rule for a tray icon update (NIF_ICON), kept free of Windows types so it can be tested on any host. |
| `week.rs` | the week number of a date by the region's rule (pure, tested) |
| `widgets/desk.rs` | DeskBox-style desk widgets (ideas only, GPL): to-do checklist menu (add/tick/delete, `topbar-todo.txt`), sticky note (`topbar-note.txt`), weather/music menus (real Open-Meteo state, SMTC controls), and folding all life pills into one capsule pill (`topbar-widget-capsule.txt`, click unfolds). |
| `widgets/muelle.rs` | Muelle extras on the widget poll: break reminder (45 active min), wallpaper rotation (30 min), accessory low-battery note; each off by default. |
| `widgets/net.rs` | the network speed: adapter counters read on a worker. |
| `widgets.rs` | widgets: the built-in processor and memory ones (#205) and the mods'. The `widget` blocks of the mods run in r |
| `wmi.rs` | WMI over COM: what used to be a PowerShell `Get-CimInstance` (~0.5 s and a new process per call). / Connects t |
| `workarea.rs` | The strip the bar reserves on a monitor: pure geometry, kept apart from the Win32 code so it also compiles and |
