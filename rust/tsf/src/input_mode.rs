//! Taskbar input indicator: a language bar button that shows the current
//! input method as one glyph, toggles it on a left click and offers the
//! input method's own menu (for Rime: schemas, Latin mode, options, deploy
//! and sync) and Settings on a right click.

#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{COLORREF, ERROR_SUCCESS, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    DrawTextW, GdiFlush, SelectObject, SetBkMode, SetTextColor, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_NORMAL, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::TextServices::{
    ITfLangBarItem, ITfLangBarItemButton, ITfLangBarItemButton_Impl, ITfLangBarItemSink,
    ITfLangBarItem_Impl, ITfMenu, ITfSource, ITfSource_Impl, TfLBIClick, GUID_LBI_INPUTMODE,
    TF_LANGBARITEMINFO, TF_LBI_CLK_LEFT, TF_LBI_CLK_RIGHT, TF_LBI_ICON, TF_LBI_STYLE_BTN_BUTTON,
    TF_LBI_STYLE_SHOWNINTRAY, TF_LBI_TEXT, TF_LBI_TOOLTIP,
};
use windows::Win32::UI::WindowsAndMessaging as wam;
use windows_core::{implement, w, IUnknown, Interface, Ref, Result, BOOL, BSTR, GUID, HRESULT};

use fcitx5_protocol_core::{StatusArea, StatusAreaItem, StatusAreaState, StatusTask};

use super::{
    com_guard, module_add_ref, module_release, Fcitx5TsfService_Impl, FCITX5_TEXT_SERVICE_CLSID,
};

const CONNECT_E_ADVISELIMIT: HRESULT = HRESULT(0x8004_0201_u32 as i32);
const CONNECT_E_CANNOTCONNECT: HRESULT = HRESULT(0x8004_0202_u32 as i32);
const SINK_COOKIE: u32 = 1;
const MENU_TOGGLE: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_RESTART: usize = 3;
/// Menu command of the input method's first own entry.
const MENU_STATUS_BASE: usize = 0x100;
/// Letters as typed. "A" needs no knowledge of Chinese and fits every Latin layout.
const KEYBOARD_GLYPH: &str = "A";
const CHINESE_GLYPH: &str = "中";
/// Shown while the engine cannot be reached and keys pass through untouched.
const UNAVAILABLE_GLYPH: &str = "!";

/// The launcher's start disposition for "wait before starting again".
const START_BACKOFF: u32 = 3;
/// A pause this long means the launcher gave up restarting the engine for now.
const PAUSED_RETRY_MS: u64 = 60_000;
/// Set while the launcher has stopped restarting an engine that keeps failing to start.
static ENGINE_START_PAUSED: AtomicBool = AtomicBool::new(false);

/// Remembers whether the launcher's answer to a start demand says that it stopped
/// restarting the engine, so the tooltip can say so instead of "recovering".
pub(crate) fn note_launcher_start(disposition: u32, retry_after_milliseconds: u64) {
    ENGINE_START_PAUSED.store(
        start_paused(disposition, retry_after_milliseconds),
        Ordering::Relaxed,
    );
}

fn start_paused(disposition: u32, retry_after_milliseconds: u64) -> bool {
    disposition == START_BACKOFF && retry_after_milliseconds >= PAUSED_RETRY_MS
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// The user's display language.
pub(crate) fn user_ui_language() -> u16 {
    // SAFETY: GetUserDefaultUILanguage has no preconditions.
    unsafe { GetUserDefaultUILanguage() }
}

/// The input method the engine reports for one context.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct InputModeStatus {
    pub id: String,
    pub name: String,
    pub native_name: String,
    pub short_label: String,
    /// What the input method says it is in, such as the Rime schema name or
    /// its Latin mode.
    pub sub_mode: String,
    /// Letters reach the app as typed: a keyboard layout, or Rime's Latin
    /// (ascii) mode.
    pub latin: bool,
    /// The input method's own icon for this state, as an `.ico` path; empty
    /// when it has none and the glyph stands in.
    pub icon: String,
    /// The user turned off the hint beside the caret.
    pub hint_off: bool,
    /// The input method's switches, such as simplified or traditional.
    pub states: Vec<StatusAreaState>,
    /// Whether the input method is busy in the background.
    pub task: StatusTask,
    /// The input method's own menu entries.
    pub menu: Vec<StatusAreaItem>,
    /// The engine did not answer: keys reach the app as plain letters until
    /// it is back.
    pub unavailable: bool,
}

