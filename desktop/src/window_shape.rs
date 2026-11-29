use eframe::egui::Rect;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, CombineRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, HGDIOBJ, HRGN,
        RGN_OR,
    },
    UI::WindowsAndMessaging::GetWindowRect,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outline {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    diameter: i32,
}

impl Outline {
    fn from_rect(rect: Rect, radius: f32, scale: f32, offset: POINT) -> Self {
        Self {
            left: (rect.left() * scale).ceil() as i32 + offset.x,
            top: (rect.top() * scale).ceil() as i32 + offset.y,
            right: (rect.right() * scale).floor() as i32 + offset.x,
            bottom: (rect.bottom() * scale).floor() as i32 + offset.y,
            diameter: (2. * radius * scale).round().max(1.) as i32,
        }
    }

    fn region(self) -> HRGN {
        unsafe {
            CreateRoundRectRgn(
                self.left,
                self.top,
                self.right,
                self.bottom,
                self.diameter,
                self.diameter,
            )
        }
    }
}

/// Windows GL drivers may present transparent framebuffer pixels as opaque black.
/// Clip the real HWND to the painted receiver and drawer so the desktop is visible
/// and receives pointer input outside the hardware silhouette.
#[derive(Default)]
pub struct WindowShape {
    applied: Option<(isize, Outline, Option<Outline>)>,
}

impl WindowShape {
    pub fn update(
        &mut self,
        frame: &eframe::Frame,
        scale: f32,
        cabinet: Rect,
        drawer: Option<Rect>,
    ) {
        if !cabinet.is_positive() || !scale.is_finite() || scale <= 0. {
            return;
        }
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        let mut outer = RECT::default();
        let mut origin = POINT::default();
        if unsafe { GetWindowRect(hwnd, &mut outer) }.is_err()
            || !unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool()
        {
            return;
        }
        let offset = POINT {
            x: origin.x - outer.left,
            y: origin.y - outer.top,
        };
        let body = Outline::from_rect(cabinet, 9., scale, offset);
        let drawer = drawer
            .filter(|r| r.is_positive())
            .map(|r| Outline::from_rect(r, 5., scale, offset));
        let key = (handle.hwnd.get(), body, drawer);
        if self.applied == Some(key) {
            return;
        }
        let region = body.region();
        if region.0.is_null() {
            return;
        }
        if let Some(drawer) = drawer {
            let extra = drawer.region();
            if extra.0.is_null() {
                let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
                return;
            }
            let result = unsafe { CombineRgn(Some(region), Some(region), Some(extra), RGN_OR) };
            let _ = unsafe { DeleteObject(HGDIOBJ(extra.0)) };
            if result.0 == 0 {
                let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
                return;
            }
        }
        // On success the system owns the region. On failure it is still ours.
        if unsafe { SetWindowRgn(hwnd, Some(region), true) } != 0 {
            self.applied = Some(key);
        } else {
            let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
        }
    }
}
