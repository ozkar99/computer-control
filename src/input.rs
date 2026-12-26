use std::thread;
use std::time::Duration;

use enigo::{Axis, Coordinate, Direction, Enigo, Keyboard, Mouse, Settings};

use crate::{
    CoordSpace, CursorPosition, Error, KeyDirection, MouseButton, Rect, Result, keys::parse_key,
    types::map_screenshot_to_desktop,
};

/// Resolves `(x, y)` from any [`CoordSpace`] into global virtual desktop
/// coordinates.
pub fn resolve_coords(x: f64, y: f64, space: CoordSpace) -> Result<(i32, i32)> {
    match space {
        CoordSpace::Global => Ok((x.round() as i32, y.round() as i32)),
        CoordSpace::Monitor { id } => {
            let monitor = xcap::Monitor::from_id(id)
                .map_err(|_| Error::MonitorNotFound(format!("monitor id {id}")))?;
            let bounds: Rect = monitor.bounds()?.into();
            Ok(bounds.to_global(x.round() as i32, y.round() as i32))
        }
        CoordSpace::Window { id } => {
            let window = xcap::Window::all()?
                .into_iter()
                .find(|w| w.id().ok() == Some(id))
                .ok_or_else(|| Error::WindowNotFound(format!("window id {id}")))?;
            let bounds: Rect = window.bounds()?.into();
            Ok(bounds.to_global(x.round() as i32, y.round() as i32))
        }
        CoordSpace::Screenshot {
            source_bounds,
            image_width,
            image_height,
        } => {
            if image_width == 0 || image_height == 0 {
                return Err(Error::InvalidArgument(
                    "screenshot image_width and image_height must be positive".into(),
                ));
            }
            Ok(map_screenshot_to_desktop(
                x,
                y,
                source_bounds,
                image_width,
                image_height,
            ))
        }
    }
}

/// Stateful mouse & keyboard simulator backed by [`enigo::Enigo`].
pub struct InputController {
    enigo: Enigo,
}

impl InputController {
    /// Creates a new input controller with default [`enigo::Settings`].
    pub fn new() -> Result<Self> {
        Self::with_settings(&Settings::default())
    }

    /// Creates a new input controller with custom [`enigo::Settings`].
    pub fn with_settings(settings: &Settings) -> Result<Self> {
        let enigo = Enigo::new(settings)?;
        Ok(Self { enigo })
    }

    /// Returns the current global cursor position and the monitor it occupies.
    pub fn cursor_position(&self) -> Result<CursorPosition> {
        let (x, y) = self.enigo.location()?;
        let monitor = xcap::Monitor::from_point(x, y).ok();
        let monitor_id = monitor.as_ref().and_then(|m| m.id().ok());
        let monitor_name = monitor
            .as_ref()
            .and_then(|m| m.friendly_name().ok().or_else(|| m.name().ok()));
        Ok(CursorPosition {
            x,
            y,
            monitor_id,
            monitor_name,
        })
    }

    /// Moves the mouse cursor to `(x, y)` (absolute global coordinates or
    /// relative delta) and returns the resulting cursor position.
    pub fn move_mouse(&mut self, x: i32, y: i32, relative: bool) -> Result<CursorPosition> {
        let coord = if relative {
            Coordinate::Rel
        } else {
            Coordinate::Abs
        };
        self.enigo.move_mouse(x, y, coord)?;
        // Return best-effort updated cursor position.
        self.cursor_position().or(Ok(CursorPosition {
            x,
            y,
            monitor_id: None,
            monitor_name: None,
        }))
    }

    /// Resolves `(x, y)` from `space` into global virtual desktop coordinates
    /// and moves the mouse cursor there.
    pub fn move_mouse_in_space(
        &mut self,
        x: f64,
        y: f64,
        space: CoordSpace,
    ) -> Result<CursorPosition> {
        let (gx, gy) = resolve_coords(x, y, space)?;
        self.move_mouse(gx, gy, false)
    }

    /// Presses, releases, or clicks a mouse button.
    pub fn mouse_button(&mut self, button: MouseButton, direction: KeyDirection) -> Result<()> {
        self.enigo.button(button.into(), direction.into())?;
        Ok(())
    }

