use std::{fs, path::PathBuf};

use gpui_kit::{App, Bounds, Context, Pixels, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
use std::{cell::Cell, rc::Rc};

/// Window restore policy after launch.
#[derive(Clone, Copy)]
pub enum Restore {
    Missing,
    Failed,
    Saved {
        state: WindowState,
        bounds: Bounds<Pixels>,
    },
}

impl Restore {
    pub const fn window_bounds(self) -> Option<WindowBounds> {
        match self {
            Self::Missing | Self::Failed => None,
            Self::Saved { state, bounds } => {
                #[cfg(target_os = "linux")]
                let _ = state;
                #[cfg(target_os = "linux")]
                return Some(WindowBounds::Windowed(bounds));
                #[cfg(not(target_os = "linux"))]
                Some(state.window_bounds(bounds))
            }
        }
    }
}

const APPLICATION_NAME: &str = "InterQuota";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Windowed,
    Maximized,
    Fullscreen,
}

/// Persisted main-window geometry.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindowState {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    mode: Mode,
}

impl WindowState {
    fn new(bounds: Bounds<Pixels>, mode: Mode) -> Self {
        Self {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            mode,
        }
    }

    fn valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }

    fn bounds(self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        )
    }

    #[cfg(not(target_os = "linux"))]
    const fn window_bounds(self, bounds: Bounds<Pixels>) -> WindowBounds {
        match self.mode {
            Mode::Windowed => WindowBounds::Windowed(bounds),
            Mode::Maximized => WindowBounds::Maximized(bounds),
            Mode::Fullscreen => WindowBounds::Fullscreen(bounds),
        }
    }
}

fn state_path() -> Result<PathBuf, String> {
    dirs::config_dir()
        .map(|path| path.join(APPLICATION_NAME).join("window-state.json"))
        .ok_or_else(|| "Could not locate the configuration directory".to_owned())
}

fn read_state(path: &PathBuf) -> Result<Option<WindowState>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not read window state: {error}")),
    };
    let state: WindowState = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Could not parse window state: {error}"))?;
    if !state.valid() {
        return Err("Saved window state has invalid bounds".to_owned());
    }
    Ok(Some(state))
}

fn visible(bounds: Bounds<Pixels>, displays: &[Bounds<Pixels>]) -> bool {
    displays.is_empty()
        || displays.iter().any(|display| {
            let left = f32::from(bounds.origin.x).max(display.origin.x.into());
            let top = f32::from(bounds.origin.y).max(display.origin.y.into());
            let right = f32::from(bounds.origin.x + bounds.size.width)
                .min((display.origin.x + display.size.width).into());
            let bottom = f32::from(bounds.origin.y + bounds.size.height)
                .min((display.origin.y + display.size.height).into());
            right - left >= 64.0 && bottom - top >= 64.0
        })
}

/// Loads persisted window state from disk.
pub fn load(cx: &App) -> Restore {
    let result = state_path().and_then(|path| read_state(&path));
    match result {
        Ok(Some(state)) => {
            let bounds = state.bounds();
            let displays: Vec<_> = cx
                .displays()
                .iter()
                .map(|display| display.bounds())
                .collect();
            let bounds = if visible(bounds, &displays) {
                bounds
            } else {
                Bounds::centered(None, bounds.size, cx)
            };
            Restore::Saved { state, bounds }
        }
        Ok(None) => Restore::Missing,
        Err(error) => {
            tracing::warn!("{error}");
            Restore::Failed
        }
    }
}

