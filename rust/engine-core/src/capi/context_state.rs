#![deny(unsafe_op_in_unsafe_fn)]

//! Per-context product state.

use super::*;

// ---------------------------------------------------------------------------
// Per-context product state (E2 extension: carets / popupAllowed /
// selectedOverride / inputMethodOverridden)
// ---------------------------------------------------------------------------

/// Stores the last-known caret rectangle for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`caret` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle; non-null `key` and `caret` are aligned initialized values.
pub unsafe extern "C" fn fcitx5_engine_core_set_caret(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    caret: *const CaretRect,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() || caret.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        // SAFETY: caller provides a valid caret pointer (checked above).
        let caret = unsafe { *caret };
        ledger.set_caret(key, caret);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns the stored caret for a context. Returns 1 and writes `out_caret`
/// when present; 0 when absent or on null input (nothing written).
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_caret` must be valid or
/// null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_caret` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_caret(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_caret: *mut CaretRect,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_caret.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.caret(key)
    }));
    match result {
        Ok(Some(caret)) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_caret = caret;
            }
            1
        }
        _ => 0,
    }
}

/// Stores the popup policy for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_set_popup_allowed(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    allowed: i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.set_popup_allowed(key, allowed != 0);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns the stored popup policy for a context. Returns 1 and writes
/// `out_allowed` when present; 0 when absent or on null input.
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_allowed` must be valid or
/// null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_allowed` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_popup_allowed(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_allowed: *mut i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_allowed.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.popup_allowed(key)
    }));
    match result {
        Ok(Some(allowed)) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_allowed = if allowed { 1 } else { 0 };
            }
            1
        }
        _ => 0,
    }
}

/// Sets the candidate-highlight override for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_set_selected_override(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    value: u32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.set_selected_override(key, value);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Clears the candidate-highlight override for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_clear_selected_override(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.clear_selected_override(key);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns the candidate-highlight override for a context. Returns 1 and
/// writes `out_value` when set (a stored `Some(0)` is reported as set);
/// 0 when absent or on null input.
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_value` must be valid or
/// null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_value` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_selected_override(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_value: *mut u32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_value.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.selected_override(key)
    }));
    match result {
        Ok(Some(value)) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_value = value;
            }
            1
        }
        _ => 0,
    }
}

/// Marks a context as input-method-overridden.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_set_input_method_overridden(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    overridden: i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.set_input_method_overridden(key, overridden != 0);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns whether a context is marked input-method-overridden. Returns 1 and
/// writes `out_overridden` when the context has a stored marker; 0 when the
/// context is unknown or on null input (the C++ default is `false`).
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_overridden` must be valid
/// or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_overridden` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_input_method_overridden(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_overridden: *mut i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_overridden.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.input_method_overridden(key)
    }));
    match result {
        Ok(true) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_overridden = 1;
            }
            1
        }
        Ok(false) | Err(_) => 0,
    }
}
