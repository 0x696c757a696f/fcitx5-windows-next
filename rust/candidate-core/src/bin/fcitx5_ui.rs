//! 082: Rust shipping candidate-UI host binary.
//!
//! Owns the full candidate-window runtime: command line, visual config
//! consumption, window creation through the Rust window host, the frame
//! update orchestration, paint, interaction, the presentation pipe server,
//! and the mixed-binary self-test surface. Unsafe is limited to narrow
//! Win32 FFI adapters (the `ffi` module and window-entry shims), each with
//! a SAFETY comment.
#![deny(unsafe_op_in_unsafe_fn)]
// The shipping candidate window is a GUI-subsystem binary (no console), like
// the deleted C++ wWinMain host; self-test diagnostics use exit codes.
#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::collections::BTreeMap;
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use fcitx5_candidate_core::axis_layout::WritingMode as AxisWritingMode;
use fcitx5_candidate_core::frame_update::{
    frame_update, FrameCaret, FrameConfig, FrameOrientation, FrameOverflow, FrameState,
    FrameUpdateOutcome, FrameWriting,
};
use fcitx5_candidate_core::pager::{PageTurn, Pager};
use fcitx5_candidate_core::presentation_server::serve_presentation;
use fcitx5_candidate_core::renderer::resolve_candidate_family;
use fcitx5_candidate_core::shadow::PanelShadow;
use fcitx5_candidate_core::window_host::{
    fcitx5_candidate_window_create, fcitx5_candidate_window_destroy,
    fcitx5_candidate_window_run_message_loop, Fcitx5CandidateWindowCreateInput,
};
use fcitx5_candidate_core::{
    content_locale_or_default, content_locale_valid, default_dwrite_locale,
    fcitx5_candidate_selection_intent, parse_candidate_command_line, resolve_paint_colors,
    resolve_secondary_colors, selection_intent_valid, CandidateClickGuardState,
    CandidateFocusWatchState, CandidateModel, CandidatePointerState, CandidatePresentationState,
    CandidateScrollState, CandidateVisualArena, Fcitx5CandidateConfigColor,
    Fcitx5CandidateRenderThemeInput, Fcitx5CandidateResolvedColors, Fcitx5CandidateSelectionIntent,
    Fcitx5CandidateVisualBuildOutput, Rect as FRect, Size as FSize,
};
use fcitx5_candidate_core::{
    present_frame, render_frame_to_dc, CandidateRenderData, FramePaint, RenderGeometry,
};
use fcitx5_config_core::{
    CandidateOrientation, ConfigCore, FileStore, OverflowBehavior, VisualSnapshotRequest,
    WritingMode,
};
use fcitx5_protocol_core::{CandidateRecord, CaretRect, KeyResponse, Status};
use fcitx5_windows_common_core::CandidateSelectClient;
use fcitx5_windows_common_core::{
    current_runtime_generation_for_current_process, local_data_directory,
    release_local_object_prefix, system_uses_dark_appearance, CurrentUserRuntimeIdentity,
};

// ---------------------------------------------------------------------------
// Win32 FFI (narrow adapters only)
// ---------------------------------------------------------------------------
mod ffi {
    use std::ffi::c_void;

    pub type Hwnd = *mut c_void;
    pub type Hmonitor = *mut c_void;