impl InputModeStatus {
    pub fn from_status_area(area: StatusArea) -> Self {
        Self {
            id: area.input_method_id,
            name: area.input_method_name,
            native_name: area.input_method_native_name,
            short_label: area.short_label,
            sub_mode: area.sub_mode,
            latin: area.latin,
            icon: if is_icon_path(&area.icon) {
                area.icon
            } else {
                String::new()
            },
            hint_off: area.hint_off,
            states: area.states,
            task: area.task,
            menu: area.items,
            unavailable: false,
        }
    }

    /// One glyph for a 16-pixel icon: A for keyboard layouts and Latin
    /// modes, otherwise the first character of the scheme or input method
    /// name (晨, 白, 拼, あ, 한), or two letters of a Latin name. The whole
    /// name is in the tooltip, the menu and the hint beside the caret.
    pub fn glyph(&self) -> String {
        if self.unavailable {
            return UNAVAILABLE_GLYPH.to_owned();
        }
        if self.latin || self.id.starts_with("keyboard-") {
            return KEYBOARD_GLYPH.to_owned();
        }
        // A name may open with a decoration ("🌟晨星"); as a one-colour glyph
        // that is a shape nobody can read, so the first letter decides.
        let label = self.short_label.trim();
        let label = label
            .find(char::is_alphanumeric)
            .map_or("", |start| &label[start..]);
        match label.chars().next() {
            None => CHINESE_GLYPH.to_owned(),
            Some(_) if label.is_ascii() => label.chars().take(2).collect(),
            Some(first) => first.to_string(),
        }
    }

    /// What the hint beside the caret says after a switch: A for letters,
    /// else the schema or input method name.
    pub fn hint_text(&self) -> String {
        if self.unavailable || self.latin || self.id.starts_with("keyboard-") {
            return self.glyph();
        }
        [&self.sub_mode, &self.native_name, &self.name]
            .into_iter()
            .map(|text| without_decoration(text.trim()))
            .find(|text| !text.is_empty())
            .map_or_else(|| self.glyph(), str::to_owned)
    }

    /// The status shown while the engine cannot be reached.
    pub fn engine_unavailable() -> Self {
        Self {
            unavailable: true,
            ..Self::default()
        }
    }

    pub fn tooltip(&self) -> String {
        if self.unavailable {
            let language = user_ui_language();
            let label = if ENGINE_START_PAUSED.load(Ordering::Relaxed) {
                paused_label(language)
            } else {
                recovering_label(language)
            };
            return format!("Fcitx5 · {label}");
        }
        let name = if self.native_name.is_empty() {
            &self.name
        } else {
            &self.native_name
        };
        let mode = without_decoration(self.sub_mode.trim());
        // Short: the scheme when there is one, else the input method. The
        // icon beside it already says whose indicator this is.
        // The switches are in the menu, and in the hint when one turns over;
        // listed here they made a line of signs nobody could read.
        match (name.is_empty(), mode.is_empty()) {
            (_, false) => mode.to_owned(),
            (false, true) => name.clone(),
            (true, true) => "Fcitx5".to_owned(),
        }
    }
}

/// A name without the decoration it may open with ("🌟晨星"). The tooltip and
/// the hint are drawn in one colour, where an emoji is an outline nobody can
/// read. A name of symbols only stays as it is.
fn without_decoration(name: &str) -> &str {
    name.find(char::is_alphanumeric)
        .map_or(name, |start| &name[start..])
}

/// The fixed entries of the right-click menu, in one display language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MenuLabels {
    pub toggle: &'static str,
    pub restart: &'static str,
    pub settings: &'static str,
}

/// Menu labels for the user's display language.
pub(crate) fn menu_labels(language: u16) -> MenuLabels {
    const LANG_CHINESE: u16 = 0x04;
    const LANG_JAPANESE: u16 = 0x11;
    const LANG_KOREAN: u16 = 0x12;
    let (toggle, restart, settings) = match (language & 0x3ff, language) {
        (LANG_CHINESE, 0x0404 | 0x0c04 | 0x1404) => ("切換中/英文", "重新啟動輸入法", "設定"),
        (LANG_CHINESE, _) => ("切换中/英文", "重启输入法", "设置"),
        (LANG_JAPANESE, _) => ("入力モードを切り替え", "入力方式を再起動", "設定"),
        (LANG_KOREAN, _) => ("입력 모드 전환", "입력기 다시 시작", "설정"),
        _ => ("Switch input mode", "Restart input method", "Settings"),
    };
    MenuLabels {
        toggle,
        restart,
        settings,
    }
}

