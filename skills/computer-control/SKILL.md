---
name: computer-control
description: >-
  Control the user's desktop across multiple monitors and application windows
  using the `computer-control` CLI. Use when asked to inspect screens or
  windows, take bandwidth-efficient screenshots, move/click/drag/scroll the
  mouse, focus applications, type text, or press keyboard shortcuts.
---

# Computer Control (`computer-control` CLI)

Use the `computer-control` CLI to observe and drive the desktop across single or
multiple monitors. Always pass `--json` when you need to parse IDs, bounds, or
coordinates reliably.

## Recommended Workflow (Observe -> Act -> Verify)

1. **Discover targets first** so you only screenshot what you need:
   ```sh
   computer-control --json monitors
   computer-control --json windows
   ```
2. **Capture the narrowest useful screenshot** to minimize image tokens and bandwidth:
   - Prefer a single app window (`--app <name>` or `--window <id>`) or a single
     monitor (`--monitor <id>`) over `--desktop`.
   - Defaults are JPEG (`--quality 75`, `--max-width 1280`). Only pass `--full`
     or `.png` when reading very small text.
   ```sh
   computer-control --json screenshot --app "Firefox" -o /tmp/shot.jpg
   ```
3. **Inspect the saved image**, find the target `(x, y)` in **image pixels**,
   and act using `--space last-screenshot` (automatically maps downscaled image
   pixels back to exact global desktop coordinates across multi-monitor and
   mixed-DPI layouts):
   ```sh
   computer-control click 412 205 --space last-screenshot
   ```
4. **Verify the result** with a targeted follow-up screenshot (or `windows` /
   `cursor`) rather than assuming a UI action succeeded.

## Command Reference

### Discovery & Windows
- `computer-control [--json] monitors` — list monitors (primary first),
  `virtual_display` bounds, and cursor position.
- `computer-control [--json] windows [--all] [--filter <query>]` — list open
  windows (`--all` includes minimized windows).
- `computer-control focus (--id <window_id> | --app <query>)` — bring a window
  to the foreground and restore it if minimized.
- `computer-control [--json] cursor` — print global `(x, y)` and active monitor.

### Screenshots
- Primary monitor (default):
  `computer-control --json screenshot -o shot.jpg`
- Full multi-monitor desktop:
  `computer-control --json screenshot --desktop -o desktop.jpg`
- Specific monitor:
  `computer-control --json screenshot --monitor <id> -o monitor.jpg`
- Specific application window:
  `computer-control --json screenshot --app "<query>" -o app.jpg`
  `computer-control --json screenshot --window <id> -o app.jpg`
- Arbitrary virtual-desktop region (can span monitors, supports negative coords):
  `computer-control --json screenshot --region <x>,<y>,<w>,<h> -o region.jpg`
- Encoding & size flags: `-f jpeg|png|webp` (inferred from `-o` extension),
  `-q 1..100`, `--max-width <px>`, `--max-height <px>`, `--full`, `--base64`.

### Mouse
All positioned mouse commands accept negative coordinates directly and support
`--space global|monitor|window|last-screenshot` (or shorthand `--monitor <id>`,
`--window <id>`, `--app <query>`), plus `--background` (`--bg`) on Windows to
post events directly to a target window without moving the real cursor or
stealing foreground focus:
- `computer-control move <x> <y> [--rel] [--background] [--space ...]`
- `computer-control click [<x> <y>] [--button left|right|middle|back|forward] [--action click|press|release] [--count <n>] [--background] [--space ...]`
- `computer-control drag <from_x> <from_y> <to_x> <to_y> [--button ...] [--steps 15] [--background] [--space ...]`
- `computer-control scroll [--dx <n>] [--dy <n>] [--smooth] [<x> <y>] [--background] [--space ...]`
  (positive `--dy` scrolls down; positive `--dx` scrolls right).

### Keyboard & Timing
- `computer-control type "<text>" [--window <id> | --app "<query>"] [--background]` —
  enter Unicode text (focuses the target window unless `--background` is set).
- `computer-control key <name> [--direction click|press|release] [--window <id> | --app "<query>"] [--background]` —
  named keys: `enter`, `tab`, `space`, `esc`, `backspace`, `delete`, `home`,
  `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `ctrl`, `shift`,
  `alt`, `meta`/`win`/`cmd`, `f1`..`f20`, media keys, or any single character.
- `computer-control hotkey ctrl+c [--window <id> | --app "<query>"] [--background]`
  or `computer-control hotkey ctrl shift p`
- `computer-control wait <ms>` — pause up to `30000` ms while UI settles.
- `computer-control batch --steps '<JSON>' [--file <path|->] [--no-restore-focus] [--no-restore-cursor] [--no-isolate] [--max-isolate-ms 2000]` —
  queue multiple steps (`focus`, `move`, `click`, `drag`, `scroll`, `type`,
  `key`, `hotkey`, `wait`) into one fast atomic burst while temporarily
  ignoring physical keyboard/mouse input (auto-releases after 2 seconds safety
  timeout) and automatically restoring the previous foreground window and
  cursor position.

## Pitfalls & Best Practices

- **Queued focus-and-restore burst (`batch`):** When an app (like WinUI 3 /
  Apple Music) requires real focus, observe first with `screenshot --app` (no
  focus steal), then run all clicks/typing/keys in one `computer-control batch`
  call. Physical keyboard/mouse input is isolated during the burst (with a 2s
  hard safety auto-release) so user keystrokes never bleed into the target app,
  and focus + cursor are immediately returned to the user's previous window.
- **Background window input (`--background` / `--bg`):** Use `--background` when
  the user is actively using their mouse/keyboard (e.g. gaming) and you want to
  click, scroll, or type into another window without moving the real cursor or
  stealing focus. Pair `screenshot --app <name>` with
  `click <x> <y> --space last-screenshot --background` and
  `type "..." --app <name> --background`. Note that apps querying global
  hardware key state (`GetAsyncKeyState`) may ignore background modifier
  hotkeys or focus-gated web editors.
- **Focus before typing or hotkeys (foreground mode):** Pass `--app` / `--window` to `type`, or
  call `focus` before `hotkey` / `key`, so keystrokes never land in the wrong
  application.
- **Minimized windows cannot be screenshotted:** Call `focus` first, `wait 200`,
  then `screenshot`.
- **Save bandwidth on 4K / multi-monitor setups:** Avoid `--desktop --full`
  unless necessary; capture the specific window or a `--region` around the area
  of interest.
- **Coordinate spaces:** Global coordinates use the primary monitor's top-left
  as `(0, 0)` (secondary monitors to the left/above have negative `x` or `y`).
  Prefer `--space last-screenshot`, `--monitor <id>`, or `--window <id>` over
  manual coordinate arithmetic.
