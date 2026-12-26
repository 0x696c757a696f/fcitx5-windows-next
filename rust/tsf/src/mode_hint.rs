//! A short-lived label beside the caret that names the input mode after the
//! user switches it (英 for letters, else the schema or input method name),
//! so the switch shows where they are typing.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::ptr::null_mut;

use fcitx5_protocol_core::CaretRect;
use windows::Win32::Foundation::{
    COLORREF, ERROR_SUCCESS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    DrawTextW, GdiFlush, GetMonitorInfoW, GetTextExtentPoint32W, MonitorFromPoint, SelectObject,
    SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS,
    DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_NORMAL, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging as wam;
use windows_core::{w, PCWSTR};

use super::current_module_handle;
use super::width_sign::{self, Piece};

const CLASS_NAME: PCWSTR = w!("Fcitx5WindowsNextModeHint");
const HIDE_TIMER: usize = 1;
/// A width sign's side as a share of the line height: about the height of a
/// Han character's ink.
const SIGN_SHARE: f32 = 0.6;
const VISIBLE_MILLISECONDS: u32 = 1200;
/// Sizes in pixels at 96 DPI.
const FONT_HEIGHT: f32 = 15.0;
const PADDING_X: f32 = 10.0;
const PADDING_Y: f32 = 4.0;
const CORNER_RADIUS: f32 = 6.0;
const CARET_GAP: f32 = 4.0;
/// The input method's own icon and the room between it and the text.
const ICON_SIDE: f32 = 16.0;
const ICON_GAP: f32 = 6.0;
const BACKGROUND_OPACITY: f32 = 0.96;

/// Colors as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HintColors {
    pub background: u32,
    pub border: u32,
    pub ink: u32,
}

impl HintColors {
    pub const LIGHT: Self = Self {
        background: 0xffffff,
        border: 0xd1d1d1,
        ink: 0x1f1f1f,
    };
    pub const DARK: Self = Self {
        background: 0x2b2b2b,
        border: 0x454545,
        ink: 0xffffff,
    };
}

fn channel(color: u32, shift: u32) -> f32 {
    ((color >> shift) & 0xff) as f32
}

fn mix(from: u32, to: u32, amount: f32) -> [f32; 3] {
    [16, 8, 0]
        .map(|shift| channel(from, shift) + (channel(to, shift) - channel(from, shift)) * amount)
}

/// How much of the pixel centered at (`x`, `y`) lies inside a rounded
/// rectangle inset by `inset`, as 0..=1 with one pixel of anti-aliasing.
fn rounded_coverage(x: f32, y: f32, width: f32, height: f32, radius: f32, inset: f32) -> f32 {
    let half_width = width / 2.0 - inset;
    let half_height = height / 2.0 - inset;
    let radius = (radius - inset).clamp(0.0, half_width.min(half_height));
    let dx = (x - width / 2.0).abs() - (half_width - radius);
    let dy = (y - height / 2.0).abs() - (half_height - radius);
    let outside = dx.max(0.0).hypot(dy.max(0.0));
    let distance = outside + dx.max(dy).min(0.0) - radius;
    (0.5 - distance).clamp(0.0, 1.0)
}

/// Turns white-on-black GDI text into the finished hint: a bordered rounded
/// rectangle with the text in the ink color, as premultiplied BGRA.
pub(crate) fn compose_hint(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    radius: f32,
    border_width: f32,
    colors: HintColors,
) {
    for (index, pixel) in pixels.iter_mut().enumerate().take(width * height) {
        let x = (index % width) as f32 + 0.5;
        let y = (index / width) as f32 + 0.5;
        let shape = rounded_coverage(x, y, width as f32, height as f32, radius, 0.0);
        if shape <= 0.0 {
            *pixel = 0;
            continue;
        }
        let inner = rounded_coverage(x, y, width as f32, height as f32, radius, border_width);
        let text = (*pixel & 0xff)
            .max((*pixel >> 8) & 0xff)
            .max((*pixel >> 16) & 0xff) as f32
            / 255.0;
        let fill = mix(colors.border, colors.background, inner);
        let fill = (u32::from(fill[0] as u8) << 16)
            | (u32::from(fill[1] as u8) << 8)
            | u32::from(fill[2] as u8);
        let color = mix(fill, colors.ink, text);
        let alpha = shape * (BACKGROUND_OPACITY + (1.0 - BACKGROUND_OPACITY) * text);
        let [red, green, blue] = color.map(|value| (value * alpha).round() as u32);
        *pixel = (((alpha * 255.0).round() as u32) << 24) | (red << 16) | (green << 8) | blue;
    }
}