/// What the tooltip says while the engine is restarting.
pub(crate) fn recovering_label(language: u16) -> &'static str {
    const LANG_CHINESE: u16 = 0x04;
    const LANG_JAPANESE: u16 = 0x11;
    const LANG_KOREAN: u16 = 0x12;
    match (language & 0x3ff, language) {
        (LANG_CHINESE, 0x0404 | 0x0c04 | 0x1404) => "輸入法正在恢復，暫時輸入英文",
        (LANG_CHINESE, _) => "输入法正在恢复，暂时输入英文",
        (LANG_JAPANESE, _) => "入力方式を復旧中です。一時的に英字を入力します",
        (LANG_KOREAN, _) => "입력기를 복구하는 중입니다. 잠시 영문으로 입력됩니다",
        _ => "Recovering; keys type plain letters for now",
    }
}

/// What the tooltip says once the launcher stopped restarting an engine that
/// keeps failing to start.
pub(crate) fn paused_label(language: u16) -> &'static str {
    const LANG_CHINESE: u16 = 0x04;
    const LANG_JAPANESE: u16 = 0x11;
    const LANG_KOREAN: u16 = 0x12;
    match (language & 0x3ff, language) {
        (LANG_CHINESE, 0x0404 | 0x0c04 | 0x1404) => {
            "輸入法引擎多次啟動失敗，已暫停自動重啟，稍後再試；暫時輸入英文"
        }
        (LANG_CHINESE, _) => "输入法引擎多次启动失败，已暂停自动重启，稍后再试；暂时输入英文",
        (LANG_JAPANESE, _) => {
            "入力エンジンの起動に繰り返し失敗したため、自動再起動を一時停止しました。一時的に英字を入力します"
        }
        (LANG_KOREAN, _) => {
            "입력 엔진이 계속 시작되지 않아 자동 재시작을 잠시 멈췄습니다. 잠시 영문으로 입력됩니다"
        }
        _ => "The engine keeps failing to start; automatic restarts are paused. Keys type plain letters for now",
    }
}

/// The largest icon file this side reads.
const MAX_ICON_BYTES: u64 = 1024 * 1024;

fn has_extension(path: &str, extension: &str) -> bool {
    path.len()
        .checked_sub(extension.len())
        .and_then(|start| path.get(start..))
        .is_some_and(|end| end.eq_ignore_ascii_case(extension))
}

/// Whether the engine's icon path is one this side will open: an absolute
/// drive path to an `.ico` or `.png` file, short enough for the classic file
/// API.
pub(crate) fn is_icon_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 7
        && bytes.len() < 260
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
        && (has_extension(path, ".ico") || has_extension(path, ".png"))
        && !path.contains("..")
}

/// Loads the input method's own icon at the taskbar's size. The caller owns
/// the icon.
pub(crate) fn load_icon_file(path: &str, size: i32) -> Option<wam::HICON> {
    if has_extension(path, ".png") {
        return load_png_icon(path, size);
    }
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: `wide` is a NUL-terminated string that outlives the call; a
    // file that is missing or not an icon yields an error.
    let handle = unsafe {
        wam::LoadImageW(
            None,
            windows_core::PCWSTR(wide.as_ptr()),
            wam::IMAGE_ICON,
            size,
            size,
            wam::LR_LOADFROMFILE,
        )
    }
    .ok()?;
    (!handle.is_invalid()).then_some(wam::HICON(handle.0))
}

/// Fcitx addons bring PNGs. Windows takes one wherever an icon file may hold
/// one, so the picture needs no decoder in the host process.
fn load_png_icon(path: &str, size: i32) -> Option<wam::HICON> {
    const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    const ICON_FORMAT: u32 = 0x0003_0000;

    if std::fs::metadata(path).ok()?.len() > MAX_ICON_BYTES {
        return None;
    }
    let picture = std::fs::read(path).ok()?;
    if !picture.starts_with(PNG_SIGNATURE) {
        return None;
    }
    // SAFETY: `picture` is an initialized buffer that Windows only reads
    // during the call; content it cannot decode yields an error.
    unsafe {
        wam::CreateIconFromResourceEx(
            &picture,
            true,
            ICON_FORMAT,
            size,
            size,
            wam::LR_DEFAULTCOLOR,
        )
    }
    .ok()
    .filter(|icon| !icon.is_invalid())
}

/// The glyph's pixel height in an icon `size` pixels wide. A character
/// leaves the margin Windows' own indicator glyphs have; two letters are
/// smaller so both fit.
pub(crate) fn glyph_height(size: i32, glyph: &str) -> i32 {
    if glyph.chars().count() > 1 {
        size * 11 / 16
    } else {
        size * 13 / 16
    }
}

