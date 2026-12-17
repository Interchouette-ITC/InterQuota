use gpui_kit::{Bounds, Pixels, Window, point, px};
use num_traits::ToPrimitive;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, PropMode},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use crate::branding::icons;

const STATIC_GRAVITY: u32 = 10;
const X_POSITION: u32 = 1 << 8;
const Y_POSITION: u32 = 1 << 9;
const SOURCE_APPLICATION: u32 = 1 << 12;

/// `X11` window helper for Linux desktop integration.
pub struct X11Window {
    connection: RustConnection,
    root: u32,
    window: u32,
}

impl X11Window {
    pub fn new(window: &Window) -> Result<Option<Self>, String> {
        let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
        let RawWindowHandle::Xcb(handle) = handle.as_raw() else {
            return Ok(None);
        };
        let (connection, screen) = x11rb::connect(None).map_err(|error| error.to_string())?;
        let root = connection.setup().roots[screen].root;
        Ok(Some(Self {
            connection,
            root,
            window: handle.window.get(),
        }))
    }

    pub fn bounds(&self, mut bounds: Bounds<Pixels>, scale: f32) -> Result<Bounds<Pixels>, String> {
        let position = self
            .connection
            .translate_coordinates(self.window, self.root, 0, 0)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?;
        bounds.origin = point(
            px(f32::from(position.dst_x) / scale),
            px(f32::from(position.dst_y) / scale),
        );
        Ok(bounds)
    }

    pub fn move_to(&self, bounds: Bounds<Pixels>, scale: f32) -> Result<(), String> {
        let x = (f32::from(bounds.origin.x) * scale)
            .round()
            .to_i32()
            .ok_or("Invalid X11 window x coordinate")?;
        let y = (f32::from(bounds.origin.y) * scale)
            .round()
            .to_i32()
            .ok_or("Invalid X11 window y coordinate")?;
        let atom = self
            .connection
            .intern_atom(false, b"_NET_MOVERESIZE_WINDOW")
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?
            .atom;
        let message = ClientMessageEvent::new(
            32,
            self.window,
            atom,
            [
                STATIC_GRAVITY | X_POSITION | Y_POSITION | SOURCE_APPLICATION,
                u32::from_ne_bytes(x.to_ne_bytes()),
                u32::from_ne_bytes(y.to_ne_bytes()),
                0,
                0,
            ],
        );
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        self.connection.flush().map_err(|error| error.to_string())
    }

    fn atom(&self, name: &[u8]) -> Result<u32, String> {
        Ok(self
            .connection
            .intern_atom(false, name)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?
            .atom)
    }

    // EWMH `_NET_WM_STATE` request: action 0 removes, 1 adds.
    fn change_state(&self, add: bool, first: &[u8], second: Option<&[u8]>) -> Result<(), String> {
        let second = second.map_or(Ok(0), |name| self.atom(name))?;
        let message = ClientMessageEvent::new(
            32,
            self.window,
            self.atom(b"_NET_WM_STATE")?,
            [u32::from(add), self.atom(first)?, second, 1, 0],
        );
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        self.connection.flush().map_err(|error| error.to_string())
    }

    pub fn maximize(&self) -> Result<(), String> {
        self.change_state(
            true,
            b"_NET_WM_STATE_MAXIMIZED_VERT",
            Some(b"_NET_WM_STATE_MAXIMIZED_HORZ"),
        )
    }

    pub fn set_skip_taskbar(&self, skip: bool) -> Result<(), String> {
        self.change_state(skip, b"_NET_WM_STATE_SKIP_TASKBAR", None)
    }

    /// Whether the window manager has minimized (iconified) the window.
    pub fn is_minimized(&self) -> Result<bool, String> {
        let hidden = self.atom(b"_NET_WM_STATE_HIDDEN")?;
        let state = self
            .connection
            .get_property(
                false,
                self.window,
                self.atom(b"_NET_WM_STATE")?,
                AtomEnum::ATOM,
                0,
                64,
            )
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?;
        Ok(state
            .value32()
            .is_some_and(|mut atoms| atoms.any(|atom| atom == hidden)))
    }
}

// X11 window managers read ARGB icons from this EWMH window property.
/// Sets the `X11` window icon.
pub fn set_icon(window: &Window) -> Result<(), String> {
    let Some(x11) = X11Window::new(window)? else {
        return Ok(());
    };
    let property = x11
        .connection
        .intern_atom(false, b"_NET_WM_ICON")
        .map_err(|error| error.to_string())?
        .reply()
        .map_err(|error| error.to_string())?
        .atom;
    let images = icons([16, 32, 48, 64, 128]).map_err(|error| error.to_string())?;
    let mut payload = Vec::new();
    for image in images {
        payload.extend([image.width(), image.height()]);
        payload.extend(image.pixels().map(|pixel| {
            let [r, g, b, a] = pixel.0;
            u32::from_be_bytes([a, r, g, b])
        }));
    }
    x11.connection
        .change_property32(
            PropMode::REPLACE,
            x11.window,
            property,
            AtomEnum::CARDINAL,
            &payload,
        )
        .map_err(|error| error.to_string())?
        .check()
        .map_err(|error| error.to_string())
}

/// X11 override-redirect popups are unmanaged. The WM ignores `_NET_ACTIVE_WINDOW`
/// for them, so give the mapped popup keyboard focus directly.
pub fn focus_popup(window: &Window) -> Result<(), String> {
    use x11rb::protocol::xproto::InputFocus;
    if let Some(x11) = X11Window::new(window)? {
        x11.connection
            .set_input_focus(InputFocus::PARENT, x11.window, x11rb::CURRENT_TIME)
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