    pub const WM_CLOSE: u32 = 0x0010;
    pub const WM_TIMER: u32 = 0x0113;
    pub const WM_SETTINGCHANGE: u32 = 0x001A;
    pub const WM_SYSCOLORCHANGE: u32 = 0x0015;
    pub const WM_THEMECHANGED: u32 = 0x031A;
    pub const WM_PRINT: u32 = 0x0317;
    pub const WM_PRINTCLIENT: u32 = 0x0318;
    pub const WM_LBUTTONDOWN: u32 = 0x0201;
    pub const WM_LBUTTONUP: u32 = 0x0202;
    pub const WM_MOUSEMOVE: u32 = 0x0200;
    pub const WM_MOUSEWHEEL: u32 = 0x020A;
    pub const WM_MOUSELEAVE: u32 = 0x02A3;
    pub const TME_LEAVE: u32 = 0x0000_0002;
    pub const WM_CANCELMODE: u32 = 0x001F;
    pub const WM_CAPTURECHANGED: u32 = 0x0215;
    pub const WM_KEYDOWN: u32 = 0x0100;
    pub const WM_NCDESTROY: u32 = 0x0082;
    pub const WM_APP: u32 = 0x8000;
    pub const SW_HIDE: i32 = 0;
    pub const SWP_NOACTIVATE: u32 = 0x0010;
    pub const SWP_SHOWWINDOW: u32 = 0x0040;
    pub const HWND_TOPMOST: isize = -1;
    pub const SPI_GETHIGHCONTRAST: u32 = 0x0042;
    pub const HCF_HIGHCONTRASTON: u32 = 1;
    pub const MONITOR_DEFAULTTONEAREST: u32 = 2;
    pub const SM_CXSCREEN: i32 = 0;
    pub const MK_LBUTTON: usize = 1;
    pub const VK_PRIOR: usize = 0x21;
    pub const VK_NEXT: usize = 0x22;
    pub const SYNCHRONIZE: u32 = 0x0010_0000;
    pub const GWL_EXSTYLE: i32 = -20;
    pub const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    pub const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    pub const WS_EX_APPWINDOW: isize = 0x0004_0000;
    pub const CSTR_EQUAL: i32 = 2;
    pub const INFINITE: u32 = 0xFFFF_FFFF;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    pub struct MonitorInfo {
        pub cb_size: u32,
        pub monitor: Rect,
        pub work: Rect,
        pub flags: u32,
    }

    #[repr(C)]
    pub struct TrackMouseEventInfo {
        pub cb_size: u32,
        pub flags: u32,
        pub hwnd_track: Hwnd,
        pub hover_time: u32,
    }

    #[repr(C)]
    pub struct HighContrastW {
        pub cb_size: u32,
        pub dw_flags: u32,
        pub lpsz_default_scheme: *const u16,
    }