/// Moves the drawn glyph to the middle of the square icon. A font centers
/// its line box, not its ink, so text drawn with `DT_VCENTER` sits a pixel
/// or two off and looks misaligned beside the system's own icons.
pub(crate) fn center_ink(pixels: &mut [u32], size: usize) {
    if size == 0 || pixels.len() != size * size {
        return;
    }
    let (mut left, mut top, mut right, mut bottom) = (size, size, 0, 0);
    for (index, pixel) in pixels.iter().enumerate() {
        if *pixel != 0 {
            let (x, y) = (index % size, index / size);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
        }
    }
    if left > right {
        return;
    }
    let shift = |low: usize, high: usize| {
        let free = size - (high - low + 1);
        (free / 2) as isize - low as isize
    };
    let (shift_x, shift_y) = (shift(left, right), shift(top, bottom));
    if shift_x == 0 && shift_y == 0 {
        return;
    }
    let source = pixels.to_vec();
    pixels.fill(0);
    for y in top..=bottom {
        for x in left..=right {
            let target = (y as isize + shift_y) as usize * size + (x as isize + shift_x) as usize;
            pixels[target] = source[y * size + x];
        }
    }
}

/// Turns white-on-black GDI coverage into the ink color with matching
/// alpha. GDI leaves the alpha byte at zero, so coverage comes from the
/// brightest channel of each pixel.
pub(crate) fn tint_coverage(pixels: &mut [u32], ink: u32) {
    for pixel in pixels {
        let coverage = (*pixel & 0xff)
            .max((*pixel >> 8) & 0xff)
            .max((*pixel >> 16) & 0xff);
        *pixel = if coverage == 0 {
            0
        } else {
            (coverage << 24) | (ink & 0x00ff_ffff)
        };
    }
}

fn taskbar_uses_light_theme() -> bool {
    let mut value = 0_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: value and size are writable locals of the declared DWORD size.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS && value != 0
}

/// A small icon's side in pixels at `dpi`: 16 at 100 %, 24 at 150 %, 32 at
/// 200 %.
pub(crate) fn small_icon_size(dpi: u32) -> i32 {
    ((16 * dpi + 48) / 96).clamp(16, 64) as i32
}

/// The size the taskbar draws the indicator at. The host application may sit
/// on a display with another scale than the taskbar's, so the taskbar's own
/// display decides; the system metric is the fallback.
fn taskbar_icon_size() -> i32 {
    // SAFETY: both calls take no pointers that outlive them; a missing
    // taskbar yields an error and a stale handle yields 0.
    let dpi = unsafe {
        wam::FindWindowW(w!("Shell_TrayWnd"), None)
            .map(|taskbar| GetDpiForWindow(taskbar))
            .unwrap_or(0)
    };
    if dpi != 0 {
        return small_icon_size(dpi);
    }
    // SAFETY: GetSystemMetrics has no preconditions.
    unsafe { wam::GetSystemMetrics(wam::SM_CXSMICON) }.clamp(16, 64)
}

fn render_icon(glyph: &str) -> Option<wam::HICON> {
    let size = taskbar_icon_size();
    let ink = if taskbar_uses_light_theme() {
        0x1f1f1f
    } else {
        0xffffff
    };
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: every GDI object created here is selected out and deleted
    // before returning; `bits` points at size*size pixels owned by `color`.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut bits: *mut c_void = null_mut();
        let Ok(color) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            return None;
        };
        let previous_bitmap = SelectObject(dc, color.into());
        let font = CreateFontW(
            -glyph_height(size, glyph),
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
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00ff_ffff));
        let mut text: Vec<u16> = glyph.encode_utf16().collect();
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: size,
            bottom: size,
        };
        DrawTextW(
            dc,
            &mut text,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        let _ = GdiFlush();
        if !bits.is_null() {
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (size * size) as usize);
            center_ink(pixels, size as usize);
            tint_coverage(pixels, ink);
        }
        SelectObject(dc, previous_font);
        SelectObject(dc, previous_bitmap);
        let _ = DeleteObject(font.into());
        let mask_row_bytes = ((size + 15) / 16 * 2) as usize;
        let mask_bits = vec![0_u8; mask_row_bytes * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr().cast()));
        let icon = wam::CreateIconIndirect(&wam::ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        })
        .ok();
        let _ = DeleteObject(mask.into());
        let _ = DeleteObject(color.into());
        let _ = DeleteDC(dc);
        icon
    }
}