/// Observes window moves/resizes and persists them.
pub fn observe<T: 'static>(window: &mut Window, cx: &Context<T>, restore: Restore, can_save: bool) {
    if matches!(restore, Restore::Failed) {
        return;
    }
    let restored = restore.window_bounds();
    let mut normal = restored
        .unwrap_or_else(|| window.window_bounds())
        .get_bounds();
    #[cfg(target_os = "linux")]
    let x11 = match crate::window_x11::X11Window::new(window) {
        Ok(x11) => x11.map(Rc::new),
        Err(error) => {
            tracing::warn!(%error, "Could not access X11 window");
            None
        }
    };
    #[cfg(target_os = "linux")]
    let ready = Rc::new(Cell::new(matches!(restore, Restore::Missing)));
    #[cfg(target_os = "linux")]
    if matches!(restore, Restore::Missing)
        && let Some(x11) = &x11
        && let Err(error) = x11.maximize()
    {
        tracing::warn!(%error, "Could not maximize X11 window");
    }
    #[cfg(target_os = "linux")]
    if let Restore::Saved { state, bounds } = restore {
        restore_linux(window, state, bounds, x11.as_deref(), ready.clone());
    }
    if !can_save {
        return;
    }
    let path = match state_path() {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!("{error}");
            return;
        }
    };
    let mut previous = match restore {
        Restore::Saved { state, bounds } => Some(WindowState::new(bounds, state.mode)),
        Restore::Missing | Restore::Failed => None,
    };
    cx.observe_window_bounds(window, move |_, window, _| {
        #[cfg(target_os = "linux")]
        if !ready.get() {
            return;
        }
        let current = window.window_bounds();
        let mode = if window.is_fullscreen() {
            Mode::Fullscreen
        } else {
            match current {
                WindowBounds::Windowed(bounds) => {
                    #[cfg(target_os = "linux")]
                    let bounds = x11.as_ref().map_or(bounds, |x11| {
                        match x11.bounds(bounds, window.scale_factor()) {
                            Ok(actual) => actual,
                            Err(error) => {
                                tracing::warn!(%error, "Could not read X11 window position");
                                bounds
                            }
                        }
                    });
                    if WindowState::new(bounds, Mode::Windowed).valid() {
                        normal = bounds;
                    }
                    Mode::Windowed
                }
                WindowBounds::Maximized(_) => Mode::Maximized,
                WindowBounds::Fullscreen(_) => Mode::Fullscreen,
            }
        };
        let state = WindowState::new(normal, mode);
        if state.valid() && previous != Some(state) {
            if let Err(error) = write_state(&path, state) {
                tracing::warn!("{error}");
            } else {
                previous = Some(state);
            }
        }
    })
    .detach();
}

#[cfg(target_os = "linux")]
fn restore_linux(
    window: &Window,
    state: WindowState,
    bounds: Bounds<Pixels>,
    x11: Option<&crate::window_x11::X11Window>,
    ready: Rc<Cell<bool>>,
) {
    // Move and maximize before the first frame so the window opens directly in place
    // instead of being drawn where the window manager first put it.
    let mut maximized = false;
    if let Some(x11) = x11 {
        if let Err(error) = x11.move_to(bounds, window.scale_factor()) {
            tracing::warn!(%error, "Could not restore X11 window position");
        }
        if state.mode == Mode::Maximized {
            match x11.maximize() {
                Ok(()) => maximized = true,
                Err(error) => tracing::warn!(%error, "Could not maximize X11 window"),
            }
        }
    }
    window.on_next_frame(move |window, _| {
        match state.mode {
            Mode::Maximized if !maximized => window.zoom_window(),
            Mode::Fullscreen => window.toggle_fullscreen(),
            Mode::Windowed | Mode::Maximized => {}
        }
        window.on_next_frame(move |_, _| ready.set(true));
    });
}

fn write_state(path: &PathBuf, state: WindowState) -> Result<(), String> {
    let parent = path.parent().ok_or("Window state path has no parent")?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create window state directory: {error}"))?;
    let bytes = serde_json::to_vec(&state)
        .map_err(|error| format!("Could not encode window state: {error}"))?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, bytes)
        .map_err(|error| format!("Could not write window state: {error}"))?;
    fs::rename(&temporary, path).map_err(|error| format!("Could not replace window state: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips_and_rejects_invalid_size() {
        let state = WindowState::new(
            Bounds::new(point(px(-200.0), px(120.0)), size(px(800.0), px(600.0))),
            Mode::Maximized,
        );
        let json = serde_json::to_vec(&state).unwrap();
        assert_eq!(serde_json::from_slice::<WindowState>(&json).unwrap(), state);
        assert!(
            !WindowState {
                width: 0.0,
                ..state
            }
            .valid()
        );
    }

    #[test]
    fn detects_disconnected_displays() {
        let display = Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(1080.0)));
        let on_screen = Bounds::new(point(px(-200.0), px(120.0)), size(px(800.0), px(600.0)));
        let off_screen = Bounds::new(point(px(-1200.0), px(120.0)), size(px(800.0), px(600.0)));
        assert!(visible(on_screen, &[display]));
        assert!(!visible(off_screen, &[display]));
    }

    #[test]
    fn missing_state_differs_from_unreadable_state() {
        let directory = std::env::temp_dir().join(format!(
            "interquota-window-state-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let path = directory.join("window-state.json");
        assert!(read_state(&path).unwrap().is_none());
        fs::create_dir_all(&path).unwrap();
        assert!(read_state(&path).is_err());
        fs::remove_dir_all(&directory).unwrap();
    }
}
