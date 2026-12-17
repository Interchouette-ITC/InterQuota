use gpui::{Bounds, DisplayId, point, px, size};
use num_traits::ToPrimitive;
use tokio::sync::mpsc::UnboundedSender;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, Rect, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

use super::{Anchor, Request};

pub(super) fn start(
    requests: UnboundedSender<Request>,
) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let [image] = crate::branding::icons([32])?;
    let icon = Icon::from_rgba(image.into_raw(), 32, 32)?;
    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("InterQuota")
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(false)
        .build()?;
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button,
            button_state: MouseButtonState::Down,
            rect,
            ..
        }
        | TrayIconEvent::DoubleClick { button, rect, .. } = event
        {
            let request = match button {
                MouseButton::Left => Request::Show,
                MouseButton::Right => {
                    let Some(anchor) = anchor(rect) else { return };
                    Request::Toggle(anchor)
                }
                MouseButton::Middle => return,
            };
            let _ = requests.send(request);
        }
    }));
    Ok(tray)
}

#[cfg(target_os = "windows")]
fn anchor(rect: Rect) -> Option<Anchor> {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    };
    let position = POINT {
        x: rect.position.x.to_i32()?,
        y: rect.position.y.to_i32()?,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>().try_into().ok()?,
        ..Default::default()
    };
    let (mut dpi_x, mut dpi_y) = (0, 0);
    // SAFETY: MonitorFromPoint returns a system-owned handle. The output buffers
    // are live for each call and MONITORINFO has its required size initialized.
    let monitor = unsafe {
        let monitor = MonitorFromPoint(position, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &raw mut info) == 0
            || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) < 0
            || dpi_x == 0
        {
            return None;
        }
        monitor
    };
    let scale = dpi_x.to_f32()? / 96.;
    let logical = |n: i32| px(n.to_f32().unwrap_or_default() / scale);
    let work = info.rcWork;
    Some(Anchor {
        display: Some(DisplayId::new(monitor.addr().try_into().ok()?)),
        screen: Bounds::new(
            point(logical(work.left), logical(work.top)),
            size(
                logical(work.right - work.left),
                logical(work.bottom - work.top),
            ),
        ),
        icon: Bounds::new(
            point(logical(position.x), logical(position.y)),
            size(
                px(rect.size.width.to_f32()? / scale),
                px(rect.size.height.to_f32()? / scale),
            ),
        ),
    })
}

#[cfg(target_os = "macos")]
fn anchor(rect: Rect) -> Option<Anchor> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSScreen};
    use objc2_foundation::{NSNumber, ns_string};

    // GPUI takes top-left, display-local points on macOS. Find the screen
    // under the press before the pointer can move to another display.
    let cursor = NSEvent::mouseLocation();
    let screen = NSScreen::screens(MainThreadMarker::new()?)
        .iter()
        .find(|screen| {
            let frame = screen.frame();
            (frame.origin.x..frame.origin.x + frame.size.width).contains(&cursor.x)
                && (frame.origin.y..frame.origin.y + frame.size.height).contains(&cursor.y)
        })?;
    let id = screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?
        .downcast::<NSNumber>()
        .ok()?
        .unsignedIntValue();
    let frame = screen.frame();
    let work = screen.visibleFrame();
    let scale = screen.backingScaleFactor();
    let x = rect.position.x / scale - frame.origin.x;
    Some(Anchor {
        display: Some(DisplayId::new(id.into())),
        screen: Bounds::new(
            point(
                px((work.origin.x - frame.origin.x).to_f32()?),
                px(
                    (frame.origin.y + frame.size.height - work.origin.y - work.size.height)
                        .to_f32()?,
                ),
            ),
            size(
                px(work.size.width.to_f32()?),
                px(work.size.height.to_f32()?),
            ),
        ),
        icon: Bounds::new(
            point(px(x.to_f32()?), px(0.)),
            size(
                px((f64::from(rect.size.width) / scale).to_f32()?),
                px((f64::from(rect.size.height) / scale).to_f32()?),
            ),
        ),
    })
}

/// Shows or hides the supplied GPUI window (not the tray icon).
#[cfg(target_os = "windows")]
pub fn set_visible(window: &gpui::Window, visible: bool) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, ShowWindowAsync};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return false;
    };
    // SAFETY: GPUI owns the live HWND. Posting avoids synchronous focus
    // callbacks while the window is borrowed by the menu or close handler.
    unsafe { ShowWindowAsync(win.hwnd.get() as _, if visible { SW_SHOW } else { SW_HIDE }) != 0 }
}