/// Shows the right-click menu and returns the chosen command, or 0.
fn track_menu(point: POINT, entries: &[StatusAreaItem]) -> usize {
    // SAFETY: GetUserDefaultUILanguage has no preconditions.
    let labels = menu_labels(unsafe { GetUserDefaultUILanguage() });
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let toggle = wide(labels.toggle);
    let restart = wide(labels.restart);
    let settings = wide(labels.settings);
    let entry_labels: Vec<Vec<u16>> = entries.iter().map(|entry| wide(&entry.text)).collect();
    // SAFETY: the owner window and menu are created, used and destroyed on
    // this thread; the label buffers outlive the menu.
    unsafe {
        let Ok(owner) = wam::CreateWindowExW(
            wam::WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            wam::WS_POPUP,
            point.x,
            point.y,
            0,
            0,
            None,
            None,
            None,
            None,
        ) else {
            return 0;
        };
        let mut command = 0;
        if let Ok(menu) = wam::CreatePopupMenu() {
            for (index, (entry, label)) in entries.iter().zip(&entry_labels).enumerate() {
                if entry.separator {
                    let _ =
                        wam::AppendMenuW(menu, wam::MF_SEPARATOR, 0, windows_core::PCWSTR::null());
                    continue;
                }
                let flags = if entry.checked {
                    wam::MF_STRING | wam::MF_CHECKED
                } else {
                    wam::MF_STRING
                };
                let _ = wam::AppendMenuW(
                    menu,
                    flags,
                    MENU_STATUS_BASE + index,
                    windows_core::PCWSTR(label.as_ptr()),
                );
            }
            if !entries.is_empty() {
                let _ = wam::AppendMenuW(menu, wam::MF_SEPARATOR, 0, windows_core::PCWSTR::null());
            }
            let _ = wam::AppendMenuW(
                menu,
                wam::MF_STRING,
                MENU_TOGGLE,
                windows_core::PCWSTR(toggle.as_ptr()),
            );
            let _ = wam::AppendMenuW(menu, wam::MF_SEPARATOR, 0, windows_core::PCWSTR::null());
            let _ = wam::AppendMenuW(
                menu,
                wam::MF_STRING,
                MENU_RESTART,
                windows_core::PCWSTR(restart.as_ptr()),
            );
            let _ = wam::AppendMenuW(
                menu,
                wam::MF_STRING,
                MENU_SETTINGS,
                windows_core::PCWSTR(settings.as_ptr()),
            );
            // A popup owned by a background window would not close when the
            // user clicks elsewhere.
            let _ = wam::SetForegroundWindow(owner);
            command = wam::TrackPopupMenuEx(
                menu,
                (wam::TPM_RETURNCMD
                    | wam::TPM_NONOTIFY
                    | wam::TPM_RIGHTBUTTON
                    | wam::TPM_BOTTOMALIGN
                    | wam::TPM_LEFTALIGN)
                    .0,
                point.x,
                point.y,
                owner,
                None,
            )
            .0 as usize;
            let _ = wam::DestroyMenu(menu);
        }
        let _ = wam::DestroyWindow(owner);
        command
    }
}

/// The status area entry a menu command stands for.
fn status_action_for(command: usize, entries: &[StatusAreaItem]) -> Option<&StatusAreaItem> {
    entries
        .get(command.checked_sub(MENU_STATUS_BASE)?)
        .filter(|entry| !entry.separator && entry.id != 0)
}

#[implement(ITfLangBarItemButton, ITfLangBarItem, ITfSource)]
pub(crate) struct Fcitx5InputModeItem {
    service: Cell<*const Fcitx5TsfService_Impl>,
    sink: RefCell<Option<ITfLangBarItemSink>>,
    status: RefCell<Option<InputModeStatus>>,
}

impl Fcitx5InputModeItem {
    pub fn new(service: *const Fcitx5TsfService_Impl) -> Self {
        // TSF may hold the item after the service is gone, so the DLL must
        // stay loaded while it can still be called.
        module_add_ref();
        Self {
            service: Cell::new(service),
            sink: RefCell::new(None),
            status: RefCell::new(None),
        }
    }

    /// Called on Deactivate. TSF may keep the item alive a little longer,
    /// so later clicks must not reach the released service.
    pub fn detach(&self) {
        self.service.set(std::ptr::null());
        self.sink.borrow_mut().take();
    }

    /// Shows `status` and returns what was shown before.
    pub fn set_status(&self, status: InputModeStatus) -> Option<InputModeStatus> {
        if self.status.borrow().as_ref() == Some(&status) {
            return Some(status);
        }
        let previous = self.status.borrow_mut().replace(status);
        self.notify_update();
        previous
    }

