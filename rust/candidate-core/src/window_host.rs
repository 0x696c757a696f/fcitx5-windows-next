//! Minimal Win32 candidate-window host primitives.
//!
//! Rust owns class registration, HWND lifetime, WndProc storage, and the
//! message pump. The C++ callback remains a narrow adapter for direct Fcitx
//! objects and the already-frozen candidate interaction state.

#![deny(unsafe_op_in_unsafe_fn)]

use core::ffi::c_void;

const AC_SRC_ALPHA: u8 = 1;
const GWL_USERDATA: i32 = -21;
const ULW_ALPHA: u32 = 2;
const SW_SHOWNOACTIVATE: i32 = 4;
const HTCLIENT: isize = 1;
const MA_NOACTIVATE: isize = 3;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_NOZORDER: u32 = 0x0004;
const WM_DESTROY: u32 = 0x0002;
const WM_DPICHANGED: u32 = 0x02E0;
const WM_MOUSEACTIVATE: u32 = 0x0021;
const WM_NCCREATE: u32 = 0x0081;
const WM_NCDESTROY: u32 = 0x0082;
const WM_NCHITTEST: u32 = 0x0084;
const WM_QUIT_ERROR: i32 = 1;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_POPUP: u32 = 0x8000_0000;

type Hwnd = *mut c_void;
type Hdc = *mut c_void;
type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;
pub(crate) type CandidateWindowCallback =
    unsafe extern "system" fn(*mut c_void, Hwnd, u32, usize, isize) -> isize;

const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const SRCCOPY: u32 = 0x00CC_0020;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct BlendFunction {
    operation: u8,
    flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: Point,
}