    extern "system" {
        pub fn ClientToScreen(window: Hwnd, point: *mut Point) -> i32;
        pub fn CloseHandle(handle: *mut c_void) -> i32;
        pub fn CompareStringOrdinal(
            first: *const u16,
            first_len: i32,
            second: *const u16,
            second_len: i32,
            ignore_case: i32,
        ) -> i32;
        pub fn GetCapture() -> Hwnd;
        pub fn GetForegroundWindow() -> Hwnd;
        pub fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        pub fn GetMonitorInfoW(monitor: Hmonitor, info: *mut MonitorInfo) -> i32;
        pub fn GetSystemMetrics(index: i32) -> i32;
        // x86 has no GetWindowLongPtrW export (it is a Win32 macro for
        // GetWindowLongW); mirror the window_host cfg split.
        #[cfg(target_pointer_width = "64")]
        pub fn GetWindowLongPtrW(window: Hwnd, index: i32) -> isize;
        #[cfg(target_pointer_width = "32")]
        pub fn GetWindowLongW(window: Hwnd, index: i32) -> i32;
        pub fn GetWindowRect(window: Hwnd, rect: *mut Rect) -> i32;
        pub fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        pub fn GetWindowThreadProcessId(window: Hwnd, process_id: *mut u32) -> u32;
        pub fn IsWindowVisible(window: Hwnd) -> i32;
        pub fn KillTimer(window: Hwnd, event: usize) -> i32;
        pub fn MonitorFromPoint(point: Point, flags: u32) -> Hmonitor;
        pub fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> *mut c_void;
        pub fn PostMessageW(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> i32;
        pub fn RegisterWindowMessageW(name: *const u16) -> u32;
        pub fn ReleaseCapture() -> i32;
        pub fn SendMessageW(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> isize;
        pub fn SetCapture(window: Hwnd) -> Hwnd;
        pub fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
        pub fn SetProcessDPIAware() -> i32;
        pub fn SetTimer(
            window: Hwnd,
            event: usize,
            milliseconds: u32,
            callback: *mut c_void,
        ) -> usize;
        pub fn SetWindowPos(
            window: Hwnd,
            after: isize,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
        pub fn ShowWindow(window: Hwnd, command: i32) -> i32;
        pub fn TrackMouseEvent(track: *mut TrackMouseEventInfo) -> i32;
        pub fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, init: u32) -> i32;
        pub fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    }
}

use ffi::*;

const K_SNAPSHOT_MESSAGE: u32 = WM_APP + 1;
const K_FOCUS_WATCH_TIMER: usize = 1;
const K_CLICK_GUARD_TIMER: usize = 2;
const K_FOCUS_WATCH_INTERVAL_MS: u32 = 100;
const K_CLICK_GUARD_INTERVAL_MS: u32 = 750;

const VISUAL_CONFIG_CHANGED_NAME: &str = "Fcitx5WindowsNext.VisualConfigChanged.v1";
const CANDIDATE_DISMISS_NAME: &str = "Fcitx5WindowsNext.CandidateDismiss.v1";

fn candidate_dismiss_message() -> u32 {
    registered_message(CANDIDATE_DISMISS_NAME)
}

fn registered_message(name: &str) -> u32 {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: name is a NUL-terminated UTF-16 buffer.
    unsafe { RegisterWindowMessageW(wide.as_ptr()) }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn os_to_wide(value: &OsStr) -> Option<Vec<u16>> {
    let units: Vec<u16> = value.encode_wide().collect();
    if units.is_empty() || units.contains(&0) {
        return None;
    }
    Some(units)
}

fn strip_nul(units: &[u16]) -> &[u16] {
    let mut end = units.len();
    while end > 0 && units[end - 1] == 0 {
        end -= 1;
    }
    &units[..end]
}

fn wide_eq_ordinal(a: &[u16], b: &[u16]) -> bool {
    let a = strip_nul(a);
    let b = strip_nul(b);
    if a.is_empty() && b.is_empty() {
        return true;
    }
    if a.is_empty() || b.is_empty() {
        return false;
    }
    // SAFETY: both slices are valid UTF-16 code-unit buffers.
    unsafe {
        CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1)
            == CSTR_EQUAL
    }
}

/// Corner radius in device pixels. The frame, paddings and window size are
/// all device pixels, so an unscaled DIP radius shrinks against them on a
/// high-DPI display: the panel corners look square and the nested selection
/// radius (window radius minus the scaled inset) drops to zero.
fn device_corner_radius(radius_dip: f32, scale: f32) -> f32 {
    (radius_dip * scale).max(0.0)
}

fn system_high_contrast() -> bool {
    let mut contrast = HighContrastW {
        cb_size: std::mem::size_of::<HighContrastW>() as u32,
        dw_flags: 0,
        lpsz_default_scheme: ptr::null(),
    };
    // SAFETY: contrast is a valid writable HIGHCONTRASTW sized correctly.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cb_size,
            (&mut contrast as *mut HighContrastW).cast(),
            0,
        );
    }
    (contrast.dw_flags & HCF_HIGHCONTRASTON) != 0
}

fn enable_dpi_awareness() {
    const SET_PROCESS_DPI_AWARENESS_CONTEXT: &[u8] = b"SetProcessDpiAwarenessContext\0";
    const USER32: &[u16] = &[
        'u' as u16, 's' as u16, 'e' as u16, 'r' as u16, '3' as u16, '2' as u16, '.' as u16,
        'd' as u16, 'l' as u16, 'l' as u16, 0,
    ];
    // SAFETY: NUL-terminated module and procedure names.
    unsafe {
        let user32 = GetModuleHandleW(USER32.as_ptr());
        if !user32.is_null() {
            let set_context = GetProcAddress(user32, SET_PROCESS_DPI_AWARENESS_CONTEXT.as_ptr());
            if !set_context.is_null() {
                type SetContext = unsafe extern "system" fn(*mut c_void) -> i32;
                let set_context: SetContext = std::mem::transmute(set_context);
                if set_context((-4_isize) as *mut c_void) != 0 {
                    return;
                }
            }
        }
        let _ = SetProcessDPIAware();
    }
}