/// Recovers an icon's own transparency from two drawings of it, one on
/// black and one on white, as premultiplied BGRA. GDI draws icons with and
/// without an alpha channel alike this way, where reading the alpha byte
/// after a single drawing would not.
pub(crate) fn icon_from_two_backgrounds(on_black: &[u32], on_white: &[u32]) -> Vec<u32> {
    on_black
        .iter()
        .zip(on_white)
        .map(|(black, white)| {
            let channel = |shift: u32| {
                let (dark, light) = ((black >> shift) & 0xff, (white >> shift) & 0xff);
                255_u32.saturating_sub(light.saturating_sub(dark))
            };
            let alpha = channel(0).min(channel(8)).min(channel(16));
            if alpha == 0 {
                0
            } else {
                (alpha << 24) | (black & 0x00ff_ffff)
            }
        })
        .collect()
}

/// Lays a premultiplied square picture over premultiplied pixels.
pub(crate) fn blend_over(
    pixels: &mut [u32],
    width: usize,
    left: usize,
    top: usize,
    picture: &[u32],
    side: usize,
) {
    for (index, source) in picture.iter().enumerate().take(side * side) {
        let alpha = source >> 24;
        if alpha == 0 {
            continue;
        }
        let (x, y) = (left + index % side, top + index / side);
        let Some(target) = (x < width).then(|| pixels.get_mut(y * width + x)).flatten() else {
            continue;
        };
        let keep = 255 - alpha;
        let channel = |shift: u32| {
            let below = (*target >> shift) & 0xff;
            (((source >> shift) & 0xff) + (below * keep + 127) / 255).min(255)
        };
        *target = (channel(24) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
    }
}

/// The icon file drawn at `side` pixels, as premultiplied BGRA.
fn icon_picture(path: &str, side: i32) -> Option<Vec<u32>> {
    let icon = super::input_mode::load_icon_file(path, side)?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: every GDI object created here is selected out and deleted
    // before returning, and the icon is destroyed; `bits` points at
    // side*side pixels owned by `bitmap` while it is alive.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits: *mut c_void = null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let picture = match bitmap {
            Ok(bitmap) if !dc.is_invalid() && !bits.is_null() => {
                let previous = SelectObject(dc, bitmap.into());
                let pixels =
                    std::slice::from_raw_parts_mut(bits.cast::<u32>(), (side * side) as usize);
                let mut drawn = [Vec::new(), Vec::new()];
                for (background, copy) in [0x0000_0000_u32, 0x00ff_ffff].into_iter().zip(&mut drawn)
                {
                    pixels.fill(background);
                    let _ = wam::DrawIconEx(dc, 0, 0, icon, side, side, 0, None, wam::DI_NORMAL);
                    let _ = GdiFlush();
                    *copy = pixels.to_vec();
                }
                SelectObject(dc, previous);
                let _ = DeleteObject(bitmap.into());
                Some(icon_from_two_backgrounds(&drawn[0], &drawn[1]))
            }
            Ok(bitmap) => {
                let _ = DeleteObject(bitmap.into());
                None
            }
            Err(_) => None,
        };
        let _ = DeleteDC(dc);
        let _ = wam::DestroyIcon(icon);
        picture
    }
}

/// Where the hint goes: below the caret, or above it when that would leave
/// the work area, kept inside the work area horizontally.
pub(crate) fn hint_position(caret: &CaretRect, size: (i32, i32), gap: i32, area: RECT) -> POINT {
    let (width, height) = size;
    let below = caret.bottom + gap;
    let y = if below + height > area.bottom && caret.top - gap - height >= area.top {
        caret.top - gap - height
    } else {
        below.min(area.bottom - height)
    };
    let x = caret.left.min(area.right - width).max(area.left);
    POINT {
        x,
        y: y.max(area.top),
    }
}

fn apps_use_light_theme() -> bool {
    let mut value = 1_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: value and size are writable locals of the declared DWORD size.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status != ERROR_SUCCESS || value != 0
}