    /// One part of the status shown now.
    pub fn status_field<T>(&self, field: impl FnOnce(&InputModeStatus) -> T) -> Option<T> {
        self.status.borrow().as_ref().map(field)
    }

    fn notify_update(&self) {
        let sink = self.sink.borrow().clone();
        if let Some(sink) = sink {
            // SAFETY: the sink was advised by TSF on this thread.
            let _ = unsafe { sink.OnUpdate(TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP) };
        }
    }

    fn with_service_result<T: Default>(
        &self,
        operation: impl FnOnce(&Fcitx5TsfService_Impl) -> T,
    ) -> T {
        let mut result = T::default();
        self.with_service(|service| result = operation(service));
        result
    }

    /// The icon file to show, when the input method has one for its state.
    fn icon_file(&self) -> Option<String> {
        self.status
            .borrow()
            .as_ref()
            .filter(|status| !status.unavailable && !status.icon.is_empty())
            .map(|status| status.icon.clone())
    }

    fn glyph(&self) -> String {
        self.status
            .borrow()
            .as_ref()
            .map(InputModeStatus::glyph)
            .unwrap_or_else(|| CHINESE_GLYPH.to_owned())
    }

    fn with_service(&self, operation: impl FnOnce(&Fcitx5TsfService_Impl)) {
        let service = self.service.get();
        if !service.is_null() {
            // SAFETY: the pointer is cleared by `detach` before the service
            // is released, and TSF calls the item on the service's thread.
            operation(unsafe { &*service });
        }
    }
}

impl Drop for Fcitx5InputModeItem {
    fn drop(&mut self) {
        module_release();
    }
}

impl ITfLangBarItem_Impl for Fcitx5InputModeItem_Impl {
    fn GetInfo(&self, info: *mut TF_LANGBARITEMINFO) -> Result<()> {
        if info.is_null() {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let mut description = [0_u16; 32];
        for (slot, unit) in description.iter_mut().zip("Fcitx5".encode_utf16()) {
            *slot = unit;
        }
        // SAFETY: TSF passes a writable TF_LANGBARITEMINFO.
        unsafe {
            *info = TF_LANGBARITEMINFO {
                clsidService: FCITX5_TEXT_SERVICE_CLSID,
                guidItem: GUID_LBI_INPUTMODE,
                dwStyle: TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY,
                ulSort: 0,
                szDescription: description,
            };
        }
        Ok(())
    }

    fn GetStatus(&self) -> Result<u32> {
        Ok(0)
    }

    fn Show(&self, _show: BOOL) -> Result<()> {
        Ok(())
    }

    fn GetTooltipString(&self) -> Result<BSTR> {
        let tooltip = self
            .status
            .borrow()
            .as_ref()
            .map(InputModeStatus::tooltip)
            .unwrap_or_else(|| "Fcitx5".to_owned());
        Ok(BSTR::from(tooltip))
    }
}

impl ITfLangBarItemButton_Impl for Fcitx5InputModeItem_Impl {
    fn OnClick(&self, click: TfLBIClick, point: &POINT, _area: *const RECT) -> Result<()> {
        com_guard(Ok(()), || {
            if click == TF_LBI_CLK_LEFT {
                self.with_service(|service| service.toggle_input_mode());
            } else if click == TF_LBI_CLK_RIGHT {
                let entries = self.with_service_result(|service| service.status_menu());
                match track_menu(*point, &entries) {
                    MENU_TOGGLE => self.with_service(|service| service.toggle_input_mode()),
                    MENU_SETTINGS => self.with_service(|service| service.open_settings()),
                    MENU_RESTART => self.with_service(|service| service.restart_engine()),
                    command => {
                        if let Some(entry) = status_action_for(command, &entries) {
                            self.with_service(|service| {
                                service.activate_status_action(entry.id, &entry.text, entry.task);
                            });
                        }
                    }
                }
            }
            Ok(())
        })
    }

    fn InitMenu(&self, _menu: Ref<ITfMenu>) -> Result<()> {
        Ok(())
    }

    fn OnMenuSelect(&self, _id: u32) -> Result<()> {
        Ok(())
    }

    fn GetIcon(&self) -> Result<wam::HICON> {
        // The caller owns and destroys the returned icon.
        com_guard(Ok(wam::HICON::default()), || {
            let own = self
                .icon_file()
                .and_then(|path| load_icon_file(&path, taskbar_icon_size()));
            Ok(own
                .or_else(|| render_icon(&self.glyph()))
                .unwrap_or_default())
        })
    }

    fn GetText(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.glyph()))
    }
}

