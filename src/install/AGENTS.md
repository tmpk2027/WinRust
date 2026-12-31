# src/install

What each plugin changes in Windows and how that is undone. Used by the window and the command line, so both do the same thing.
**Changing this code changes real systems**: read `docs/agents/gotchas.md` first and do not run `install`, `uninstall`, `update` or
`rollback` unless a person asked. To see what a plugin touches: `scripts\install-touches.ps1 <plugin>` or
`plugin-launcher install <plugin> --dry-run --json`.

| File | What |
|---|---|
| `mod.rs` | helpers (`out`, `run`, `soft`, `log`, `reg_dword`, `reg_str`), the embedded payload (`with_payload`), `install_plugin`, `uninstall_plugin`, `rollback` |
| `journal.rs` | `Journal`: writes the old value down before every change (`set_reg`, services, files); uninstall replays it |
| `session.rs` | whose HKCU to write when UAC was answered by another administrator |
| `put.rs` | copies an unpacked exe into place (test target) |
| `search.rs` | rust-search: service task, Alt+Space launcher, disables Windows Search unless its switch (`KeepWindowsSearch`) keeps it |
| `taskmgr.rs` | rtaskmgr-win32: IFEO Debugger for `taskmgr.exe`, rs-du next to it |
| `topbar.rs` | topbar, reshell hotkeys, PowerShell profile block (`profile.ps1`) |
| `lyrics.rs` | the mod file that starts Rusty lyrics, installed with topbar (test target) |
| `explorer/` | rust-explorer as folder handler and (with rs-shell) shell (`mod.rs`, `service_trim.rs`, `folder_bindings.rs`, `folder_backup.rs`, `service_control.rs`, `service_state.rs`, `dword_snapshot.rs`, `guests.rs`) |
| `tools/` | wiztree, photoview, rust-settings, debloat, purge, wintools, wintools (`mod.rs` shared helpers, `wintools.rs`, `apps.rs`) |
| `liquid_island.rs` | liquid-island: optional LiquidNotch form component marker for topbar (bulk: false; dormant without it) |
| `trial.rs` | topbar trial: runs for a while, then the taskbar is put back |

## Rules

- Save the old value in the journal **before** you write a new one (`Journal::set_reg` and friends). A change with no journal entry cannot be undone.
- An install that fails on a first install is rolled back by `install_plugin`; on an update it must leave the working copy alone.
- Non-fatal problems go to `soft(what, result)`: they become a warning count and a line in `install.log`.
- The installer is per-user by default (`asInvoker`, `%LOCALAPPDATA%\Programs`): no UAC for install/update/uninstall.
  System-wide takeovers (HKLM IFEO, services, AutoRestartShell, service trim, debloat/purge system parts, legacy
  Program Files cleanup) run only in an optional administrator run and are otherwise skipped with a plain warning.
  Anything a user could write must not decide what runs as SYSTEM or elevated: no SYSTEM/Highest tasks point at
  per-user exes, and the journal is split — HKCU entries in the user journal, HKLM/service entries only in the
  legacy administrator journal under Program Files, never replayed from the user file.
- Reverse install order matters in `rollback`: rust-explorer (which switched Explorer off) goes before topbar.
- Pure logic that can be tested goes in its own file with a `[[test]]` entry in the root `Cargo.toml` (only `std` and `t!`/`tf!` inside).
- A new plugin: file here, `mod`/`pub(crate) use` lines in `mod.rs`, entry in `PLUGINS` (`src/main.rs`), `targets()` and (if `bulk: true`) `plugin_files()` in `src/update/release_targets.rs`.