/// The scaling of the monitor that shows `point`.
pub(crate) fn dpi_at(point: POINT) -> u32 {
    let (mut dpi_x, mut dpi_y) = (96, 96);
    // SAFETY: both results are writable locals.
    let _ = unsafe {
        GetDpiForMonitor(
            MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
            MDT_EFFECTIVE_DPI,
            &mut dpi_x,
            &mut dpi_y,
        )
    };
    dpi_x
}

/// The system caret of this thread in screen coordinates, for hosts whose
/// text field did not report one with the last key.
pub(crate) fn gui_thread_caret() -> Option<CaretRect> {
    let mut info = wam::GUITHREADINFO {
        cbSize: std::mem::size_of::<wam::GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` carries its size and is writable.
    unsafe { wam::GetGUIThreadInfo(0, &mut info) }.ok()?;
    if info.hwndCaret.is_invalid() {
        return None;
    }
    let mut top_left = POINT {
        x: info.rcCaret.left,
        y: info.rcCaret.top,
    };
    let mut bottom_right = POINT {
        x: info.rcCaret.right,
        y: info.rcCaret.bottom,
    };
    // SAFETY: hwndCaret is this thread's live caret window and the points are
    // writable locals.
    unsafe {
        if !ClientToScreen(info.hwndCaret, &mut top_left).as_bool()
            || !ClientToScreen(info.hwndCaret, &mut bottom_right).as_bool()
        {
            return None;
        }
    }
    // SAFETY: hwndCaret is a live window.
    let dpi = unsafe { GetDpiForWindow(info.hwndCaret) };
    Some(CaretRect {
        valid: true,
        left: top_left.x,
        top: top_left.y,
        right: bottom_right.x,
        bottom: bottom_right.y,
        dpi: if dpi == 0 { 96 } else { dpi },
    })
}

unsafe extern "system" fn hint_window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == wam::WM_TIMER && wparam.0 == HIDE_TIMER {
        // SAFETY: `window` is the hint window this procedure belongs to.
        unsafe {
            let _ = wam::KillTimer(Some(window), HIDE_TIMER);
            let _ = wam::ShowWindow(window, wam::SW_HIDE);
        }
        return LRESULT(0);
    }
    if message == wam::WM_MOUSEACTIVATE {
        return LRESULT(wam::MA_NOACTIVATE as isize);
    }
    // SAFETY: forwards every other message to the default procedure.
    unsafe { wam::DefWindowProcW(window, message, wparam, lparam) }
}

fn module_instance() -> Option<HINSTANCE> {
    current_module_handle().map(|module| HINSTANCE(module.0))
}

/// The hint window of one text service thread. It is created on first use
/// and destroyed with the service, on that thread.
pub(crate) struct ModeHint {
    window: HWND,
}

impl ModeHint {
    pub fn new() -> Option<Self> {
        let instance = module_instance()?;
        let class = wam::WNDCLASSW {
            lpfnWndProc: Some(hint_window_procedure),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        // SAFETY: the class name is static. Registering again on another
        // thread fails harmlessly; the class is registered under this DLL so
        // it never outlives it in the host.
        unsafe {
            wam::RegisterClassW(&class);
        }
        // SAFETY: the class was registered above under the same instance.
        let window = unsafe {
            wam::CreateWindowExW(
                wam::WS_EX_LAYERED
                    | wam::WS_EX_TRANSPARENT
                    | wam::WS_EX_TOOLWINDOW
                    | wam::WS_EX_TOPMOST
                    | wam::WS_EX_NOACTIVATE,
                CLASS_NAME,
                w!(""),
                wam::WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .ok()?;
        Some(Self { window })
    }

    /// Shows `text`, led by the input method's own icon when it has one.
    pub fn show(&self, text: &str, icon: Option<&str>, caret: CaretRect) {
        if text.is_empty() || !caret.valid {
            return;
        }
        let scale = caret.dpi.max(96) as f32 / 96.0;
        let colors = if apps_use_light_theme() {
            HintColors::LIGHT
        } else {
            HintColors::DARK
        };
        if !self.paint(text, icon, &caret, scale, colors) {
            return;
        }
        // SAFETY: the window belongs to this thread; the timer hides it.
        unsafe {
            let _ = wam::ShowWindow(self.window, wam::SW_SHOWNOACTIVATE);
            let _ = wam::SetTimer(Some(self.window), HIDE_TIMER, VISIBLE_MILLISECONDS, None);
        }
    }

    fn paint(
        &self,
        text: &str,
        icon: Option<&str>,
        caret: &CaretRect,
        scale: f32,
        colors: HintColors,
    ) -> bool {
        let icon_side = (ICON_SIDE * scale).round() as i32;
        let icon = icon.and_then(|path| icon_picture(path, icon_side));
        let icon_room = if icon.is_some() {
            icon_side + (ICON_GAP * scale).round() as i32
        } else {
            0
        };
        let mut pieces = width_sign::pieces(text);
        // SAFETY: every GDI object created here is selected out and deleted
        // before returning; `bits` points at width*height pixels owned by
        // `bitmap` while it is alive.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return false;
            }
            let font = CreateFontW(
                -(FONT_HEIGHT * scale).round() as i32,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Microsoft YaHei UI"),
            );
            let previous_font = SelectObject(dc, font.into());
            // The font's line height, also for a hint that is one sign.
            let mut extent = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &[u16::from(b'A')], &mut extent);
            let sign_side = (extent.cy as f32 * SIGN_SHARE).round().max(1.0) as i32;
            let advances: Vec<i32> = pieces
                .iter()
                .map(|piece| match piece {
                    Piece::Text(run) => {
                        let mut size = SIZE::default();
                        let _ = GetTextExtentPoint32W(dc, run, &mut size);
                        size.cx
                    }
                    Piece::Sign(_) => sign_side,
                })
                .collect();
            extent.cx = advances.iter().sum();
            let height = extent.cy + (2.0 * PADDING_Y * scale).round() as i32;
            let height = height.max(icon_side + (2.0 * PADDING_Y * scale).round() as i32);
            let padding = (PADDING_X * scale).round() as i32;
            let width = (extent.cx + icon_room + 2 * padding).max(height);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let painted = match bitmap {
                Ok(bitmap) if !bits.is_null() && width > 0 && height > 0 => {
                    let previous_bitmap = SelectObject(dc, bitmap.into());
                    SetBkMode(dc, TRANSPARENT);
                    SetTextColor(dc, COLORREF(0x00ff_ffff));
                    let mut left = icon_room + (width - icon_room - extent.cx) / 2;
                    let mut signs = Vec::new();
                    for (piece, advance) in pieces.iter_mut().zip(&advances) {
                        match piece {
                            Piece::Text(run) => {
                                let mut rect = RECT {
                                    left,
                                    top: 0,
                                    right: left + advance,
                                    bottom: height,
                                };
                                DrawTextW(
                                    dc,
                                    run,
                                    &mut rect,
                                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                                );
                            }
                            Piece::Sign(full) => signs.push((left, *full)),
                        }
                        left += advance;
                    }
                    let _ = GdiFlush();
                    let pixels = std::slice::from_raw_parts_mut(
                        bits.cast::<u32>(),
                        (width * height) as usize,
                    );
                    for (left, full) in signs {
                        width_sign::paint(
                            pixels,
                            width as usize,
                            left.max(0) as usize,
                            ((height - sign_side) / 2).max(0) as usize,
                            sign_side as usize,
                            full,
                        );
                    }
                    compose_hint(
                        pixels,
                        width as usize,
                        height as usize,
                        CORNER_RADIUS * scale,
                        scale.round().max(1.0),
                        colors,
                    );
                    if let Some(icon) = &icon {
                        blend_over(
                            pixels,
                            width as usize,
                            padding as usize,
                            ((height - icon_side) / 2).max(0) as usize,
                            icon,
                            icon_side as usize,
                        );
                    }
                    let position = self.position(caret, (width, height), scale);
                    let size = SIZE {
                        cx: width,
                        cy: height,
                    };
                    let source = POINT::default();
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let updated = wam::UpdateLayeredWindow(
                        self.window,
                        None,
                        Some(&position),
                        Some(&size),
                        Some(dc),
                        Some(&source),
                        COLORREF(0),
                        Some(&blend),
                        wam::ULW_ALPHA,
                    )
                    .is_ok();
                    SelectObject(dc, previous_bitmap);
                    let _ = DeleteObject(bitmap.into());
                    updated
                }
                Ok(bitmap) => {
                    let _ = DeleteObject(bitmap.into());
                    false
                }
                Err(_) => false,
            };
            SelectObject(dc, previous_font);
            let _ = DeleteObject(font.into());
            let _ = DeleteDC(dc);
            painted
        }
    }

    fn position(&self, caret: &CaretRect, size: (i32, i32), scale: f32) -> POINT {
        let anchor = POINT {
            x: caret.left,
            y: caret.bottom,
        };
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `monitor` carries its size and is writable.
        let area = unsafe {
            let handle = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(handle, &mut monitor).as_bool() {
                monitor.rcWork
            } else {
                RECT {
                    left: i32::MIN / 2,
                    top: i32::MIN / 2,
                    right: i32::MAX / 2,
                    bottom: i32::MAX / 2,
                }
            }
        };
        hint_position(caret, size, (CARET_GAP * scale).round() as i32, area)
    }
}

impl Drop for ModeHint {
    fn drop(&mut self) {
        // SAFETY: the window was created on this thread by this module; the
        // class unregisters only once no other thread's hint still uses it.
        unsafe {
            let _ = wam::DestroyWindow(self.window);
            if let Some(instance) = module_instance() {
                let _ = wam::UnregisterClassW(CLASS_NAME, Some(instance));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caret(left: i32, top: i32, bottom: i32) -> CaretRect {
        CaretRect {
            valid: true,
            left,
            top,
            right: left + 1,
            bottom,
            dpi: 96,
        }
    }

    const AREA: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    #[test]
    fn hint_sits_below_the_caret_and_stays_on_screen() {
        assert_eq!(
            hint_position(&caret(100, 200, 220), (40, 24), 4, AREA),
            POINT { x: 100, y: 224 }
        );
        // Near the bottom it moves above the caret.
        assert_eq!(
            hint_position(&caret(100, 1010, 1030), (40, 24), 4, AREA),
            POINT { x: 100, y: 982 }
        );
        // Near the right edge it moves left.
        assert_eq!(
            hint_position(&caret(1910, 200, 220), (40, 24), 4, AREA),
            POINT { x: 1880, y: 224 }
        );
    }

    #[test]
    fn an_icon_keeps_its_transparency_over_the_card() {
        // Opaque red, half-covered white, and nothing.
        let on_black = [0x00ff_0000, 0x0080_8080, 0x0000_0000];
        let on_white = [0x00ff_0000, 0x00ff_ffff, 0x00ff_ffff];
        let picture = icon_from_two_backgrounds(&on_black, &on_white);
        assert_eq!(picture, [0xffff_0000, 0x8080_8080, 0]);
        let mut card = [0xff00_00ff_u32; 4];
        blend_over(&mut card, 2, 0, 0, &[0xffff_0000, 0, 0, 0], 2);
        assert_eq!(card, [0xffff_0000, 0xff00_00ff, 0xff00_00ff, 0xff00_00ff]);
        // Out of range: nothing is written and nothing panics.
        blend_over(&mut card, 2, 1, 1, &[0xffff_ffff; 4], 2);
        assert_eq!(card[3], 0xffff_ffff);
    }

    #[test]
    fn hint_is_a_rounded_card_with_inked_text() {
        let (width, height) = (32, 20);
        let mut pixels = vec![0_u32; width * height];
        // One pixel of full text coverage in the middle.
        pixels[10 * width + 16] = 0x00ff_ffff;
        compose_hint(&mut pixels, width, height, 6.0, 1.0, HintColors::DARK);
        // The corner is outside the rounded shape.
        assert_eq!(pixels[0], 0);
        // The text pixel is opaque ink.
        assert_eq!(pixels[10 * width + 16], 0xffff_ffff);
        // The background is nearly opaque and premultiplied.
        let background = pixels[10 * width + 4];
        let alpha = background >> 24;
        assert!(alpha > 240, "alpha {alpha:#x}");
        assert!((background & 0xff) <= alpha);
        // The edge carries the border color.
        let edge = pixels[10 * width];
        assert!(edge >> 24 > 0);
        assert_ne!(edge & 0x00ff_ffff, background & 0x00ff_ffff);
    }
}