impl ITfSource_Impl for Fcitx5InputModeItem_Impl {
    fn AdviseSink(&self, iid: *const GUID, sink: Ref<IUnknown>) -> Result<u32> {
        // SAFETY: TSF passes a valid IID pointer when it is non-null.
        if iid.is_null() || unsafe { *iid } != ITfLangBarItemSink::IID {
            return Err(CONNECT_E_CANNOTCONNECT.into());
        }
        if self.sink.borrow().is_some() {
            return Err(CONNECT_E_ADVISELIMIT.into());
        }
        let sink: ITfLangBarItemSink = sink.ok()?.cast()?;
        *self.sink.borrow_mut() = Some(sink);
        Ok(SINK_COOKIE)
    }

    fn UnadviseSink(&self, cookie: u32) -> Result<()> {
        if cookie != SINK_COOKIE || self.sink.borrow_mut().take().is_none() {
            return Err(CONNECT_E_CANNOTCONNECT.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(id: &str, short_label: &str) -> InputModeStatus {
        InputModeStatus {
            id: id.to_owned(),
            short_label: short_label.to_owned(),
            ..InputModeStatus::default()
        }
    }

    #[test]
    fn glyph_is_a_for_keyboards_and_the_first_character_of_a_name() {
        assert_eq!(status("keyboard-us", "en").glyph(), "A");
        assert_eq!(status("pinyin", "拼").glyph(), "拼");
        assert_eq!(status("rime", "中州韻").glyph(), "中");
        assert_eq!(status("rime", "白").glyph(), "白");
        assert_eq!(status("mozc", "あ").glyph(), "あ");
        assert_eq!(status("hangul", "한").glyph(), "한");
        assert_eq!(status("hangul", "ko").glyph(), "ko");
        assert_eq!(status("", "").glyph(), "中");
        assert_eq!(status("rime", "🌟晨").glyph(), "晨");
        assert_eq!(status("rime", "🌟").glyph(), "中");
    }

    #[test]
    fn a_png_from_an_addon_becomes_an_icon_and_other_content_does_not() {
        let directory = std::env::temp_dir().join(format!("fcitx5-png-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("directory");
        let picture = directory.join("addon.png");
        std::fs::write(
            &picture,
            include_bytes!("../../../tests/fixtures/status-icon/addon.png"),
        )
        .expect("picture");
        let icon = load_icon_file(picture.to_str().expect("path"), 16).expect("icon");
        // SAFETY: `icon` was created above and is not used afterwards.
        unsafe { wam::DestroyIcon(icon) }.expect("destroy");
        std::fs::write(&picture, b"not a picture").expect("text");
        assert!(load_icon_file(picture.to_str().expect("path"), 16).is_none());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn only_absolute_icon_paths_are_opened() {
        assert!(is_icon_path("C:\\Users\\me\\Rime\\icons\\zh.ico"));
        assert!(is_icon_path("d:/rime/zh.ICO"));
        assert!(!is_icon_path("icons\\zh.ico"));
        assert!(!is_icon_path("\\\\server\\share\\zh.ico"));
        assert!(!is_icon_path("C:\\Users\\me\\..\\zh.ico"));
        assert!(is_icon_path("C:\\Users\\me\\zh.png"));
        assert!(!is_icon_path("C:\\Users\\me\\zh.svg"));
        assert!(!is_icon_path(""));
        let area = StatusArea::parse("im\trime\tRime\t中州韻\t白\nicon\tzh.ico\n");
        assert!(InputModeStatus::from_status_area(area).icon.is_empty());
    }

    #[test]
    fn the_glyph_is_centered_on_its_ink() {
        // A 2x1 mark in the top-left corner of a 4x4 icon.
        let mut pixels = [0_u32; 16];
        pixels[0] = 1;
        pixels[1] = 2;
        center_ink(&mut pixels, 4);
        let mut expected = [0_u32; 16];
        expected[5] = 1;
        expected[6] = 2;
        assert_eq!(pixels, expected);
        let mut empty = [0_u32; 16];
        center_ink(&mut empty, 4);
        assert_eq!(empty, [0_u32; 16]);
        assert_eq!(small_icon_size(96), 16);
        assert_eq!(small_icon_size(120), 20);
        assert_eq!(small_icon_size(144), 24);
        assert_eq!(small_icon_size(192), 32);
        assert_eq!(glyph_height(16, "中"), 13);
        assert_eq!(glyph_height(16, "ko"), 11);
    }

    #[test]
    fn tooltip_prefers_the_native_name() {
        let mut mode = status("pinyin", "拼");
        mode.name = "Pinyin".to_owned();
        assert_eq!(mode.tooltip(), "Pinyin");
        mode.native_name = "拼音".to_owned();
        assert_eq!(mode.tooltip(), "拼音");
        assert_eq!(InputModeStatus::default().tooltip(), "Fcitx5");
    }

    #[test]
    fn rime_shows_its_schema_and_latin_mode() {
        let mut rime = status("rime", "白");
        rime.native_name = "中州韻".to_owned();
        rime.sub_mode = "白霜拼音".to_owned();
        assert_eq!(rime.glyph(), "白");
        assert_eq!(rime.hint_text(), "白霜拼音");
        assert_eq!(rime.tooltip(), "白霜拼音");
        rime.latin = true;
        rime.sub_mode = "西文模式".to_owned();
        assert_eq!(rime.glyph(), "A");
        assert_eq!(rime.hint_text(), "A");
        assert_eq!(rime.tooltip(), "西文模式");
        rime.latin = false;
        rime.sub_mode = "🌟晨星".to_owned();
        assert_eq!(rime.tooltip(), "晨星");
        assert_eq!(rime.hint_text(), "晨星");
        let mut pinyin = status("pinyin", "拼");
        pinyin.native_name = "拼音".to_owned();
        assert_eq!(pinyin.hint_text(), "拼音");
        assert_eq!(status("keyboard-us", "en").hint_text(), "A");
    }

    #[test]
    fn status_area_becomes_the_indicator_status() {
        let area = StatusArea::parse(
            "im\trime\tRime\t中州韻\t白\nmode\t白霜拼音\t0\nitem\t7\t2\t白霜拼音\nitem\t0\t1\t\nitem\t9\t0\t重新部署\n",
        );
        let status = InputModeStatus::from_status_area(area);
        assert_eq!(status.id, "rime");
        assert_eq!(status.sub_mode, "白霜拼音");
        assert_eq!(status.menu.len(), 3);
        assert!(status.menu[0].checked);
        let action = |command| status_action_for(command, &status.menu).map(|entry| entry.id);
        assert_eq!(action(MENU_STATUS_BASE), Some(7));
        assert_eq!(action(MENU_STATUS_BASE + 1), None);
        assert_eq!(action(MENU_STATUS_BASE + 2), Some(9));
        assert_eq!(action(MENU_STATUS_BASE + 3), None);
        assert_eq!(action(MENU_SETTINGS), None);
    }

    #[test]
    fn only_a_long_launcher_pause_counts_as_paused() {
        assert!(!start_paused(START_BACKOFF, 250));
        assert!(!start_paused(START_BACKOFF, 16_000));
        assert!(start_paused(START_BACKOFF, 30 * 60 * 1000));
        assert!(!start_paused(0, 30 * 60 * 1000));
        assert!(paused_label(0x0804).contains("暂停"));
        assert!(paused_label(0x0404).contains("暫停"));
    }

    #[test]
    fn an_unavailable_engine_shows_a_warning() {
        let status = InputModeStatus::engine_unavailable();
        assert_eq!(status.glyph(), "!");
        assert_eq!(recovering_label(0x0804), "输入法正在恢复，暂时输入英文");
        assert!(recovering_label(0x0409).starts_with("Recovering"));
    }

    #[test]
    fn menu_follows_the_display_language() {
        assert_eq!(menu_labels(0x0804).settings, "设置");
        assert_eq!(menu_labels(0x0404).settings, "設定");
        assert_eq!(menu_labels(0x0411).settings, "設定");
        assert_eq!(menu_labels(0x0412).settings, "설정");
        assert_eq!(menu_labels(0x0409).settings, "Settings");
        assert_eq!(menu_labels(0x0804).restart, "重启输入法");
        assert_eq!(menu_labels(0x0c04).restart, "重新啟動輸入法");
        assert_eq!(menu_labels(0x0409).restart, "Restart input method");
    }

    #[test]
    fn fixed_menu_commands_are_not_status_actions() {
        let entries = [StatusAreaItem {
            id: 7,
            text: "Deploy".to_owned(),
            ..StatusAreaItem::default()
        }];
        for command in [MENU_TOGGLE, MENU_SETTINGS, MENU_RESTART] {
            assert!(command < MENU_STATUS_BASE);
            assert!(status_action_for(command, &entries).is_none());
        }
    }

    #[test]
    fn coverage_becomes_alpha_over_the_ink_color() {
        let mut pixels = [0x0000_0000, 0x00ff_ffff, 0x0040_8020];
        tint_coverage(&mut pixels, 0x1f1f1f);
        assert_eq!(pixels, [0, 0xff1f_1f1f, 0x801f_1f1f]);
    }
}
