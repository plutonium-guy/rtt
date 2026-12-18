# Intuitive UI pass — Design

Date: 2026-12-18 · Status: approved by user ("approved, build it")

## Why

User could not find where to choose the download folder (it was behind
`Tab` → `ctrl-o`). Goal: everything discoverable on screen, fewer keys to learn.

## Decided (user approved the mockup)

Add flow, two steps:
1. **Source** — input box + always-visible browser starting in `~/Downloads`,
   `.torrent` files newest first. Typing/pasting fills the box; Enter reads it.
2. **What & where** — torrent name/size, **Save to** row (Enter → folder
   picker), recent folders (keys `1`–`5`), free space with warning if it
   won't fit, file checklist, `[Start download]` / `[Start paused]`.
   Last used folder remembered across runs.

Main screen: state icons `▶ ⏸ ✓ ⟳ ✗`, name column takes spare width, `—`
for idle values, `space` pause/resume toggle, `o` open folder, `1/2/3` tabs,
context-aware footer, mouse (click row/tab, wheel), single remove dialog
(keep / delete / cancel), shared speed-graph scale, centred welcome when empty.
Paste anywhere on main screen (incl. drag-and-drop of a file) opens the add
flow pre-filled.

## Non-goals

Moving an existing torrent's data to another folder.

## My calls

- Source browser: arrows navigate, typing goes to input; `ctrl-h` hidden files.
- Free space via `rustix::fs::statvfs` on nearest existing ancestor.
- Recent folders stored in `<data_dir>/state.toml`, max 5.
- Remove dialog defaults to "Keep files"; `D` preselects "Delete files".
- Files tab gets an overview block (big gauge + speed/ETA/peers/ratio) above the list.
- Drag-and-drop paths are normalised (quotes, `\ ` escapes, `file://`).
- Mouse capture on; shift-drag still selects text in most terminals.