// ---------------------------------------------------------------------------
// Window message dispatch (semantic layer; structural WndProc is window_host)
// ---------------------------------------------------------------------------
fn host_message_callback(
    owner: *mut c_void,
    window: *mut c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if owner.is_null() {
        return def_window_proc(window, message, wparam, lparam);
    }
    // SAFETY: the host Box lives for the whole message loop (created before
    // the window, dropped after run_message_loop returns) and the window is
    // only driven from the UI thread that owns it.
    let host = unsafe { &mut *(owner as *mut Host) };
    match message {
        WM_PRINT | WM_PRINTCLIENT => {
            host.paint_to_device_context(wparam as *mut c_void);
            0
        }
        K_SNAPSHOT_MESSAGE => {
            // SAFETY: the presentation server thread transferred ownership of
            // this boxed KeyResponse through the posted message.
            let response = unsafe { Box::from_raw(lparam as *mut KeyResponse) };
            host.update(&response);
            0
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            reload_visual_config(host);
            0
        }
        m if m == registered_message(VISUAL_CONFIG_CHANGED_NAME) => {
            reload_visual_config(host);
            0
        }
        m if m == registered_message(CANDIDATE_DISMISS_NAME) => {
            let source_context = lparam as u64;
            let same_context = source_context == 0
                || host
                    .model
                    .semantic_snapshot()
                    .is_some_and(|current| source_context == current.identity.context_id);
            if (wparam == 0 || wparam == host.focus_target_process_id() as usize) && same_context {
                host.dismiss_presentation();
            }
            0
        }
        WM_TIMER => {
            if wparam == K_FOCUS_WATCH_TIMER {
                // SAFETY: window is the HWND dispatched by the host message thunk.
                if unsafe { IsWindowVisible(window) } == 0 {
                    // SAFETY: window is valid; the next show starts the timer again.
                    unsafe { KillTimer(window, K_FOCUS_WATCH_TIMER) };
                } else if !host.foreground_target_is_valid() {
                    host.dismiss_presentation();
                }
            } else if wparam == K_CLICK_GUARD_TIMER && host.click_guard.expire() {
                // SAFETY: window is valid.
                unsafe { KillTimer(window, K_CLICK_GUARD_TIMER) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = ((lparam as usize) & 0xFFFF) as u16 as i16 as f32;
            let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32;
            let pressed = host.hit_test_client(x, y);
            host.pointer.press(pressed);
            if pressed.is_some() {
                // SAFETY: window is valid.
                unsafe { SetCapture(window) };
            }
            0
        }
        WM_LBUTTONUP => {
            let x = ((lparam as usize) & 0xFFFF) as u16 as i16 as f32;
            let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32;
            let released = host.hit_test_client(x, y);
            let selected = host.pointer.release(released);
            // SAFETY: window is valid.
            unsafe {
                if GetCapture() == window {
                    ReleaseCapture();
                }
            }
            if let Some(index) = selected {
                let _ = host.dispatch_candidate(index);
            }
            0
        }
        WM_CANCELMODE | WM_CAPTURECHANGED => {
            host.pointer.clear();
            0
        }
        WM_MOUSEMOVE => {
            let x = ((lparam as usize) & 0xFFFF) as u16 as i16 as f32;
            let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32;
            if !host.tracking_mouse_leave {
                let mut track = TrackMouseEventInfo {
                    cb_size: std::mem::size_of::<TrackMouseEventInfo>() as u32,
                    flags: TME_LEAVE,
                    hwnd_track: window,
                    hover_time: 0,
                };
                // SAFETY: track is a valid TRACKMOUSEEVENT for this window.
                host.tracking_mouse_leave = unsafe { TrackMouseEvent(&mut track) } != 0;
            }
            host.set_hovered(host.hit_test_client(x, y));
            0
        }
        WM_MOUSELEAVE => {
            host.tracking_mouse_leave = false;
            host.set_hovered(None);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam as isize) >> 16) as i16 as i32;
            if host.visual_config.scroll_mode {
                host.scroll_viewport(delta);
                host.paint_once();
            } else {
                // SAFETY: window is valid.
                unsafe {
                    PostMessageW(
                        window,
                        WM_KEYDOWN,
                        if delta > 0 { VK_PRIOR } else { VK_NEXT },
                        0,
                    )
                };
            }
            0
        }
        WM_NCDESTROY => {
            host.window = ptr::null_mut();
            def_window_proc(window, message, wparam, lparam)
        }
        _ => def_window_proc(window, message, wparam, lparam),
    }
}

fn hit_test_candidate(rects: &[FRect], x: f32, y: f32) -> Option<usize> {
    rects
        .iter()
        .position(|rect| x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom)
}