    /// Clicks a mouse button `count` times (e.g., `2` for double-click).
    pub fn click(&mut self, button: MouseButton, count: u8) -> Result<()> {
        let count = count.clamp(1, 10);
        for i in 0..count {
            if i > 0 {
                thread::sleep(Duration::from_millis(25));
            }
            self.enigo.button(button.into(), Direction::Click)?;
        }
        Ok(())
    }

    /// Smoothly drags from `from` to `to` (global coordinates) while holding
    /// `button`.
    pub fn drag(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        button: MouseButton,
        steps: u32,
    ) -> Result<CursorPosition> {
        let steps = steps.clamp(1, 200);
        self.enigo.move_mouse(from.0, from.1, Coordinate::Abs)?;
        thread::sleep(Duration::from_millis(15));
        self.enigo.button(button.into(), Direction::Press)?;

        let result = (|| -> Result<()> {
            for step in 1..=steps {
                let t = f64::from(step) / f64::from(steps);
                let cx = f64::from(from.0) + (f64::from(to.0) - f64::from(from.0)) * t;
                let cy = f64::from(from.1) + (f64::from(to.1) - f64::from(from.1)) * t;
                self.enigo
                    .move_mouse(cx.round() as i32, cy.round() as i32, Coordinate::Abs)?;
                thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        })();

        let release_res = self.enigo.button(button.into(), Direction::Release);
        result?;
        release_res?;

        self.cursor_position().or(Ok(CursorPosition {
            x: to.0,
            y: to.1,
            monitor_id: None,
            monitor_name: None,
        }))
    }

    /// Scrolls along the horizontal (`delta_x`) and/or vertical (`delta_y`)
    /// axis. Positive `delta_y` scrolls down; positive `delta_x` scrolls right.
    pub fn scroll(&mut self, delta_x: i32, delta_y: i32, smooth: bool) -> Result<()> {
        if delta_y != 0 {
            if smooth {
                self.enigo.smooth_scroll(delta_y, Axis::Vertical)?;
            } else {
                self.enigo.scroll(delta_y, Axis::Vertical)?;
            }
        }
        if delta_x != 0 {
            if smooth {
                self.enigo.smooth_scroll(delta_x, Axis::Horizontal)?;
            } else {
                self.enigo.scroll(delta_x, Axis::Horizontal)?;
            }
        }
        Ok(())
    }

    /// Enters arbitrary Unicode text.
    pub fn type_text(&mut self, text: &str) -> Result<()> {
        self.enigo.text(text)?;
        Ok(())
    }

    /// Presses, releases, or clicks a single key by name (see [`parse_key`]).
    pub fn key(&mut self, key_name: &str, direction: KeyDirection) -> Result<()> {
        let key = parse_key(key_name)?;
        self.enigo.key(key, direction.into())?;
        Ok(())
    }

    /// Executes a keyboard shortcut such as `["ctrl", "c"]` or
    /// `["ctrl", "shift", "p"]`. All preceding keys are held while the final
    /// key is clicked, then released in reverse order even if an error occurs.
    pub fn hotkey(&mut self, keys: &[&str]) -> Result<()> {
        if keys.is_empty() {
            return Err(Error::InvalidArgument(
                "hotkey requires at least one key".into(),
            ));
        }

        let parsed: Vec<enigo::Key> = keys
            .iter()
            .map(|name| parse_key(name))
            .collect::<Result<Vec<_>>>()?;

        if parsed.len() == 1 {
            self.enigo.key(parsed[0], Direction::Click)?;
            return Ok(());
        }

        let (modifiers, last) = parsed.split_at(parsed.len() - 1);
        let mut pressed = Vec::with_capacity(modifiers.len());

        let action_result = (|| -> Result<()> {
            for &m in modifiers {
                self.enigo.key(m, Direction::Press)?;
                pressed.push(m);
            }
            self.enigo.key(last[0], Direction::Click)?;
            Ok(())
        })();

        let mut release_err = None;
        for m in pressed.into_iter().rev() {
            if let Err(err) = self.enigo.key(m, Direction::Release)
                && release_err.is_none()
            {
                release_err = Some(err);
            }
        }

        action_result?;
        if let Some(err) = release_err {
            return Err(err.into());
        }
        Ok(())
    }
}
