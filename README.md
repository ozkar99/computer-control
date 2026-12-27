# computer-control

Cross-platform Rust library, CLI tool (`computer-control`), and MCP server (`computer-control-mcp`) for multi-monitor desktop automation: mouse & keyboard control (`enigo`) plus bandwidth-aware screen, monitor, region, and application window screenshots (`xcap`).

## Features

- **Multi-monitor aware**: enumerates monitors (primary first), queries virtual desktop bounds (including negative origins and mixed-DPI layouts), and supports global, monitor-local, window-local, and downscaled-screenshot coordinate spaces.
- **Bandwidth-conscious screenshots**: capture the entire virtual desktop, primary monitor, a specific monitor, a specific application window, or an arbitrary desktop region, with JPEG/WebP/PNG encoding, quality control, and aspect-ratio-preserving downscaling.
- **Zero-math screenshot clicking**: every `screenshot` call records `source_bounds` and output dimensions so subsequent `click`, `move_mouse`, and `drag` calls can target raw image pixel coordinates (`--space last-screenshot` in the CLI, `space: "last_screenshot"` in MCP).
- **Full input control**: absolute/relative mouse moves, single/multi clicks, smooth drags, discrete/smooth scrolling, Unicode typing, named keys, and safe modifier hotkeys.
- **Background window input (Windows)**: pass `--background` (`--bg`) in the CLI or `background: true` in MCP to post mouse and keyboard messages (`PostMessageW`) directly to a target window without moving the physical cursor or stealing foreground focus.
- **Isolated focus-and-restore bursts (`batch`)**: queue `focus` → `click` → `type` → `key` steps into one atomic burst that temporarily ignores physical keyboard/mouse input (auto-releasing after 2 seconds as a hard safety cap, while letting key-ups pass through so keys never stick) and immediately restores the previous foreground window and cursor position.
- **Window management**: list/filter open windows with app names, titles, bounds, monitor, and focus state, and bring windows to the foreground.

## CLI (`computer-control`)

Install or build the standalone CLI (no MCP server or Tokio runtime required if built with `--no-default-features --features cli`):

```sh
cargo build --release --bin computer-control
# or install from GitHub:
cargo install --git https://github.com/ozkar99/computer-control --bin computer-control
```

Every command supports `--json` for structured machine-readable output:

```sh
# Inspect screens, windows, and cursor
computer-control monitors
computer-control windows --filter Firefox
computer-control cursor --json

# Bandwidth-aware screenshots (JPEG q=75, max-width=1280 by default)
computer-control screenshot -o primary.jpg
computer-control screenshot --desktop -o all-monitors.jpg
computer-control screenshot --monitor 131073 -o side.jpg
computer-control screenshot --app Firefox -o firefox.jpg
computer-control screenshot --region 3640,0,400,300 -o seam.png --full

# Click directly on pixels from the last screenshot (add --background to avoid moving cursor / stealing focus)
computer-control click 412 205 --space last-screenshot
computer-control click 412 205 --space last-screenshot --background
computer-control type "hello without stealing focus" --app Notepad --background

# Move, click, drag, scroll, type, and hotkeys (negative coords supported directly)
computer-control move 3840 -574
computer-control click 500 300 --monitor 131073 --count 2
computer-control drag 100 100 400 300
computer-control scroll --dy 5
computer-control focus --app Firefox
computer-control type "hello world" --app Firefox
computer-control key enter
computer-control hotkey ctrl+shift+p
computer-control wait 500
```

## Agent Skill

A portable, vendor-neutral Agent Skill is included at [`skills/computer-control/SKILL.md`](skills/computer-control/SKILL.md) so any skill-compatible coding agent can use the `computer-control` CLI out of the box.

## Library usage

```rust
use computer_control::{
    CaptureTarget, CoordSpace, Desktop, ImageFormat, MouseButton, ScreenshotOptions,
};

fn main() -> computer_control::Result<()> {
    let mut desktop = Desktop::new()?;

    for monitor in desktop.monitors()? {
        println!(
            "Monitor {} ({}) bounds={:?} primary={}",
            monitor.id, monitor.friendly_name, monitor.bounds, monitor.is_primary
        );
    }

    // Low-bandwidth JPEG screenshot of a specific application window
    let win = desktop.find_window("Firefox")?;
    let shot = desktop.screenshot(
        CaptureTarget::Window { id: win.id },
        &ScreenshotOptions {
            format: ImageFormat::Jpeg,
            quality: 75,
            max_width: Some(1280),
            max_height: None,
        },
    )?;

    // Click pixel (400, 200) from the downscaled screenshot
    let (gx, gy) = shot.to_desktop_coords(400.0, 200.0);
    desktop.click_at(
        f64::from(gx),
        f64::from(gy),
        CoordSpace::Global,
        MouseButton::Left,
        1,
    )?;
    Ok(())
}
```

## MCP Server (`computer-control-mcp`)

Build the stdio MCP server:

```sh
cargo build --release --bin computer-control-mcp
```

Or install directly from GitHub:

```sh
cargo install --git https://github.com/ozkar99/computer-control --bin computer-control-mcp
```

### Local fork development

`Cargo.toml` references the `ozkar99/enigo` and `ozkar99/xcap` forks over Git so anyone can clone and build directly. To iterate against local sibling checkouts (`../enigo`, `../xcap`), copy `.cargo/config.toml.example` to `.cargo/config.toml` (gitignored).

Configure in any MCP client (Antigravity, Claude Desktop, Cursor, etc.):

```json
{
  "mcpServers": {
    "computer-control": {
      "command": "/path/to/target/release/computer-control-mcp"
    }
  }
}
```

### Available MCP Tools

| Tool | Description |
| --- | --- |
| `list_monitors` | List all monitors, virtual desktop bounds, and current cursor position |
| `list_windows` | List open windows (with optional `filter` and `include_minimized`) |
| `screenshot` | Capture `primary`, `desktop`, `monitor`, `window`, or `region` (JPEG/WebP/PNG + optional `max_width`/`max_height`) |
| `focus_window` | Bring a window to the foreground by `window_id` or `app_query` |
| `get_cursor_position` | Get global `(x, y)` and current monitor |
| `move_mouse` | Move cursor in `global`, `monitor`, `window`, `last_screenshot`, or `relative` coordinates |
| `click` | Click/press/release mouse buttons (with optional move first and multi-click `count`) |
| `drag` | Smooth interpolated mouse drag between two points |
| `scroll` | Vertical and/or horizontal scrolling (discrete or smooth) |
| `type_text` | Type Unicode text (optionally focusing a window first) |
| `press_key` | Click/press/release a named key (`enter`, `tab`, `f5`, `ctrl`, `a`, etc.) |
| `hotkey` | Execute key combinations such as `["ctrl", "c"]` or `["ctrl", "shift", "p"]` |
| `batch` | Run queued steps in one atomic burst with 2s-capped physical input isolation and focus/cursor restore |
| `wait` | Pause for `ms` milliseconds |