fn reload_visual_config(host: &mut Host) {
    if let Some(config) = load_visual_config(host.safe_mode) {
        host.visual_config = config;
    }
    host.high_contrast = system_high_contrast();
    reflow_current_model(host);
}

fn reflow_current_model(host: &mut Host) {
    let Some(current) = host.model.semantic_snapshot() else {
        return;
    };
    let presentation = host.presentation.output();
    let mut response = KeyResponse::default();
    response.metadata.engine_epoch = current.identity.engine_epoch;
    response.metadata.context_id = current.identity.context_id;
    response.metadata.composition_id = current.identity.composition_id;
    response.metadata.revision = current.identity.revision;
    response.preedit_utf8 = current.preedit.clone().into_bytes();
    response.selected_candidate = current
        .selected
        .map_or(u32::MAX, |selected| selected as u32);
    response.candidate_page = current.page;
    response.candidate_page_size = presentation.page_size;
    host.candidate_page_size = presentation.page_size;
    response.candidate_total = current.total;
    response.candidate_bulk = presentation.candidate_bulk != 0;
    response.candidate_end = true;
    response.candidate_visibility = current.visibility;
    response.caret = host.caret_rect_from_last();
    response.popup_allowed = current.popup_allowed;
    response.content_locale_utf8 = host.content_locale_utf8.clone().into_bytes();
    response.candidates = current
        .candidates
        .iter()
        .map(|item| CandidateRecord {
            id: item.id,
            label_utf8: item.label.clone().into_bytes(),
            text_utf8: item.text.clone().into_bytes(),
            comment_utf8: item.comment.clone().into_bytes(),
        })
        .collect();
    host.presentation.reset();
    host.model.reset();
    host.update(&response);
}

#[inline]
fn window_long_ptr(window: *mut c_void, index: i32) -> isize {
    #[cfg(target_pointer_width = "64")]
    {
        // SAFETY: plain Win32 style query.
        unsafe { GetWindowLongPtrW(window, index) }
    }
    #[cfg(target_pointer_width = "32")]
    {
        // SAFETY: plain Win32 style query; x86 maps LONG_PTR to LONG.
        unsafe { GetWindowLongW(window, index) as isize }
    }
}

