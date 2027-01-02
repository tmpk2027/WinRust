# ADR-0003: Layout presets — built-ins, own slots, strict parsing, read-back

Status: accepted (2027-01-02, at the owner's request for custom layouts).

## Context

"My presets" already saved three looks (style, bar, island alignment/size, colours,
pinned-apps order) on the Personalization page. What was missing for a layout scheme:
ready-made presets, the desktop icons/grouping and the top island's sizes in the pack,
an entry on the Taskbar page, and honest failure — the old parser silently repaired a
damaged section (clamped numbers, defaulted enums, a half-written section read as an
empty slot), and applying never checked that the values landed.

## Decision

- One preset type (`common::style::LookPreset`) for both: four built-ins in code
  (colour glow centred, Apple dock, compact, large & comfortable) and the user's three
  own slots in `look-presets.txt`. No parallel layout system.
- A preset additionally packs the desktop icons (scale, label size, spacing, icon
  style, label lines, shortcut arrow, smart grouping on/off) and the top island's
  resting/expanded size ids — the existing value files, written through the same paths
  Settings uses, with the desktop/bar broadcasts so a switch takes effect at once.
- Desktop grouping is its on/off switch only. Custom group definitions in
  `desktop-groups.txt` are never rewritten by a preset; switching flips the `enabled`
  line and keeps every other line. A groups file that cannot be read fails the apply
  step instead of being replaced by a bare `enabled` line.
- Built-ins carry no colours and no pinned-apps lists; Settings fills those from the
  current layout before applying, so a built-in never clears the user's colours or
  reorders pins. Built-ins cannot be deleted or overwritten; copying one into an own
  slot makes it editable/clearable there.
- Parsing is strict: a present section that is incomplete, out of range, duplicated,
  or carries an unknown key is a corrupt slot with the offending key named. It is shown
  as corrupt, applying it changes nothing and says so, and its raw text is preserved
  when another slot is saved/cleared — only overwriting or clearing that slot removes
  it. Unknown sections outside the slots are likewise preserved verbatim. The cost is
  forward compatibility: a section written by a newer build with new keys reads as
  corrupt in this build rather than applying partially and claiming success.
- The desktop/top-island keys are all-or-none. A preset saved before they existed has
  none, loads fine, and applying it leaves the desktop and top island as they are
  instead of resetting them to defaults.
- Applying reads everything back with fresh caches and names any key that did not land
  or did not match; success is reported only when the read-back matches the preset.
  Parts a preset does not carry are not compared.
- Entry points: Personalization and the Taskbar page show the same rows
  (`preset_rows::rows()`), built-ins first, then the own slots.

## Consequences

- A hand-edited or half-written `look-presets.txt` can no longer masquerade as a
  working preset; the user is told which key is wrong and how to replace or delete it.
- Switching layouts is one tap and immediate, but the pinned-apps order may still need
  a bar refresh/restart to show, and deleted pin shortcuts are not recreated — the
  apply message says both.
- Icon positions on the desktop are not part of a layout preset; they keep their own
  save/restore history in rust-explorer (`layouts/`).
