use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use computer_control::{
    CaptureTarget, CoordSpace, Desktop, Error, ImageFormat, KeyDirection, MouseButton, Rect,
    Result, ScreenshotOptions, resolve_coords, screen,
};
use serde::{Deserialize, Serialize};

const MAX_WAIT_MS: u64 = 30_000;

#[derive(Debug, Parser)]
#[command(
    name = "computer-control",
    version,
    about = "Cross-platform multi-monitor desktop automation CLI (mouse, keyboard, windows, bandwidth-aware screenshots)"
)]
struct Cli {
    /// Emit machine-readable JSON output
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliFormat {
    Jpeg,
    Png,
    Webp,
}

impl From<CliFormat> for ImageFormat {
    fn from(f: CliFormat) -> Self {
        match f {
            CliFormat::Jpeg => Self::Jpeg,
            CliFormat::Png => Self::Png,
            CliFormat::Webp => Self::Webp,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl From<CliButton> for MouseButton {
    fn from(b: CliButton) -> Self {
        match b {
            CliButton::Left => Self::Left,
            CliButton::Right => Self::Right,
            CliButton::Middle => Self::Middle,
            CliButton::Back => Self::Back,
            CliButton::Forward => Self::Forward,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliDirection {
    Click,
    Press,
    Release,
}

impl From<CliDirection> for KeyDirection {
    fn from(d: CliDirection) -> Self {
        match d {
            CliDirection::Click => Self::Click,
            CliDirection::Press => Self::Press,
            CliDirection::Release => Self::Release,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, ValueEnum)]
enum CliSpace {
    #[default]
    Global,
    Monitor,
    Window,
    #[value(name = "last-screenshot", alias = "last_screenshot")]
    LastScreenshot,
}

#[derive(Debug, Args, Default)]
struct SpaceArgs {
    /// Coordinate space for (x, y)
    #[arg(long, value_enum, default_value_t = CliSpace::Global)]
    space: CliSpace,

    /// Monitor ID (implies --space monitor)
    #[arg(long)]
    monitor: Option<u32>,

    /// Window ID (implies --space window)
    #[arg(long)]
    window: Option<u32>,

    /// App name or window title substring (implies --space window)
    #[arg(long)]
    app: Option<String>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// List all connected monitors, virtual desktop bounds, and cursor position
    Monitors,

    /// List open application windows
    Windows {
        /// Include minimized windows
        #[arg(short, long)]
        all: bool,

        /// Case-insensitive substring matching app name or window title
        #[arg(short, long)]
        filter: Option<String>,
    },

    /// Bring a window to the foreground (restoring it if minimized)
    Focus {
        /// Window ID (from `windows`)
        #[arg(long, conflicts_with = "app")]
        id: Option<u32>,

        /// Case-insensitive app name or window title substring
        #[arg(long, conflicts_with = "id")]
        app: Option<String>,
    },

    /// Capture a bandwidth-aware screenshot of a monitor, desktop, window, or region
    Screenshot {
        /// Capture the entire multi-monitor virtual desktop
        #[arg(long, conflicts_with_all = ["monitor", "window", "app", "region"])]
        desktop: bool,

        /// Capture a specific monitor by ID
        #[arg(long, conflicts_with_all = ["desktop", "window", "app", "region"])]
        monitor: Option<u32>,

        /// Capture a specific window by ID
        #[arg(long, conflicts_with_all = ["desktop", "monitor", "app", "region"])]
        window: Option<u32>,

        /// Capture a window matching this app name or title substring
        #[arg(long, conflicts_with_all = ["desktop", "monitor", "window", "region"])]
        app: Option<String>,

        /// Capture a virtual desktop rectangle as `x,y,width,height` (may span monitors)
        #[arg(long, allow_hyphen_values = true, conflicts_with_all = ["desktop", "monitor", "window", "app"])]
        region: Option<String>,

        /// Output image file path (omitting saves to a temp file unless --base64 is used)
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Image format (inferred from --output extension if omitted; defaults to jpeg)
        #[arg(short, long, value_enum)]
        format: Option<CliFormat>,

        /// JPEG quality 1..=100
        #[arg(short, long, default_value_t = 75)]
        quality: u8,

        /// Max width in pixels for downscaling (0 = native resolution)
        #[arg(long, default_value_t = 1280)]
        max_width: u32,

        /// Max height in pixels for downscaling (0 = unlimited)
        #[arg(long)]
        max_height: Option<u32>,

        /// Capture at full native resolution (shorthand for --max-width 0)
        #[arg(long)]
        full: bool,

        /// Print base64-encoded image data (included in JSON output when --json is set)
        #[arg(long)]
        base64: bool,
    },

    /// Print the current mouse cursor position and active monitor
    Cursor,

    /// Move the mouse cursor to (x, y) or by a relative delta
    Move {
        /// Target X coordinate (or horizontal delta with --rel)
        #[arg(allow_hyphen_values = true)]
        x: f64,

        /// Target Y coordinate (or vertical delta with --rel)
        #[arg(allow_hyphen_values = true)]
        y: f64,

        /// Move relative to the current cursor position
        #[arg(short, long)]
        rel: bool,

        #[command(flatten)]
        space: SpaceArgs,
    },

    /// Click, press, or release a mouse button (optionally moving to x y first)
    Click {
        /// Optional X coordinate to move to before clicking
        #[arg(allow_hyphen_values = true)]
        x: Option<f64>,

        /// Optional Y coordinate to move to before clicking
        #[arg(allow_hyphen_values = true)]
        y: Option<f64>,

        /// Mouse button
        #[arg(short, long, value_enum, default_value_t = CliButton::Left)]
        button: CliButton,

        /// Action: click, press, or release
        #[arg(short, long, value_enum, default_value_t = CliDirection::Click)]
        action: CliDirection,

        /// Click count when action=click (e.g. 2 for double-click)
        #[arg(short, long, default_value_t = 1)]
        count: u8,

        #[command(flatten)]
        space: SpaceArgs,
    },

    /// Smoothly drag the mouse from (from_x, from_y) to (to_x, to_y)
    Drag {
        #[arg(allow_hyphen_values = true)]
        from_x: f64,
        #[arg(allow_hyphen_values = true)]
        from_y: f64,
        #[arg(allow_hyphen_values = true)]
        to_x: f64,
        #[arg(allow_hyphen_values = true)]
        to_y: f64,

        /// Mouse button to hold during drag
        #[arg(short, long, value_enum, default_value_t = CliButton::Left)]
        button: CliButton,

        /// Number of interpolation steps
        #[arg(long, default_value_t = 15)]
        steps: u32,

        #[command(flatten)]
        space: SpaceArgs,
    },

    /// Scroll vertically (dy: positive=down) and/or horizontally (dx: positive=right)
    Scroll {
        /// Horizontal scroll amount
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        dx: i32,

        /// Vertical scroll amount
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        dy: i32,

        /// Use smooth / high-resolution scrolling when supported
        #[arg(long)]
        smooth: bool,

        /// Optional X coordinate to move to before scrolling
        #[arg(allow_hyphen_values = true)]
        x: Option<f64>,

        /// Optional Y coordinate to move to before scrolling
        #[arg(allow_hyphen_values = true)]
        y: Option<f64>,

        #[command(flatten)]
        space: SpaceArgs,
    },

    /// Type arbitrary Unicode text
    Type {
        /// Text string to enter
        text: String,

        /// Focus this window ID before typing
        #[arg(long, conflicts_with = "app")]
        window: Option<u32>,

        /// Focus a window matching this app name or title before typing
        #[arg(long, conflicts_with = "window")]
        app: Option<String>,
    },

    /// Press, release, or click a single named key (e.g. enter, tab, f5, a)
    Key {
        /// Key name
        key: String,

        /// Direction: click, press, or release
        #[arg(short, long, value_enum, default_value_t = CliDirection::Click)]
        direction: CliDirection,
    },

    /// Execute a keyboard shortcut (e.g. `hotkey ctrl c` or `hotkey ctrl+shift+p`)
    Hotkey {
        /// Keys to press together (space-separated or '+'-separated)
        #[arg(required = true)]
        keys: Vec<String>,
    },

    /// Pause for `ms` milliseconds (clamped to 30000 ms)
    Wait {
        /// Duration in milliseconds
        ms: u64,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct LastScreenshotState {
    source_bounds: Rect,
    image_width: u32,
    image_height: u32,
}

fn state_file_path() -> PathBuf {
    std::env::temp_dir().join("computer-control-last-screenshot.json")
}

fn save_last_screenshot(state: LastScreenshotState) {
    if let Ok(json) = serde_json::to_string(&state) {
        let _ = fs::write(state_file_path(), json);
    }
}

fn load_last_screenshot() -> Result<LastScreenshotState> {
    let path = state_file_path();
    let content = fs::read_to_string(&path).map_err(|_| {
        Error::InvalidArgument(
            "no previous screenshot recorded; run `computer-control screenshot` first".into(),
        )
    })?;
    serde_json::from_str(&content)
        .map_err(|e| Error::InvalidArgument(format!("corrupt last-screenshot state: {e}")))
}

fn resolve_cli_space(args: &SpaceArgs) -> Result<CoordSpace> {
    if let Some(id) = args.monitor {
        return Ok(CoordSpace::Monitor { id });
    }
    if let Some(id) = args.window {
        return Ok(CoordSpace::Window { id });
    }
    if let Some(ref query) = args.app {
        let win = screen::find_window(query)?;
        return Ok(CoordSpace::Window { id: win.id });
    }

    match args.space {
        CliSpace::Global => Ok(CoordSpace::Global),
        CliSpace::Monitor => Err(Error::InvalidArgument(
            "--monitor <ID> is required when using --space monitor".into(),
        )),
        CliSpace::Window => Err(Error::InvalidArgument(
            "--window <ID> or --app <QUERY> is required when using --space window".into(),
        )),
        CliSpace::LastScreenshot => {
            let state = load_last_screenshot()?;
            Ok(CoordSpace::Screenshot {
                source_bounds: state.source_bounds,
                image_width: state.image_width,
                image_height: state.image_height,
            })
        }
    }
}

fn parse_region(spec: &str) -> Result<Rect> {
    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return Err(Error::InvalidArgument(format!(
            "invalid --region '{spec}'; expected `x,y,width,height`"
        )));
    }
    let x: i32 = parts[0]
        .parse()
        .map_err(|_| Error::InvalidArgument(format!("invalid region x '{}'", parts[0])))?;
    let y: i32 = parts[1]
        .parse()
        .map_err(|_| Error::InvalidArgument(format!("invalid region y '{}'", parts[1])))?;
    let width: u32 = parts[2]
        .parse()
        .map_err(|_| Error::InvalidArgument(format!("invalid region width '{}'", parts[2])))?;
    let height: u32 = parts[3]
        .parse()
        .map_err(|_| Error::InvalidArgument(format!("invalid region height '{}'", parts[3])))?;
    Ok(Rect::new(x, y, width, height))
}

fn infer_format(explicit: Option<CliFormat>, output: Option<&Path>) -> ImageFormat {
    if let Some(fmt) = explicit {
        return fmt.into();
    }
    if let Some(ext) = output.and_then(|p| p.extension()).and_then(|e| e.to_str()) {
        match ext.to_ascii_lowercase().as_str() {
            "png" => return ImageFormat::Png,
            "webp" => return ImageFormat::Webp,
            "jpg" | "jpeg" => return ImageFormat::Jpeg,
            _ => {}
        }
    }
    ImageFormat::Jpeg
}

fn format_extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Png => "png",
        ImageFormat::Webp => "webp",
    }
}

fn expand_hotkey_args(raw: &[String]) -> Vec<String> {
    let mut keys = Vec::new();
    for token in raw {
        if token.len() > 1 && token.contains('+') {
            for part in token.split('+') {
                let p = part.trim();
                if !p.is_empty() {
                    keys.push(p.to_string());
                }
            }
        } else {
            keys.push(token.clone());
        }
    }
    keys
}

fn print_json(value: &impl Serialize) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| Error::Platform(format!("failed to serialize JSON: {e}")))?;
    println!("{text}");
    Ok(())
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Monitors => {
            let monitors = screen::list_monitors()?;
            let virtual_display = screen::virtual_display()?;
            let cursor = Desktop::new().ok().and_then(|d| d.cursor_position().ok());

            if cli.json {
                print_json(&serde_json::json!({
                    "virtual_display": virtual_display,
                    "cursor": cursor,
                    "monitors": monitors,
                }))?;
            } else {
                println!(
                    "Virtual display: origin=({}, {}) size={}x{}",
                    virtual_display.x,
                    virtual_display.y,
                    virtual_display.width,
                    virtual_display.height
                );
                if let Some(c) = cursor {
                    println!(
                        "Cursor: ({}, {}) on {}",
                        c.x,
                        c.y,
                        c.monitor_name.as_deref().unwrap_or("<unknown>")
                    );
                }
                println!("Monitors ({}):", monitors.len());
                for (i, m) in monitors.iter().enumerate() {
                    let role = if m.is_primary { "PRIMARY" } else { "secondary" };
                    println!(
                        "  [{i}] id={} {} ({}, {role}) origin=({}, {}) size={}x{} scale={:.2}x {}Hz",
                        m.id,
                        m.name,
                        m.friendly_name,
                        m.bounds.x,
                        m.bounds.y,
                        m.bounds.width,
                        m.bounds.height,
                        m.scale_factor,
                        m.frequency
                    );
                }
            }
        }

        Command::Windows { all, filter } => {
            let windows = screen::list_windows(all, filter.as_deref())?;
            if cli.json {
                print_json(&serde_json::json!({ "windows": windows }))?;
            } else if windows.is_empty() {
                println!("No matching windows found.");
            } else {
                for w in windows {
                    let mut flags = Vec::new();
                    if w.is_focused {
                        flags.push("focused");
                    }
                    if w.is_minimized {
                        flags.push("minimized");
                    }
                    if w.is_maximized {
                        flags.push("maximized");
                    }
                    let flag_str = if flags.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", flags.join(", "))
                    };
                    println!(
                        "id={} pid={} app=\"{}\" title=\"{}\" monitor={} bounds=({}, {}, {}x{}){flag_str}",
                        w.id,
                        w.pid,
                        w.app_name,
                        w.title,
                        w.monitor_name.as_deref().unwrap_or("<unknown>"),
                        w.bounds.x,
                        w.bounds.y,
                        w.bounds.width,
                        w.bounds.height
                    );
                }
            }
        }

        Command::Focus { id, app } => {
            let win = if let Some(id) = id {
                screen::list_windows(true, None)?
                    .into_iter()
                    .find(|w| w.id == id)
                    .ok_or_else(|| Error::WindowNotFound(format!("window id {id}")))?
            } else if let Some(ref query) = app {
                screen::find_window(query)?
            } else {
                return Err(Error::InvalidArgument(
                    "provide either --id <WINDOW_ID> or --app <QUERY>".into(),
                ));
            };

            screen::focus_window(win.id)?;
            if cli.json {
                print_json(&serde_json::json!({ "focused": win }))?;
            } else {
                println!(
                    "Focused window id={} app=\"{}\" title=\"{}\"",
                    win.id, win.app_name, win.title
                );
            }
        }

        Command::Screenshot {
            desktop,
            monitor,
            window,
            app,
            region,
            output,
            format,
            quality,
            max_width,
            max_height,
            full,
            base64,
        } => {
            let target = if desktop {
                CaptureTarget::VirtualDesktop
            } else if let Some(id) = monitor {
                CaptureTarget::Monitor { id }
            } else if let Some(id) = window {
                CaptureTarget::Window { id }
            } else if let Some(ref query) = app {
                let win = screen::find_window(query)?;
                CaptureTarget::Window { id: win.id }
            } else if let Some(ref spec) = region {
                CaptureTarget::Region(parse_region(spec)?)
            } else {
                CaptureTarget::PrimaryMonitor
            };

            let img_format = infer_format(format, output.as_deref());
            let options = ScreenshotOptions {
                format: img_format,
                quality: quality.clamp(1, 100),
                max_width: if full || max_width == 0 {
                    None
                } else {
                    Some(max_width)
                },
                max_height: if full {
                    None
                } else {
                    max_height.filter(|&h| h > 0)
                },
            };

            let shot = screen::capture(target, &options)?;
            save_last_screenshot(LastScreenshotState {
                source_bounds: shot.source_bounds,
                image_width: shot.width,
                image_height: shot.height,
            });

            let saved_path = if let Some(path) = output {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent)
                        .map_err(|e| Error::Platform(format!("failed to create directory: {e}")))?;
                }
                fs::write(&path, &shot.bytes)
                    .map_err(|e| Error::Platform(format!("failed to write screenshot: {e}")))?;
                Some(path)
            } else if !base64 {
                let path = std::env::temp_dir().join(format!(
                    "computer-control-screenshot.{}",
                    format_extension(img_format)
                ));
                fs::write(&path, &shot.bytes)
                    .map_err(|e| Error::Platform(format!("failed to write screenshot: {e}")))?;
                Some(path)
            } else {
                None
            };

            if cli.json {
                let mut obj = serde_json::json!({
                    "path": saved_path.as_ref().map(|p| p.display().to_string()),
                    "mime_type": shot.mime_type,
                    "byte_size": shot.bytes.len(),
                    "image_width": shot.width,
                    "image_height": shot.height,
                    "source_width": shot.source_width,
                    "source_height": shot.source_height,
                    "source_bounds": shot.source_bounds,
                });
                if base64 {
                    obj["base64"] = serde_json::Value::String(shot.to_base64());
                }
                print_json(&obj)?;
            } else {
                if let Some(path) = saved_path {
                    println!(
                        "Saved {} ({}x{}, {} KB, source=({}, {}, {}x{}))",
                        path.display(),
                        shot.width,
                        shot.height,
                        shot.bytes.len() / 1024,
                        shot.source_bounds.x,
                        shot.source_bounds.y,
                        shot.source_bounds.width,
                        shot.source_bounds.height,
                    );
                }
                if base64 {
                    println!("{}", shot.to_base64());
                }
            }
        }

        Command::Cursor => {
            let desktop = Desktop::new()?;
            let pos = desktop.cursor_position()?;
            if cli.json {
                print_json(&pos)?;
            } else {
                println!(
                    "({}, {}) monitor={}",
                    pos.x,
                    pos.y,
                    pos.monitor_name.as_deref().unwrap_or("<unknown>")
                );
            }
        }

        Command::Move { x, y, rel, space } => {
            let mut desktop = Desktop::new()?;
            let pos = if rel {
                desktop.move_mouse(x.round() as i32, y.round() as i32, true)?
            } else {
                let coord_space = resolve_cli_space(&space)?;
                desktop.move_mouse_in_space(x, y, coord_space)?
            };
            if cli.json {
                print_json(&pos)?;
            } else {
                println!("Moved cursor to ({}, {})", pos.x, pos.y);
            }
        }

        Command::Click {
            x,
            y,
            button,
            action,
            count,
            space,
        } => {
            let mut desktop = Desktop::new()?;
            let button: MouseButton = button.into();
            let action: KeyDirection = action.into();

            if x.is_some() || y.is_some() {
                let (Some(x), Some(y)) = (x, y) else {
                    return Err(Error::InvalidArgument(
                        "both x and y must be provided together".into(),
                    ));
                };
                let coord_space = resolve_cli_space(&space)?;
                desktop.move_mouse_in_space(x, y, coord_space)?;
            }

            match action {
                KeyDirection::Click => desktop.input_mut().click(button, count)?,
                KeyDirection::Press | KeyDirection::Release => {
                    desktop.mouse_button(button, action)?;
                }
            }

            let pos = desktop.cursor_position()?;
            if cli.json {
                print_json(&serde_json::json!({
                    "cursor": pos,
                    "button": button,
                    "action": action,
                    "count": count,
                }))?;
            } else {
                println!("{action:?} {button:?} (x{count}) at ({}, {})", pos.x, pos.y);
            }
        }

        Command::Drag {
            from_x,
            from_y,
            to_x,
            to_y,
            button,
            steps,
            space,
        } => {
            let mut desktop = Desktop::new()?;
            let coord_space = resolve_cli_space(&space)?;
            let from = resolve_coords(from_x, from_y, coord_space)?;
            let to = resolve_coords(to_x, to_y, coord_space)?;
            let pos = desktop.drag(from, to, button.into(), steps)?;
            if cli.json {
                print_json(&pos)?;
            } else {
                println!("Dragged ({}, {}) -> ({}, {})", from.0, from.1, pos.x, pos.y);
            }
        }

        Command::Scroll {
            dx,
            dy,
            smooth,
            x,
            y,
            space,
        } => {
            let mut desktop = Desktop::new()?;
            if x.is_some() || y.is_some() {
                let (Some(x), Some(y)) = (x, y) else {
                    return Err(Error::InvalidArgument(
                        "both x and y must be provided together".into(),
                    ));
                };
                let coord_space = resolve_cli_space(&space)?;
                desktop.move_mouse_in_space(x, y, coord_space)?;
            }
            desktop.scroll(dx, dy, smooth)?;
            if cli.json {
                print_json(&serde_json::json!({
                    "scrolled": true,
                    "dx": dx,
                    "dy": dy,
                    "smooth": smooth,
                }))?;
            } else {
                println!("Scrolled dx={dx} dy={dy}");
            }
        }

        Command::Type { text, window, app } => {
            let mut desktop = Desktop::new()?;
            if let Some(id) = window {
                screen::focus_window(id)?;
                thread::sleep(Duration::from_millis(50));
            } else if let Some(ref query) = app {
                let win = screen::find_window(query)?;
                screen::focus_window(win.id)?;
                thread::sleep(Duration::from_millis(50));
            }
            desktop.type_text(&text)?;
            let chars = text.chars().count();
            if cli.json {
                print_json(&serde_json::json!({ "typed_chars": chars }))?;
            } else {
                println!("Typed {chars} character(s)");
            }
        }

        Command::Key { key, direction } => {
            let mut desktop = Desktop::new()?;
            let dir: KeyDirection = direction.into();
            desktop.key(&key, dir)?;
            if cli.json {
                print_json(&serde_json::json!({ "key": key, "direction": dir }))?;
            } else {
                println!("{dir:?} key '{key}'");
            }
        }

        Command::Hotkey { keys } => {
            let mut desktop = Desktop::new()?;
            let expanded = expand_hotkey_args(&keys);
            let refs: Vec<&str> = expanded.iter().map(String::as_str).collect();
            desktop.hotkey(&refs)?;
            if cli.json {
                print_json(&serde_json::json!({ "hotkey": expanded }))?;
            } else {
                println!("Triggered hotkey: {}", expanded.join("+"));
            }
        }

        Command::Wait { ms } => {
            let clamped = ms.min(MAX_WAIT_MS);
            thread::sleep(Duration::from_millis(clamped));
            if cli.json {
                print_json(&serde_json::json!({ "waited_ms": clamped }))?;
            } else {
                println!("Waited {clamped} ms");
            }
        }
    }

    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if json {
                let payload = serde_json::json!({ "error": err.to_string() });
                eprintln!("{payload}");
            } else {
                eprintln!("error: {err}");
            }
            ExitCode::FAILURE
        }
    }
}
