# ADR-0002: Extra Widgets, the 100+ Catalog, and the Credential Boundary

Status: Accepted
Date: 2026-12-31

## Context

A LumaBar/Smooth-inspired pass asked for optional effects and pills: icon
magnification, eight themes, true glass refraction, top/bottom placement, AI
quota, Gmail, VPN, gold/silver, smart home, Notion, a power menu, shortcuts,
and 100+ optional widgets. An audit of the local (unpushed) tree found most of
it already real, so only the gaps were built:

| Asked | Already in the tree (audited, untouched) |
|---|---|
| Icon magnification | macOS-dock hover magnification to 1.35x with neighbour falloff (`mac/draw.rs`), bar hover/running grow (`paint/bar.rs`) |
| Eight themes | 15 styles in `common/src/style` (`Style::ALL`), saved templates and share codes |
| True glass refraction | `liquid/` + `vendor/rust-glass`: backdrop capture, refraction and outer refraction in the material |
| Top/bottom placement | `Side::{Top,Bottom,Left,Right}`, drag-to-edge snap, floating mode |
| AI quota | `AiWidget` pill reading `topbar-ai-quota.txt` (file-fed on purpose: no service key is read) |
| VPN | Quick-settings tile: Mullvad CLI plus Windows RAS entries (`quick/vpn.rs`) |
| Power menu | `power.rs` pill, menus, order setting, Start power buttons |
| Shortcuts | `common/src/shortcuts` registry and catalog, unified management |
| 100+ widgets | Only ~16 built-in pills plus the mods' widget blocks — a real gap |

Missing entirely: Gmail, gold/silver, smart home, Notion. The magnification
and refraction have no dedicated on/off switch; adding one means editing the
paint/island/common surface files other work is actively changing, so that is
deferred rather than forced into a conflicting edit.

## Decision

1. **One isolated module.** The new pills live in
   `plugins/topbar/src/widgets/extras/` (`mod.rs`, `http.rs`, `catalog.rs`),
   each under the ADR-0001 300-line ceiling. Wiring is four small seams only:
   the pill list in `widgets.rs` (line-neutral, it is grandfathered), one
   click arm set in `bar_click.rs`, one tooltip delegation in
   `widgets/draw.rs`, and five toggles in `settings/island_rows.rs`. No
   paint, island, or common file is touched.
2. **File switches, not new `Opt` entries.** Each pill is off by default
   behind its own `topbar-widget-<name>.txt` switch file, so the shared
   option table in `bar_state.rs` does not grow and a hand edit works like
   the settings toggle. Consequence: the settings window's reset-all does
   not clear these five switches yet; that file was being edited in parallel.
3. **Real data or an honest dash.** Gold/silver uses gold-api.com's keyless
   spot endpoint. Gmail (Gmail API unread count), Home Assistant (one
   entity's state) and Notion (database page count) need the user's own
   credential in the pill's config file; until then the pill says "needs
   setup" in the UI language instead of showing a made-up zero. A failed or
   expired credential shows the failure mark and keeps the last real text.
   Tokens are read only from that one file, sent only as an `Authorization`
   header to that one service, and never shown, logged, or put in a URL
   (URLs with userinfo are refused in `http::split_url`).
4. **The catalog is local readings, not filler.** `catalog.rs` offers 100+
   selectable ids (clock fields, UTC offsets, per-drive shares, memory,
   uptime, folder counts, …); the user picks up to four in
   `topbar-widget-catalog.txt` and they join into one pill. Unknown ids are
   skipped, unreadable values show a dash, nothing leaves the machine, and
   no command from a file is ever run (the bar is elevated).
5. **Pure logic is unit-tested.** URL splitting, config parsing, Notion
   counting, catalog id uniqueness/count, pick filtering, and date math have
   tests beside the code; the Win32/HTTP edges stay thin.

## Consequences

- New pills cannot break the existing ones: they append after the life pills,
  are never folded into the capsule, and each fetch runs on a worker with its
  own cache and busy flag.
- Gmail's OAuth access token expires in about an hour; without a refresh flow
  (which would need a client secret and a browser sign-in) the pill will show
  the failure mark until the user pastes a fresh token. This is stated in the
  config template and the settings hint, not hidden.
- Follow-ups when the surface files are free: magnification and refraction
  switches, reset-all coverage for the five switch files, and a Gmail refresh
  flow if the user wants one.