fn def_window_proc(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: plain Win32 dispatch with the caller's message parameters.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

extern "system" {
    fn DefWindowProcW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize;
}

// ---------------------------------------------------------------------------
// Window lifecycle
// ---------------------------------------------------------------------------
unsafe extern "system" fn host_message_thunk(
    owner: *mut c_void,
    window: *mut c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    // SAFETY: the thunk only forwards Win32-provided values.
    host_message_callback(owner, window, message, wparam, lparam)
}

fn create_host_window(host: &mut Host, instance: *mut c_void, visible: bool) -> bool {
    let class_name = wide(&format!("{}.Candidate", release_local_object_prefix()));
    let input = Fcitx5CandidateWindowCreateInput {
        instance,
        owner: (std::ptr::from_mut(host)).cast::<c_void>(),
        callback: Some(host_message_thunk),
        class_name: class_name.as_ptr(),
        class_name_len: class_name.len(),
        visible: u8::from(visible),
    };
    let mut window: *mut c_void = ptr::null_mut();
    // SAFETY: input references host-owned storage valid for the call.
    let ok = unsafe { fcitx5_candidate_window_create(&input, &mut window) } != 0;
    if !ok {
        return false;
    }
    host.window = window;
    // SAFETY: window is the freshly created HWND.
    unsafe {
        if visible
            && SetTimer(
                window,
                K_FOCUS_WATCH_TIMER,
                K_FOCUS_WATCH_INTERVAL_MS,
                ptr::null_mut(),
            ) == 0
        {
            return false;
        }
    }
    let styles = window_long_ptr(window, GWL_EXSTYLE);
    let wanted = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    (styles & (wanted | WS_EX_APPWINDOW)) == wanted
}

// ---------------------------------------------------------------------------
// Presentation pipe server (Rust serve loop; this thread only posts decoded
// snapshots to the UI thread)
// ---------------------------------------------------------------------------
/// The decoded response fields the UI thread consumes.
fn presentation_snapshot(response: &KeyResponse) -> KeyResponse {
    let mut out = KeyResponse::default();
    out.metadata.engine_epoch = response.metadata.engine_epoch;
    out.metadata.context_id = response.metadata.context_id;
    out.metadata.composition_id = response.metadata.composition_id;
    out.metadata.revision = response.metadata.revision;
    out.status = Status::Ok;
    out.handled = true;
    out.preedit_utf8 = response.preedit_utf8.clone();
    out.content_locale_utf8 = response.content_locale_utf8.clone();
    out.selected_candidate = response.selected_candidate;
    out.candidate_page = response.candidate_page;
    out.candidate_page_size = response.candidate_page_size;
    out.candidate_total = response.candidate_total;
    out.candidate_visibility = response.candidate_visibility;
    out.candidate_bulk = response.candidate_bulk;
    out.candidate_end = response.candidate_end;
    out.caret = response.caret;
    out.popup_allowed = response.popup_allowed;
    out.candidates = response
        .candidates
        .iter()
        .map(|record| CandidateRecord {
            id: record.id,
            label_utf8: record.label_utf8.clone(),
            text_utf8: record.text_utf8.clone(),
            comment_utf8: record.comment_utf8.clone(),
        })
        .collect();
    out
}

fn post_snapshot(window: *mut c_void, response: &KeyResponse, test_once: bool) {
    let boxed = Box::into_raw(Box::new(presentation_snapshot(response)));
    // SAFETY: window is the live host window for this serve thread.
    let posted = unsafe { PostMessageW(window, K_SNAPSHOT_MESSAGE, 0, boxed as isize) };
    if posted == 0 {
        // SAFETY: ownership returns to this thread when the post fails.
        unsafe { drop(Box::from_raw(boxed)) };
        return;
    }
    if test_once {
        // SAFETY: window is the live host window for this serve thread.
        unsafe {
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
    }
}

struct WindowHandle(*mut c_void);
// SAFETY: the raw HWND is only used for PostMessageW from background
// threads, which is thread-safe by Win32 contract.
unsafe impl Send for WindowHandle {}

fn start_serve_thread(window: *mut c_void, test_once: bool) {
    let window = WindowHandle(window);
    std::thread::spawn(move || {
        // Bind the whole wrapper so the closure captures WindowHandle (Send),
        // not the raw pointer field (Rust 2021 disjoint captures).
        let window = window;
        let Some(identity) = CurrentUserRuntimeIdentity::current() else {
            return;
        };
        let engine = identity
            .executable_path()
            .parent()
            .map(|parent| parent.join("fcitx5-engine.exe"));
        let Some(engine) = engine else {
            return;
        };
        let generation = current_runtime_generation_for_current_process();
        serve_presentation(&generation, &engine, None, test_once, |response| {
            post_snapshot(window.0, response, test_once);
        });
    });
}

// ---------------------------------------------------------------------------
// Entry
// ---------------------------------------------------------------------------
fn enable_generation(generation: &[u16]) -> bool {
    const NAME: &[u16] = &[
        'F' as u16, 'C' as u16, 'I' as u16, 'T' as u16, 'X' as u16, '5' as u16, '_' as u16,
        'R' as u16, 'E' as u16, 'L' as u16, 'E' as u16, 'A' as u16, 'S' as u16, 'E' as u16,
        '_' as u16, 'G' as u16, 'E' as u16, 'N' as u16, 'E' as u16, 'R' as u16, 'A' as u16,
        'T' as u16, 'I' as u16, 'O' as u16, 'N' as u16, 0,
    ];
    let value = strip_nul(generation);
    let mut wide_value = value.to_vec();
    wide_value.push(0);
    let current = current_runtime_generation_for_current_process();
    // SAFETY: NUL-terminated environment name and value buffers.
    let set = unsafe { SetEnvironmentVariableW(NAME.as_ptr(), wide_value.as_ptr()) != 0 };
    set && current == String::from_utf16_lossy(value)
}

fn run_candidate_selection_test(
    parsed: &fcitx5_candidate_core::Fcitx5CandidateCommandLine,
    peer: &[u16],
) -> i32 {
    let Some(identity) = CurrentUserRuntimeIdentity::current() else {
        return 66;
    };
    let generation = current_runtime_generation_for_current_process();
    let Some(pipe_name) = identity.local_endpoint_name(&generation, "engine") else {
        return 66;
    };
    let Some(pipe_units) = os_to_wide(pipe_name.as_os_str()) else {
        return 66;
    };
    let Some(client) = CandidateSelectClient::new(pipe_units, strip_nul(peer).to_vec()) else {
        return 67;
    };
    let mut client = client;
    let selected = client.select(
        parsed.target_process_id,
        parsed.engine_epoch,
        parsed.context_id,
        parsed.composition_id,
        parsed.revision,
        parsed.candidate_id,
    );
    if selected {
        0
    } else {
        67
    }
}

fn post_exe_command_line() -> Vec<u16> {
    // Rust cannot access the raw command line portably; rebuild the post-exe
    // arguments from `env::args_os`, quoting each token the way Win32
    // CommandLineToArgvW expects.
    let mut out: Vec<u16> = Vec::new();
    for (index, argument) in std::env::args_os().enumerate() {
        if index == 0 {
            continue;
        }
        if !out.is_empty() {
            out.push(' ' as u16);
        }
        let units: Vec<u16> = argument.encode_wide().collect();
        if units.contains(&(' ' as u16)) {
            out.push('"' as u16);
            out.extend(units);
            out.push('"' as u16);
        } else {
            out.extend(units);
        }
    }
    out
}

/// Family name inside the bundled emoji font (`share/fonts/Twemoji.Mozilla.ttf`).
const BUNDLED_EMOJI_FAMILY: &str = "Twemoji Mozilla";

/// Older Windows has emoji its own emoji font lacks (Windows 10 stops at
/// Emoji 12, so candidates such as 🫴 drew as boxes). The package carries a
/// color emoji font for those; it is loaded only once such an emoji shows up.
fn register_bundled_emoji_font() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(root) = exe.parent().and_then(std::path::Path::parent) else {
        return;
    };
    let font = root.join("share").join("fonts").join("Twemoji.Mozilla.ttf");
    if let Some(path) = font.to_str().filter(|_| font.is_file()) {
        windui::text::register_emoji_fallback_font(path, BUNDLED_EMOJI_FAMILY);
    }
}

fn main() -> std::process::ExitCode {
    enable_dpi_awareness();
    let arguments = post_exe_command_line();
    let (parsed, generation, candidate_peer) = parse_candidate_command_line(&arguments);
    if parsed.status == 0 {
        return std::process::ExitCode::from(1_u8);
    }
    if !generation.is_empty() && !enable_generation(&generation) {
        return std::process::ExitCode::from(1_u8);
    }
    if parsed.candidate_select_mode != 0 {
        if parsed.candidate_select_mode != 1 {
            return std::process::ExitCode::from(parsed.candidate_select_mode);
        }
        return std::process::ExitCode::from(
            run_candidate_selection_test(&parsed, &candidate_peer) as u8,
        );
    }
    register_bundled_emoji_font();
    let interaction_self_test = parsed.interaction_self_test != 0;
    let candidate_ux_self_test = parsed.candidate_ux_self_test != 0;
    let interaction_mode = parsed.demo != 0 || interaction_self_test || candidate_ux_self_test;
    let Some(mut host) = Host::new(parsed.safe_mode != 0, interaction_mode) else {
        return std::process::ExitCode::from(1_u8);
    };
    let instance = std::ptr::null_mut();
    if !create_host_window(&mut host, instance, parsed.demo != 0) || !host.paint_once() {
        return std::process::ExitCode::from(1_u8);
    }
    if parsed.demo != 0 {
        synthetic_preview(&mut host, parsed.scroll_demo != 0);
    }
    if interaction_self_test {
        return std::process::ExitCode::from(if run_interaction_self_test(&mut host) {
            0_u8
        } else {
            2_u8
        });
    }
    if parsed.uiless_presentation_self_test != 0 {
        return std::process::ExitCode::from(if run_uiless_presentation_self_test(&mut host) {
            0_u8
        } else {
            2_u8
        });
    }
    if parsed.scroll_expansion_self_test != 0 {
        return std::process::ExitCode::from(if run_scroll_expansion_self_test(&mut host) {
            0_u8
        } else {
            2_u8
        });
    }
    if parsed.locale_self_test != 0 {
        return std::process::ExitCode::from(if run_locale_self_test(&mut host) {
            0_u8
        } else {
            2_u8
        });
    }
    if candidate_ux_self_test {
        return std::process::ExitCode::from(if run_candidate_ux_self_test(&mut host) {
            0_u8
        } else {
            2_u8
        });
    }
    if parsed.reload_test != 0 {
        synthetic_preview(&mut host, false);
        // SAFETY: window is a valid HWND.
        unsafe {
            SendMessageW(
                host.window,
                registered_message(VISUAL_CONFIG_CHANGED_NAME),
                0,
                0,
            );
        }
        if !host.paint_once() {
            return std::process::ExitCode::from(1_u8);
        }
    }
    if parsed.self_test != 0 {
        return std::process::ExitCode::from(0_u8);
    }
    if parsed.has_parent_id != 0 {
        // SAFETY: plain Win32 process-handle open.
        let parent = unsafe { OpenProcess(SYNCHRONIZE, 0, parsed.parent_id) };
        if !parent.is_null() {
            let parent = WindowHandle(parent);
            let window = WindowHandle(host.window);
            std::thread::spawn(move || {
                let parent = parent;
                let window = window;
                // SAFETY: parent remains owned by this thread until exit.
                unsafe {
                    WaitForSingleObject(parent.0, INFINITE);
                    CloseHandle(parent.0);
                    PostMessageW(window.0, WM_CLOSE, 0, 0);
                }
            });
        }
    }
    start_serve_thread(host.window, parsed.test_once != 0);
    let exit = fcitx5_candidate_window_run_message_loop();
    if !host.window.is_null() {
        // SAFETY: the HWND came from fcitx5_candidate_window_create on this thread.
        unsafe { fcitx5_candidate_window_destroy(host.window) };
    }
    std::process::ExitCode::from((exit & 0xFF) as u8)
}

#[path = "fcitx5_ui/visual_config.rs"]
mod visual_config;
use visual_config::*;
#[path = "fcitx5_ui/frame_times.rs"]
mod frame_times;
use frame_times::FrameTimes;
#[path = "fcitx5_ui/self_tests.rs"]
mod self_tests;
use self_tests::*;

#[path = "fcitx5_ui/host.rs"]
mod host;
use host::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_rows_span_the_window_and_other_layouts_keep_their_rects() {
        let rect = |left: f32, right: f32, top: f32| FRect {
            left,
            top,
            right,
            bottom: top + 20.0,
        };
        let mut list = vec![rect(16.0, 120.0, 8.0), rect(16.0, 60.0, 30.0)];
        host::widen_list_rows(&mut list, 200.0);
        assert_eq!((list[0].right, list[1].right), (184.0, 184.0));
        assert_eq!(hit_test_candidate(&list, 150.0, 35.0), Some(1));

        let mut row = vec![rect(16.0, 60.0, 8.0), rect(70.0, 120.0, 8.0)];
        host::widen_list_rows(&mut row, 200.0);
        assert_eq!((row[0].right, row[1].right), (60.0, 120.0));
    }

    #[test]
    fn corner_radius_scales_with_the_paddings() {
        // Default geometry: radius 12 and a selection that stops 4 DIP from the window edge.
        // At every DPI the selection keeps the same nested radius in DIP as at 100%.
        for scale in [1.0_f32, 1.25, 1.5, 2.0, 2.5, 3.0] {
            let radius = device_corner_radius(12.0, scale);
            let inset = 4.0 * scale;
            assert_eq!(radius, 12.0 * scale);
            assert!(radius - inset >= 8.0 * scale - 1e-3, "scale {scale}");
        }
        assert_eq!(device_corner_radius(-1.0, 2.0), 0.0);
    }

    #[test]
    fn selected_fallbacks_never_collide_with_selected_background() {
        let colors = PaintColors::from_map(&BTreeMap::new());
        let selected_background = colors.selected_background;
        let selected_text = colors.selected_candidate_text;
        assert_eq!(
            selected_background.a, 1.0,
            "selected_background fallback must be opaque"
        );
        let differs = (selected_background.r - selected_text.r).abs() > 0.25
            || (selected_background.g - selected_text.g).abs() > 0.25
            || (selected_background.b - selected_text.b).abs() > 0.25;
        assert!(
            differs,
            "selected text fallback must differ from selected background"
        );
    }
}
