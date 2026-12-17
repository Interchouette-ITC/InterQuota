use std::sync::atomic::Ordering;
use tokio::sync::mpsc::UnboundedSender;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            AtomEnum, ClientMessageEvent, ColormapAlloc, ConnectionExt, CreateGCAux,
            CreateWindowAux, EventMask, ImageFormat, PropMode, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::{AVAILABLE, Request};
use crate::{branding::icons, tray::Anchor};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Icon {
    conn: RustConnection,
    root: u32,
    window: u32,
    gc: u32,
    depth: u8,
    scale: f32,
}

pub(super) fn start(scale: f32, requests: UnboundedSender<Request>) -> Result<bool> {
    let (conn, screen) = x11rb::connect(None)?;
    let atom = |name: &[u8]| -> Result<u32> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
    let selection = atom(format!("_NET_SYSTEM_TRAY_S{screen}").as_bytes())?;
    let owner = conn.get_selection_owner(selection)?.reply()?.owner;
    if owner == x11rb::NONE {
        return Ok(false);
    }
    let screen = &conn.setup().roots[screen];
    let root = screen.root;
    let visual = conn
        .get_property(
            false,
            owner,
            atom(b"_NET_SYSTEM_TRAY_VISUAL")?,
            AtomEnum::VISUALID,
            0,
            1,
        )?
        .reply()?
        .value32()
        .and_then(|mut values| values.next())
        .unwrap_or(screen.root_visual);
    let depth = screen
        .allowed_depths
        .iter()
        .find(|d| d.visuals.iter().any(|v| v.visual_id == visual))
        .ok_or("Unknown tray visual")?
        .depth;
    let colormap = conn.generate_id()?;
    conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?
        .check()?;
    let window = conn.generate_id()?;
    let attributes = CreateWindowAux::new()
        .background_pixel(0)
        .border_pixel(0)
        .colormap(colormap)
        .event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY | EventMask::BUTTON_PRESS);
    conn.create_window(
        depth,
        window,
        root,
        0,
        0,
        22,
        22,
        0,
        WindowClass::INPUT_OUTPUT,
        visual,
        &attributes,
    )?
    .check()?;
    let gc = conn.generate_id()?;
    conn.create_gc(gc, window, &CreateGCAux::new())?.check()?;
    conn.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"InterQuota Tray",
    )?;
    let info = atom(b"_XEMBED_INFO")?;
    conn.change_property32(PropMode::REPLACE, window, info, info, &[0, 1])?;
    // SYSTEM_TRAY_REQUEST_DOCK. The panel reparents and maps the icon.
    let dock = ClientMessageEvent::new(
        32,
        owner,
        atom(b"_NET_SYSTEM_TRAY_OPCODE")?,
        [x11rb::CURRENT_TIME, 0, window, 0, 0],
    );
    conn.send_event(false, owner, EventMask::NO_EVENT, dock)?
        .check()?;
    let icon = Icon {
        conn,
        root,
        window,
        gc,
        depth,
        scale,
    };
    std::thread::Builder::new()
        .name("interquota-tray".into())
        .spawn(move || {
            if let Err(error) = icon.run(&requests) {
                tracing::warn!(%error, "X11 tray stopped");
            }
            AVAILABLE.store(false, Ordering::Relaxed);
        })?;
    Ok(true)
}

impl Icon {
    fn run(&self, requests: &UnboundedSender<Request>) -> Result<()> {
        loop {
            let request = match self.conn.wait_for_event()? {
                Event::MapNotify(_) => {
                    self.paint()?;
                    AVAILABLE.store(true, Ordering::Relaxed);
                    continue;
                }
                Event::Expose(event) if event.count == 0 => {
                    self.paint()?;
                    continue;
                }
                Event::DestroyNotify(_) => break,
                Event::ReparentNotify(event) if event.parent == self.root => break,
                Event::ButtonPress(event) => match event.detail {
                    1 => Request::Show,
                    3 => Request::Toggle(self.anchor()?),
                    _ => continue,
                },
                _ => continue,
            };
            if requests.send(request).is_err() {
                break;
            }
        }
        Ok(())
    }

    fn paint(&self) -> Result<()> {
        let rect = self.conn.get_geometry(self.window)?.reply()?;
        let side = rect.width.min(rect.height).min(128);
        let [image] = icons([side.into()])?;
        // XRender visuals use premultiplied ARGB pixels.
        let mut bytes = Vec::with_capacity(image.len());
        for pixel in image.pixels() {
            let [r, g, b, a] = pixel.0.map(u32::from);
            let argb = a << 24 | (r * a / 255) << 16 | (g * a / 255) << 8 | (b * a / 255);
            bytes.extend(argb.to_ne_bytes());
        }
        self.conn
            .put_image(
                ImageFormat::Z_PIXMAP,
                self.window,
                self.gc,
                side,
                side,
                ((rect.width - side) / 2).try_into()?,
                ((rect.height - side) / 2).try_into()?,
                0,
                self.depth,
                &bytes,
            )?
            .check()?;
        Ok(())
    }

    fn anchor(&self) -> Result<Anchor> {
        let pos = self
            .conn
            .translate_coordinates(self.window, self.root, 0, 0)?
            .reply()?;
        let rect = self.conn.get_geometry(self.window)?.reply()?;
        super::anchor(
            &self.conn,
            self.root,
            self.scale,
            pos.dst_x,
            pos.dst_y,
            rect.width,
            rect.height,
        )
    }
}
