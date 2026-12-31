# rust-settings

Settings app: Win+I and the bar menus open it instead of Windows Settings (so it works without Explorer). Test with
`scripts\check.ps1 -p rust-settings`; look at it with `scripts\shot-window.ps1 rust-settings out.png`.
It changes real system state (display mode, volume, Wi-Fi, services): run it only for a safe look, not to try risky pages.

The window is `main.rs` (module wiring and entry) plus `types.rs`, `state.rs`, `wndproc.rs`, and feature modules that use
documented Win32 or WinRT calls only: no `reg.exe`, no shell, no strings run as commands. The one exception, like
Defender's MpCmdRun on the Security page, is `netops/apply.rs`: `netsh.exe` by its full System32 path with fixed
argument arrays (adapter enable/disable, IP/DNS), inside the elevated `--net` helper, verified by reading back.

| File or directory under `src/` | What |
|---|---|
| `main.rs`, `types.rs`, `state.rs`, `wndproc.rs`, `events.rs` | entry point and CLI helpers; shared UI/command types; `App` state and constants; main window procedure and its longer arms |
| `rows/` (`mod`, `admin_opts`, `app_meta`, `devices`, `env_vars`, `fonts`, `pen`, `perf`, `sound_scheme`, `system`, `system_opts`, `optimize`, `pages`, `pause_updates`, `restore_point`, `storage_sense`, `system_more`, `touchpad`, `winrust_apply`) | row builders for every page; `system_opts` is the System page (notifications, clipboard, mouse/keyboard, app permissions, gaming, startup apps, Remote Desktop); `optimize` (+ `elevate`, click-to-UAC for its actions: Settings stays unelevated, a click requests administrator rights by default and continues after Yes, `--sid` naming the signed-in user) is its system-slimming section (four switchable debloat groups promo/telemetry/ai/bing with one-click disable/restore, the classic full right-click menu switch on by default) above the CPU/memory/GPU one-click section (`perf`: debloat `perf` group — foreground scheduling, no power throttling, svchost consolidation sized to RAM, background Store apps out, hardware GPU scheduling, Game Mode on, capture/MPO off, standby list purged once; journaled and one-click restored, click requests administrator rights by default; its cleanup row runs debloat `--clean`: standby list purged plus NVIDIA/AMD/DirectX shader caches wiped in the signed-in user's profile, in-use files skipped, no process killing or working-set trimming) and the one-click optimization rows (fixed-argument runs of the installed debloat/purge exes, second click before removing apps); `fonts` is the read-only installed-fonts list at the end of Personalization (HKLM+HKCU Fonts keys; install/remove jumps to `ms-settings:fonts`); `pause_updates` is the Windows Update page's pause picker (not paused / 1–5 weeks, the native limit): the six ISO 8601 UTC values under HKLM `WindowsUpdate\UX\Settings`, written through one UAC prompt into this exe again (`--pause-updates <weeks>`) and read back; `env_vars` is the System page's environment variables (user variables under HKCU `Environment` really edited through the prompt, type preserved and read back, `WM_SETTINGCHANGE` broadcast; machine variables edited the same way through one UAC prompt (`admin_opts`, which also carries Remote Desktop, machine startup entries, Fast Startup and Windows Update installs: Settings stays unelevated, a click requests administrator rights by default and the result is read back)); `restore_point` is the System page's System Protection section (create a restore point now through the documented WMI `SystemRestore.CreateRestorePoint`, one UAC prompt into this exe again `--restore-point`, background thread, verified by a new sequence number read back, the native 24-hour skip said out loud and never bypassed; protection on/off, disk space and restoring itself stay labelled jumps to the system dialogs); `pen` is the System page pen section after the touchpad (writing hand via `MenuDropAlignment`, visual effects/cursor bits of `PenVisualization`, both read back; pen button/menu stay a labelled jump); `sound_scheme` is the Sound page scheme picker (Windows Default / No Sounds: every program event's `.Current` under HKCU `AppEvents\Schemes\Apps` rewritten and read back, the scheme name written last and left unchanged on any refusal; per-event sounds stay a labelled jump to the classic Sound dialog); `winrust_apply` only applies an update the notification offered (`winrust-update://apply/…`) — there is no WinRust Updates page |
| `overview/` (`mod`, `layout`, `state`, `paint`) | the first view: cards with the most used controls, on live data read in a thread |
| `sidebar.rs`, `chrome.rs` | the sidebar with its search and badges; the window's own caption buttons and scroll thumb |
| `glass/` (`mod`, `back`), `fx.rs`, `frame.rs` | cards, sliders and switches, the backdrop behind them; animations and their pacing |
| `draw/` (`mod`, `paint`, `ink`, `rows`, `values`, `popups`, `cache`, `video`) | colours (`theme`) and shapes, one frame, its texts, page rows, their cached values, bottom bar and open list, GDI caches |
| `bright.rs` | brightness of the selected display (its own panel, or DDC/CI for a monitor on a cable) |
| `handlers.rs`, `input/` (`mod`, `nav`, `commands`) | window-procedure helpers; clicks, navigation, and command dispatch |
| `labels/` (`mod`, `picker`), `prompts.rs`, `fields.rs` | formatted values, `ms-settings:` routing, and dropdown picker; text prompt and Wi-Fi dialogs; the text fields' key handling |
| `find.rs` | what the sidebar's search finds: rows by the labels the pages have in memory; opens a result's page with the row in view and marked |
| `sys.rs`, `look.rs`, `default_apps.rs`, `region.rs`, `window_state.rs` | registry reads/writes; WinRust style/appearance choices; default apps status; Windows Geo region + regional format; the window's saved place |
| `display/` (`mod`, `config`, `arrange`) | resolution, refresh rate, orientation, DisplayConfig topology/DPI/HDR, and monitor arrangement |
| `audio.rs` | volume, mute, device lists (uses `winrust-common` feature `audio`) |
| `netdata.rs` | the Network page's data, read in a thread (`WM_NET`) |
| `net.rs`, `netops.rs` + `netops/apply.rs`, `wifi/` (`mod`, `profile`), `hotspot.rs`, `bt/` (`mod`, `device`) | adapters (incl. disabled, category, static-DNS), adapter actions (enable/disable, DHCP renew, DNS flush, IP/DNS reset or public DNS, private/public; `--net` elevated helper), WLAN API and XML profiles, mobile hotspot, Bluetooth radios/pairing/audio |
| `power.rs`, `power_mode.rs`, `disk.rs` | battery, power plan, lid/timeout actions; power mode row; drive info and free space |
| `security/` (`mod`, `ops`, `wmi`, `defender`, `status`, `cards`, `icons`, `paint`, `rows`), `wu.rs` | Security Center, WMI/Defender CLI, security page cards/painting/rows; Windows Update Agent |
| `wall/` (`mod`, `link`, `address`, `download`, `image`) | a solid color as the wallpaper and keeping a picture as the wallpaper; the rows for wallpaper sites and a copied link; which addresses may be opened; the download (WinINet); whether the picture is complete |
| `backdrop.rs` | the desktop picture, on every display or on one |
| `live/` (`mod`, `engine`, `grid`, `remove`) | local video wallpapers and Wallpaper Engine Workshop integration (played by `plugins/rs-wallpaper`) |
| `ext/` (`mod`, `proxy_vpn`, `cleanup`, `night`, `apps`, `app_sizes`), `menu.rs` | proxy, VPN, disk cleanup, night light, installed apps and sizes; right-click menu extensions |
| `printers.rs` | Devices & printers page: spooler printer list, default printer, queue/properties/preferences and add-printer via printui, device tools (wintools when installed), input-device and more-system entries into Windows Settings |

A frame draws its shapes first and all its texts in one pass at the end (`Ink`): every Direct2D pass copies the whole window, so
do not call `text()` per row. Values of the rows on screen are cached between frames; `stale()` drops them after every message
that can change something. Painting never waits for the compositor (`frame.rs` paces it). Check that a frame of a new view stays
near 10 ms at 1515 x 1110.

A page that has no own implementation opens Windows' Settings page (`common::settings`), which works only while Explorer is the shell.