#[repr(C)]
struct WndClassW {
    style: u32,
    window_proc: Option<WndProc>,
    class_extra: i32,
    window_extra: i32,
    instance: *mut c_void,
    icon: *mut c_void,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct CreateStructW {
    create_params: *mut c_void,
    instance: *mut c_void,
    menu: *mut c_void,
    parent: Hwnd,
    height: i32,
    width: i32,
    y: i32,
    x: i32,
    style: i32,
    name: *const u16,
    class: *const u16,
    extended_style: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fcitx5CandidateWindowCreateInput {
    pub instance: *mut c_void,
    pub owner: *mut c_void,
    pub callback: Option<CandidateWindowCallback>,
    pub class_name: *const u16,
    pub class_name_len: usize,
    pub visible: u8,
}

struct WindowHost {
    owner: *mut c_void,
    callback: CandidateWindowCallback,
    creation_complete: bool,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        extended_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: *mut c_void,
        instance: *mut c_void,
        parameter: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> isize;
    fn DestroyWindow(window: Hwnd) -> i32;
    fn DispatchMessageW(message: *const Msg) -> isize;
    fn GetMessageW(message: *mut Msg, window: Hwnd, min: u32, max: u32) -> i32;
    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(window: Hwnd, index: i32) -> isize;
    #[cfg(target_pointer_width = "32")]
    fn GetWindowLongW(window: Hwnd, index: i32) -> i32;
    fn LoadCursorW(instance: *mut c_void, cursor: *const u16) -> *mut c_void;
    fn RegisterClassW(class: *const WndClassW) -> u16;
    #[cfg(target_pointer_width = "64")]
    fn SetWindowLongPtrW(window: Hwnd, index: i32, value: isize) -> isize;
    #[cfg(target_pointer_width = "32")]
    fn SetWindowLongW(window: Hwnd, index: i32, value: i32) -> i32;
    fn SetWindowPos(
        window: Hwnd,
        insert_after: Hwnd,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn ShowWindow(window: Hwnd, command: i32) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn TranslateMessage(message: *const Msg) -> i32;
    fn UpdateLayeredWindow(
        window: Hwnd,
        screen: Hdc,
        position: *const Point,
        size: *const Point,
        source: Hdc,
        source_origin: *const Point,
        color_key: u32,
        blend: *const BlendFunction,
        flags: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateDIBSection(
        dc: Hdc,
        bmi: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn CreateCompatibleDC(dc: Hdc) -> Hdc;
    #[allow(dead_code)]
    fn DeleteDC(dc: Hdc) -> i32;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn SelectObject(dc: Hdc, object: *mut c_void) -> *mut c_void;
    fn StretchBlt(
        dest: Hdc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Hdc,
        x1: i32,
        y1: i32,
        w1: i32,
        h1: i32,
        rop: u32,
    ) -> i32;
}

fn quit_exit_code(wparam: usize) -> i32 {
    i32::try_from(wparam).unwrap_or(WM_QUIT_ERROR)
}

// SAFETY: `window` is a valid HWND whose user-data slot may be queried.
unsafe fn window_user_data(window: Hwnd) -> isize {
    #[cfg(target_pointer_width = "64")]
    {
        // SAFETY: window and GWL_USERDATA are passed directly to user32.
        unsafe { GetWindowLongPtrW(window, GWL_USERDATA) }
    }
    #[cfg(target_pointer_width = "32")]
    {
        // SAFETY: x86 Win32 exposes the documented GetWindowLongW macro target.
        return unsafe { GetWindowLongW(window, GWL_USERDATA) as isize };
    }
}

// SAFETY: `window` is valid and `value` is the caller's pointer-sized user-data value.
unsafe fn set_window_user_data(window: Hwnd, value: isize) {
    #[cfg(target_pointer_width = "64")]
    {
        // SAFETY: window and GWL_USERDATA are passed directly to user32.
        unsafe { SetWindowLongPtrW(window, GWL_USERDATA, value) };
    }
    #[cfg(target_pointer_width = "32")]
    {
        // SAFETY: x86 pointer-sized values fit i32 and use the Win32 macro target.
        unsafe { SetWindowLongW(window, GWL_USERDATA, value as i32) };
    }
}

unsafe extern "system" fn candidate_window_procedure(
    window: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if message == WM_NCCREATE {
        if lparam == 0 {
            return 0;
        }
        // SAFETY: Windows supplies CREATESTRUCTW for WM_NCCREATE.
        let host = unsafe {
            (*(lparam as *const CreateStructW))
                .create_params
                .cast::<WindowHost>()
        };
        if host.is_null() {
            return 0;
        }
        // SAFETY: `host` comes from Box::into_raw in the create export and
        // remains owned by this HWND until WM_NCDESTROY.
        // SAFETY: this valid HWND receives the Box handle created for this exact WM_NCCREATE.
        unsafe { set_window_user_data(window, host.cast::<()>() as isize) };
        return 1;
    }

    // SAFETY: GWLP_USERDATA is either zero or the WindowHost stored above.
    let host = unsafe { window_user_data(window) as *mut WindowHost };
    if host.is_null() {
        // SAFETY: forwards an unowned message to the default window procedure.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }

    match message {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE,
        WM_NCHITTEST => return HTCLIENT,
        WM_DPICHANGED => {
            if lparam != 0 {
                // SAFETY: WM_DPICHANGED supplies a valid suggested RECT.
                let suggested = unsafe { &*(lparam as *const Rect) };
                // SAFETY: `window` is the active HWND and the suggested values
                // come from Windows for this exact message.
                unsafe {
                    SetWindowPos(
                        window,
                        core::ptr::null_mut(),
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    )
                };
            }
            return 0;
        }
        WM_DESTROY => {
            // SAFETY: posts a thread-local quit message without dereferencing pointers.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }

    // SAFETY: `host` is valid until this WM_NCDESTROY handler releases it.
    let result = unsafe { ((*host).callback)((*host).owner, window, message, wparam, lparam) };
    if message == WM_NCDESTROY {
        // SAFETY: stops future lookups before releasing the one Box allocation
        // associated with this HWND.
        unsafe { set_window_user_data(window, 0) };
        // If CreateWindowExW later reports failure, its caller still owns the
        // Box. Successful creation transfers ownership to WM_NCDESTROY.
        // SAFETY: `host` remains valid until this WM_NCDESTROY handler releases it.
        if unsafe { (*host).creation_complete } {
            // SAFETY: WindowHost was allocated with Box::into_raw exactly once.
            unsafe { drop(Box::from_raw(host)) };
        }
    }
    result
}

/// Creates the shipping Candidate HWND with Rust-owned registration and WndProc.
///
/// # Safety
///
/// `input` and `out_window` must point to writable C-compatible structures.
/// `input.class_name` must identify `class_name_len` valid UTF-16 code units;
/// the callback and owner must remain valid until the window is destroyed.
pub unsafe extern "C" fn fcitx5_candidate_window_create(
    input: *const Fcitx5CandidateWindowCreateInput,
    out_window: *mut Hwnd,
) -> u8 {
    if input.is_null() || out_window.is_null() {
        return 0;
    }
    // SAFETY: non-null checked above; callers provide one initialized input.
    let input = unsafe { *input };
    let Some(callback) = input.callback else {
        return 0;
    };
    if input.owner.is_null()
        || input.class_name.is_null()
        || input.class_name_len == 0
        || input.class_name_len > 128
    {
        return 0;
    }
    // SAFETY: the C ABI contract requires this UTF-16 slice to be valid.
    let class_name = unsafe { core::slice::from_raw_parts(input.class_name, input.class_name_len) };
    if class_name.contains(&0) {
        return 0;
    }
    let mut registered_name = Vec::with_capacity(class_name.len() + 1);
    registered_name.extend_from_slice(class_name);
    registered_name.push(0);
    // No class drop shadow: it is a plain rectangle that ignores the rounded
    // corners of the panel.
    let class = WndClassW {
        style: 0,
        window_proc: Some(candidate_window_procedure),
        class_extra: 0,
        window_extra: 0,
        instance: input.instance,
        icon: core::ptr::null_mut(),
        // SAFETY: IDC_ARROW is a documented MAKEINTRESOURCE value.
        cursor: unsafe { LoadCursorW(core::ptr::null_mut(), 32512usize as *const u16) },
        background: core::ptr::null_mut(),
        menu_name: core::ptr::null(),
        class_name: registered_name.as_ptr(),
    };
    // SAFETY: WndClassW and its class-name storage remain valid for the call.
    unsafe { RegisterClassW(&class) };

    let extended_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED;
    let host = Box::new(WindowHost {
        owner: input.owner,
        callback,
        creation_complete: false,
    });
    let raw_host = Box::into_raw(host);
    const EMPTY_WINDOW_NAME: [u16; 1] = [0];
    // SAFETY: arguments are valid Win32 values; `raw_host` is retained by the
    // WndProc and released at WM_NCDESTROY after successful creation.
    let window = unsafe {
        CreateWindowExW(
            extended_style,
            registered_name.as_ptr(),
            EMPTY_WINDOW_NAME.as_ptr(),
            WS_POPUP,
            100,
            100,
            360,
            120,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            input.instance,
            raw_host.cast(),
        )
    };
    if window.is_null() {
        // The WndProc leaves the Box owned by this caller until CreateWindowExW
        // reports success, so this is correct both before and after WM_NCCREATE.
        // SAFETY: `raw_host` has not transferred ownership on a failed create.
        unsafe { drop(Box::from_raw(raw_host)) };
        return 0;
    }
    // SAFETY: successful creation transfers ownership to WM_NCDESTROY.
    unsafe { (*raw_host).creation_complete = true };
    if input.visible != 0 {
        // SAFETY: `window` is a valid HWND returned above.
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
    }
    // SAFETY: caller provided writable output storage.
    unsafe { *out_window = window };
    1
}

/// Destroys a Candidate HWND created by [`fcitx5_candidate_window_create`].
///
/// # Safety
///
/// `window` must be null or an HWND returned by
/// [`fcitx5_candidate_window_create`] that has not been destroyed yet.
pub unsafe extern "C" fn fcitx5_candidate_window_destroy(window: Hwnd) {
    if !window.is_null() {
        // SAFETY: the caller supplies a live HWND created by this host; Windows
        // runs WM_NCDESTROY, which releases the associated WindowHost.
        unsafe { DestroyWindow(window) };
    }
}

/// Replaces the content, position and size of the layered `window` with the
/// straight-alpha BGRA `pixels`. The alpha channel shapes the window, so
/// rounded corners blend with whatever is behind them.
///
/// # Safety
///
/// `window` must be a live layered HWND created by this module.
pub(crate) unsafe fn update_layered_window(
    window: Hwnd,
    left: i32,
    top: i32,
    pixels: &[u8],
    stride: usize,
    opacity: u8,
) -> bool {
    if window.is_null()
        || stride == 0
        || pixels.is_empty()
        || !stride.is_multiple_of(4)
        || !pixels.len().is_multiple_of(stride)
    {
        return false;
    }
    let size = Point {
        x: (stride / 4) as i32,
        y: (pixels.len() / stride) as i32,
    };
    let info = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: core::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: size.x,
            bi_height: -size.y,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            ..BitmapInfoHeader::default()
        },
        bmi_colors: [0; 1],
    };
    // SAFETY: a null DC asks for a memory DC compatible with the screen.
    let dc = unsafe { CreateCompatibleDC(core::ptr::null_mut()) };
    if dc.is_null() {
        return false;
    }
    let mut bits: *mut c_void = core::ptr::null_mut();
    // SAFETY: `dc` and `info` are valid, and `bits` receives the pixel storage.
    let bitmap = unsafe {
        CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            core::ptr::null_mut(),
            0,
        )
    };
    let mut updated = false;
    if !bitmap.is_null() && !bits.is_null() {
        // SAFETY: the 32-bit DIB section holds size.x * size.y * 4 bytes,
        // exactly the length of `pixels`, and nothing else refers to it.
        let target = unsafe { core::slice::from_raw_parts_mut(bits.cast::<u8>(), pixels.len()) };
        premultiply_bgra(pixels, target);
        let position = Point { x: left, y: top };
        let origin = Point::default();
        let blend = BlendFunction {
            operation: 0,
            flags: 0,
            source_constant_alpha: opacity,
            alpha_format: AC_SRC_ALPHA,
        };
        // SAFETY: both objects are owned by this call; the caller supplies a
        // live layered HWND, and every pointer refers to a live local.
        unsafe {
            let previous = SelectObject(dc, bitmap);
            updated = UpdateLayeredWindow(
                window,
                core::ptr::null_mut(),
                &position,
                &size,
                dc,
                &origin,
                0,
                &blend,
                ULW_ALPHA,
            ) != 0;
            SelectObject(dc, previous);
        }
    }
    // SAFETY: the DC and bitmap were created above and are no longer in use.
    unsafe {
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
    }
    updated
}

fn premultiply_bgra(source: &[u8], target: &mut [u8]) {
    let source = source.as_chunks::<4>().0;
    let target = target.as_chunks_mut::<4>().0;
    for (from, to) in source.iter().zip(target) {
        let alpha = u32::from(from[3]);
        let scaled = |channel: u8| ((u32::from(channel) * alpha + 127) / 255) as u8;
        *to = [scaled(from[0]), scaled(from[1]), scaled(from[2]), from[3]];
    }
}

/// Runs the calling thread's Win32 message pump.
///
/// Returns `WM_QUIT`'s exit code, or `1` when `GetMessageW` fails.
pub extern "C" fn fcitx5_candidate_window_run_message_loop() -> i32 {
    let mut message = Msg::default();
    loop {
        // SAFETY: `message` is valid writable storage and the null HWND with
        // zero message bounds requests this thread's complete queue.
        match unsafe { GetMessageW(&mut message, core::ptr::null_mut(), 0, 0) } {
            1 => {
                // SAFETY: GetMessageW initialized `message` before returning 1.
                unsafe { TranslateMessage(&message) };
                // SAFETY: GetMessageW initialized `message` before returning 1.
                unsafe { DispatchMessageW(&message) };
            }
            0 => return quit_exit_code(message.wparam),
            _ => return WM_QUIT_ERROR,
        }
    }
}

/// Shared implementation for the exported blit entry points.
///
/// # Safety
///
/// Same contracts as [`fcitx5_candidate_window_blit_bgra_to_dc`].
// SAFETY: `dc` is a live device context and `pixels` names the validated BGRA span below.
pub(crate) unsafe fn blit_bgra_to_dc(
    dc: Hdc,
    pixels: *const u8,
    pixel_byte_len: usize,
    pixel_stride: usize,
    client_width: i32,
    client_height: i32,
) -> u8 {
    if dc.is_null() || pixels.is_null() {
        return 0;
    }
    if pixel_stride == 0
        || pixel_byte_len == 0
        || !pixel_stride.is_multiple_of(4)
        || !pixel_byte_len.is_multiple_of(pixel_stride)
    {
        return 0;
    }
    let pix_w = (pixel_stride / 4) as i32;
    let pix_h = (pixel_byte_len / pixel_stride) as i32;
    if pix_w <= 0 || pix_h <= 0 {
        return 0;
    }
    let bmi = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: core::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: pix_w,
            bi_height: -pix_h,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            ..BitmapInfoHeader::default()
        },
        bmi_colors: [0; 1],
    };
    let mut bits: *mut c_void = core::ptr::null_mut();
    // SAFETY: `dc` is valid and `bits` receives the DIB allocation pointer.
    let bitmap = unsafe {
        CreateDIBSection(
            dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            core::ptr::null_mut(),
            0,
        )
    };
    if bitmap.is_null() || bits.is_null() {
        if !bitmap.is_null() {
            // SAFETY: `bitmap` is owned by this call.
            unsafe { DeleteObject(bitmap) };
        }
        return 0;
    }
    // SAFETY: `bits` covers pixel_byte_len bytes and pixels has that length.
    unsafe {
        core::ptr::copy_nonoverlapping(pixels.cast::<u8>(), bits.cast::<u8>(), pixel_byte_len);
    }
    // SAFETY: `dc` is a valid HDC.
    let mem_dc = unsafe { CreateCompatibleDC(dc) };
    if mem_dc.is_null() {
        // SAFETY: `bitmap` is owned by this call.
        unsafe { DeleteObject(bitmap) };
        return 0;
    }
    // SAFETY: both DC and bitmap are valid.
    let old = unsafe { SelectObject(mem_dc, bitmap) };
    // SAFETY: both DCs are valid with matching pixel formats.
    let drawn = unsafe {
        StretchBlt(
            dc,
            0,
            0,
            client_width,
            client_height,
            mem_dc,
            0,
            0,
            pix_w,
            pix_h,
            SRCCOPY,
        )
    };
    // SAFETY: restore the original bitmap selection.
    unsafe { SelectObject(mem_dc, old) };
    // SAFETY: `mem_dc` came from CreateCompatibleDC above.
    unsafe { DeleteDC(mem_dc) };
    // SAFETY: `bitmap` is owned by this call.
    unsafe { DeleteObject(bitmap) };
    u8::from(drawn != 0)
}

#[cfg(test)]
mod tests {
    use super::{premultiply_bgra, quit_exit_code};

    #[test]
    fn premultiplied_colors_never_exceed_their_alpha() {
        let mut target = [0; 12];
        premultiply_bgra(&[255, 100, 0, 128, 9, 9, 9, 0, 1, 2, 3, 255], &mut target);
        assert_eq!(target, [128, 50, 0, 128, 0, 0, 0, 0, 1, 2, 3, 255]);
    }

    #[test]
    fn quit_exit_code_rejects_values_outside_i32() {
        assert_eq!(quit_exit_code(42), 42);
        assert_eq!(quit_exit_code(usize::MAX), 1);
    }
}
