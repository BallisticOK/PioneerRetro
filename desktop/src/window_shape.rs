use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, GetWindowRect, WMSZ_BOTTOM, WMSZ_BOTTOMLEFT, WMSZ_LEFT, WMSZ_TOP,
            WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WM_NCDESTROY, WM_SIZING,
        },
    },
};

const SUBCLASS_ID: usize = 1;
pub const DESIGN_WIDTH: f32 = 800.;

pub fn design_height(drawer: bool) -> f32 {
    if drawer {
        742.
    } else {
        306.
    }
}

/// Constrain native interactive resizing before Windows changes the surface size.
/// The ordinary opaque HWND stays intact throughout mouse movement and repainting.
#[derive(Default)]
pub struct WindowAspect {
    applied: Option<(HWND, usize)>,
}

impl WindowAspect {
    pub fn update(&mut self, frame: &eframe::Frame, drawer: bool) {
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        let height = design_height(drawer) as usize;
        if self.applied == Some((hwnd, height)) {
            return;
        }
        if let Some((old, _)) = self.applied {
            if old != hwnd {
                let _ = unsafe { RemoveWindowSubclass(old, Some(aspect_proc), SUBCLASS_ID) };
            }
        }
        if unsafe { SetWindowSubclass(hwnd, Some(aspect_proc), SUBCLASS_ID, height) }.as_bool() {
            self.applied = Some((hwnd, height));
        }
    }
}

impl Drop for WindowAspect {
    fn drop(&mut self) {
        if let Some((hwnd, _)) = self.applied {
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(aspect_proc), SUBCLASS_ID) };
        }
    }
}

unsafe extern "system" fn aspect_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    height: usize,
) -> LRESULT {
    if message == WM_SIZING && lparam.0 != 0 {
        let mut client = RECT::default();
        let mut outer = RECT::default();
        if GetClientRect(hwnd, &mut client).is_ok() && GetWindowRect(hwnd, &mut outer).is_ok() {
            let border_width = (outer.right - outer.left) - (client.right - client.left);
            let border_height = (outer.bottom - outer.top) - (client.bottom - client.top);
            let side = wparam.0 as u32;
            let proposed = &mut *(lparam.0 as *mut RECT);
            let ratio = height as f32 / DESIGN_WIDTH;
            let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
            let width = if matches!(side, WMSZ_TOP | WMSZ_BOTTOM) {
                (proposed.bottom - proposed.top - border_height) as f32 / ratio
            } else {
                (proposed.right - proposed.left - border_width) as f32
            }
            .clamp(480. * dpi, 1280. * dpi);
            let outer_width = width.round() as i32 + border_width;
            let outer_height = (width * ratio).round() as i32 + border_height;
            if matches!(side, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
                proposed.left = proposed.right - outer_width;
            } else {
                proposed.right = proposed.left + outer_width;
            }
            if matches!(side, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
                proposed.top = proposed.bottom - outer_height;
            } else {
                proposed.bottom = proposed.top + outer_height;
            }
            return LRESULT(1);
        }
    }
    if message == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(aspect_proc), id);
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}
