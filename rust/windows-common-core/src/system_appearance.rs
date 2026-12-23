#![deny(unsafe_op_in_unsafe_fn)]

//! Dark mode and the installed font families.

use super::*;

#[must_use]
pub fn system_uses_dark_appearance() -> bool {
    let mut sub_key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
        .encode_utf16()
        .collect();
    sub_key.push(0);
    let mut value_name: Vec<u16> = "AppsUseLightTheme".encode_utf16().collect();
    value_name.push(0);
    let mut light = 1_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: The registry key and value are NUL-terminated UTF-16 strings,
    // and `light`/`size` are valid output buffers for a REG_DWORD query.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub_key.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut light as *mut u32).cast::<c_void>(),
            &mut size,
        )
    };
    status == ERROR_SUCCESS && size == std::mem::size_of::<u32>() as u32 && light == 0
}

pub(super) fn add_unique_font_family(fonts: &mut Vec<String>, family: &str) {
    let candidate = family.trim();
    if candidate.is_empty() || candidate.starts_with('@') {
        return;
    }
    if fonts
        .iter()
        .any(|existing| existing.to_lowercase() == candidate.to_lowercase())
    {
        return;
    }
    fonts.push(candidate.to_owned());
}

pub(super) fn font_face_name(log_font: &LogFontW) -> String {
    let len = log_font
        .face_name
        .iter()
        .position(|code_unit| *code_unit == 0)
        .unwrap_or(log_font.face_name.len());
    String::from_utf16_lossy(&log_font.face_name[..len])
}

pub(super) unsafe extern "system" fn collect_font_family(
    log_font: *const LogFontW,
    _text_metric: *const c_void,
    _font_type: u32,
    data: isize,
) -> i32 {
    if log_font.is_null() || data == 0 {
        return 0;
    }
    // SAFETY: `data` is the Vec<String> pointer supplied to EnumFontFamiliesExW
    // by `discover_system_font_families`, and it remains live for the duration
    // of the synchronous enumeration callback.
    let fonts = unsafe { &mut *(data as *mut Vec<String>) };
    // SAFETY: Windows invokes the callback with a valid LOGFONTW pointer for
    // the current font family entry.
    let family = font_face_name(unsafe { &*log_font });
    add_unique_font_family(fonts, &family);
    i32::from(fonts.len() < 512)
}

pub(super) fn discover_system_font_families() -> Vec<String> {
    let mut discovered = Vec::new();
    // SAFETY: Passing a null HWND requests a screen DC. The returned handle is
    // released with the same null HWND below.
    let dc = unsafe { GetDC(std::ptr::null_mut()) };
    if !dc.is_null() {
        let mut query = LogFontW::default();
        // SAFETY: `query` and `discovered` are live for the synchronous GDI
        // enumeration. The callback does not retain pointers.
        unsafe {
            EnumFontFamiliesExW(
                dc,
                &mut query,
                Some(collect_font_family),
                (&mut discovered as *mut Vec<String>) as isize,
                0,
            );
        }
        // SAFETY: Releases the DC acquired from GetDC(null).
        unsafe {
            ReleaseDC(std::ptr::null_mut(), dc);
        }
    }
    discovered
}

pub(super) fn ordered_system_font_families(discovered: &[String]) -> Vec<String> {
    let mut discovered = discovered.to_owned();
    discovered.sort_by_key(|family| family.to_lowercase());

    let mut ordered = Vec::new();
    for preset in [
        "Microsoft YaHei",
        "Segoe UI",
        "Segoe UI Emoji",
        "Noto Sans CJK SC",
        "Cascadia Mono",
        "Consolas",
    ] {
        if let Some(font) = discovered
            .iter()
            .find(|family| family.to_lowercase() == preset.to_lowercase())
        {
            add_unique_font_family(&mut ordered, font);
        }
    }
    for font in &discovered {
        add_unique_font_family(&mut ordered, font);
    }
    if ordered.is_empty() {
        add_unique_font_family(&mut ordered, "Segoe UI");
    }
    ordered
}

/// Installed font families as GDI lists them, common UI fonts first and the
/// rest in case-insensitive order.
#[must_use]
pub fn system_font_families() -> Vec<String> {
    ordered_system_font_families(&discover_system_font_families())
}

pub(super) const SDDL_REVISION_1: u32 = 1;
