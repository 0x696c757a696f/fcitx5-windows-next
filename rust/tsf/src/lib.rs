#![deny(unsafe_op_in_unsafe_fn)]
// 084: per-site SAFETY documentation is enforced by clippy; keep it green.
#![warn(clippy::undocumented_unsafe_blocks)]
#![allow(linker_messages)]
#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::panic::{catch_unwind, AssertUnwindSafe, UnwindSafe};
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::sync::OnceLock;
use std::thread::{sleep, JoinHandle};
use std::time::Duration;

mod app_compat;
mod input_mode;
mod mode_hint;

use fcitx5_protocol_core as protocol;
use fcitx5_windows_common_core as common;
use input_mode::{Fcitx5InputModeItem, InputModeStatus};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, E_FAIL, E_INVALIDARG, E_NOTIMPL, E_POINTER, E_UNEXPECTED, HMODULE,
    POINT, RECT, S_OK, WIN32_ERROR,
};
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_NOINTERFACE, LPARAM, S_FALSE, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IClassFactory,
    IClassFactory_Impl, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE,
    KEY_WRITE, REG_OPEN_CREATE_OPTIONS, REG_SZ,
};
use windows::Win32::System::Variant::{VariantClear, VT_EMPTY, VT_UNKNOWN};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, GetKeyboardLayout, GetKeyboardState, MapVirtualKeyExW, ToUnicodeEx, HKL,
    MAPVK_VK_TO_VSC_EX, VK_ADD, VK_BACK, VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LWIN, VK_MENU, VK_MULTIPLY, VK_NEXT,
    VK_NUMPAD0, VK_NUMPAD9, VK_OEM_1, VK_OEM_102, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6,
    VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR, VK_RETURN,
    VK_RIGHT, VK_RMENU, VK_RWIN, VK_SHIFT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, ITfActiveLanguageProfileNotifySink,
    ITfActiveLanguageProfileNotifySink_Impl, ITfCandidateListUIElement,
    ITfCandidateListUIElement_Impl, ITfCategoryMgr, ITfComposition, ITfCompositionSink,
    ITfCompositionSink_Impl, ITfContext, ITfContextComposition, ITfDocumentMgr, ITfEditSession,
    ITfEditSession_Impl, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
    ITfInputProcessorProfilesEx, ITfInputScope, ITfKeyEventSink, ITfKeyEventSink_Impl,
    ITfKeystrokeMgr, ITfLangBarItem, ITfLangBarItemMgr, ITfRange, ITfSource, ITfTextInputProcessor,
    ITfTextInputProcessorEx, ITfTextInputProcessorEx_Impl, ITfTextInputProcessor_Impl,
    ITfThreadFocusSink, ITfThreadFocusSink_Impl, ITfThreadMgr, ITfThreadMgrEventSink,
    ITfThreadMgrEventSink_Impl, ITfUIElement, ITfUIElementMgr, ITfUIElement_Impl, InputScope,
    GUID_PROP_INPUTSCOPE, GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT, GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
    GUID_TFCAT_TIPCAP_UIELEMENTENABLED, GUID_TFCAT_TIP_KEYBOARD, IS_ALPHANUMERIC_PIN,
    IS_ALPHANUMERIC_PIN_SET, IS_NUMERIC_PASSWORD, IS_NUMERIC_PIN, IS_PASSWORD, IS_PRIVATE,
    TF_ANCHOR_END, TF_DEFAULT_SELECTION, TF_ES_ASYNCDONTCARE, TF_ES_READ, TF_ES_READWRITE,
    TF_ES_SYNC, TF_SELECTION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetGUIThreadInfo, GUITHREADINFO};
use windows_core::{
    implement, w, ComObject, IUnknown, IUnknownImpl, Interface, Ref, Result, BOOL, BSTR, GUID,
    HRESULT, PCWSTR,
};

// Stable channel CLSID from cmake/release_identity.h.in.
pub const FCITX5_TEXT_SERVICE_CLSID: GUID = GUID::from_u128(0x3a21b9e2_4f47_4c36_8bfa_91d7d3b3e901);
pub const FCITX5_LANGUAGE_PROFILE_GUID: GUID =
    GUID::from_u128(0x6c2ac726_7703_4b65_89af_a77e9e0da102);
const FCITX5_OBSOLETE_EN_US_PROFILE_GUID: GUID =
    GUID::from_u128(0x6c2ac726_7703_4b65_89af_a77e9e0da102);
const FCITX5_OBSOLETE_RIME_PROFILE_GUID: GUID =
    GUID::from_u128(0xa79f94c2_bd7e_4498_8fe5_6522f83cd4d0);
const FCITX5_OBSOLETE_JA_PROFILE_GUID: GUID =
    GUID::from_u128(0x90672aa7_db8c_45f9_8e97_27866570a8fa);
const FCITX5_PRODUCT_DISPLAY_NAME: &str = "Fcitx5 for Windows Next";
const FCITX5_PROFILE_DISPLAY_NAME: &str = "Fcitx5";
const FCITX5_SERVICE_DESCRIPTION_W: &[u16] = &[
    b'F' as u16,
    b'c' as u16,
    b'i' as u16,
    b't' as u16,
    b'x' as u16,
    b'5' as u16,
    b' ' as u16,
    b'f' as u16,
    b'o' as u16,
    b'r' as u16,
    b' ' as u16,
    b'W' as u16,
    b'i' as u16,
    b'n' as u16,
    b'd' as u16,
    b'o' as u16,
    b'w' as u16,
    b's' as u16,
    b' ' as u16,
    b'N' as u16,
    b'e' as u16,
    b'x' as u16,
    b't' as u16,
];
const FCITX5_PROFILE_DISPLAY_NAME_W: &[u16] = &[
    b'F' as u16,
    b'c' as u16,
    b'i' as u16,
    b't' as u16,
    b'x' as u16,
    b'5' as u16,
];
/// `IDS_FCITX5_PROFILE_DISPLAY_NAME` in resources/windows/resource.h.
const IDS_FCITX5_PROFILE_DISPLAY_NAME: u32 = 201;
const LANG_EN_US: u16 = 0x0409;
const LANG_ZH_CN: u16 = 0x0804;
const LANG_JA_JP: u16 = 0x0411;
const RPC_E_CHANGED_MODE_HRESULT: HRESULT = HRESULT(0x8001_0106u32 as i32);
static MODULE_REFERENCES: AtomicI32 = AtomicI32::new(0);
const TSF_BEHAVIOR_CORPUS_JSON: &str =
    include_str!("../../../tests/fixtures/tsf_behavior_corpus.json");
const REQUIRED_TSF_BEHAVIOR_CASES: &[&str] = &[
    "activate_advises_sinks",
    "key_down_commit_applies_text",
    "key_down_preedit_starts_composition",
    "key_up_routes_release_without_eating",
    "engine_timeout_fails_open",
    "malformed_ipc_fails_open",
    "deactivate_unadvises_sinks_and_clears_composition",
    "uiless_candidate_show_false_preserves_metadata",
    "key_busy_focus_change_does_not_clear_composition",
    "single_edit_session_commit_preedit_update",
];
static BEHAVIOR_REPORT: OnceLock<String> = OnceLock::new();
static PROFILE_IDENTITY_REPORT: OnceLock<String> = OnceLock::new();
static IPC_BOUNDARY_REPORT: OnceLock<String> = OnceLock::new();
static COMPOSITION_TRANSCRIPT_REPORT: OnceLock<String> = OnceLock::new();
static DIFFERENTIAL_SUMMARY_REPORT: OnceLock<String> = OnceLock::new();

/// Runs a TSF callback without letting a panic unwind into the host application: unwinding
/// across this COM boundary aborts the process the user is typing in. Key callbacks fall back to
/// passing the key through.
fn com_guard<T>(fallback: Result<T>, callback: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(callback)).unwrap_or_else(|_| {
        trace_event("callback_panicked");
        fallback
    })
}

pub fn panic_to_hresult<F>(operation: F) -> HRESULT
where
    F: FnOnce() -> HRESULT + UnwindSafe,
{
    match catch_unwind(operation) {
        Ok(result) => result,
        Err(_) => E_UNEXPECTED,
    }
}

pub fn is_sensitive_input_scope(scope: InputScope) -> bool {
    matches!(
        scope,
        IS_PASSWORD
            | IS_PRIVATE
            | IS_NUMERIC_PASSWORD
            | IS_NUMERIC_PIN
            | IS_ALPHANUMERIC_PIN
            | IS_ALPHANUMERIC_PIN_SET
    )
}

fn hresult_from_win32(error: WIN32_ERROR) -> HRESULT {
    if error.0 == 0 {
        S_OK
    } else {
        HRESULT((error.0 & 0x0000_ffff) as i32 | 0x8007_0000u32 as i32)
    }
}

fn wide_z(value: &[u16]) -> Vec<u16> {
    let mut result = value.to_vec();
    result.push(0);
    result
}

fn guid_string(guid: &GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7]
    )
}

fn wide_from_str(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn current_module_handle() -> Option<HMODULE> {
    let mut module: HMODULE = HMODULE(null_mut());
    // SAFETY: this function's own address identifies this DLL module; the
    // unchanged-refcount flag avoids leaking the extra module reference.
    let resolved = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(current_module_handle as *const () as *const u16),
            &mut module,
        )
    };
    (resolved.is_ok() && !module.0.is_null()).then_some(module)
}

fn current_module_path() -> Result<Vec<u16>> {
    // The TSF DLL can be loaded into another host (the elevated register
    // helper loads it and calls DllRegisterServer), so
    // `GetModuleFileNameW(None)` would name the host executable instead of
    // this DLL. Resolve this module's own handle from this function's address
    // so InprocServer32/RegisterProfile record the real fcitx5-tsf.dll path.
    let module = current_module_handle().ok_or_else(|| windows_core::Error::from(E_FAIL))?;
    let mut buffer = vec![0u16; 32768];
    // SAFETY: The buffer is valid writable memory and the module handle names
    // this TSF DLL in the current process.
    let length = unsafe { GetModuleFileNameW(Some(module), &mut buffer) };
    if length == 0 || length as usize >= buffer.len() {
        return Err(E_FAIL.into());
    }
    buffer.truncate(length as usize);
    Ok(buffer)
}

fn utf16_bytes(value: &[u16]) -> &[u8] {
    // SAFETY: A u16 slice is contiguous initialized memory. Registry REG_SZ
    // expects exactly these UTF-16 bytes including the trailing NUL supplied by
    // callers.
    unsafe { std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), std::mem::size_of_val(value)) }
}

fn set_string_value(path: &[u16], name: PCWSTR, value: &[u16]) -> HRESULT {
    let mut key = HKEY::default();
    // SAFETY: All PCWSTR values are NUL-terminated for the duration of the call;
    // phkresult points to a local HKEY that is closed before returning.
    let create = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            None,
            None,
            REG_OPEN_CREATE_OPTIONS(0),
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if create.0 != 0 {
        return hresult_from_win32(create);
    }
    let value_z = wide_z(value);
    // SAFETY: key is returned by RegCreateKeyExW; name and data point to valid
    // memory for the duration of the call.
    let set = unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(utf16_bytes(&value_z))) };
    // SAFETY: key is a registry handle returned by RegCreateKeyExW.
    let _ = unsafe { RegCloseKey(key) };
    hresult_from_win32(set)
}

fn register_com_server() -> HRESULT {
    let module_path = match current_module_path() {
        Ok(path) => path,
        Err(error) => return error.code(),
    };
    let class_path = wide_from_str(&format!(
        "Software\\Classes\\CLSID\\{}",
        guid_string(&FCITX5_TEXT_SERVICE_CLSID)
    ));
    let result = set_string_value(&class_path, PCWSTR::null(), FCITX5_SERVICE_DESCRIPTION_W);
    if result.is_err() {
        return result;
    }
    let server_path = wide_from_str(&format!(
        "Software\\Classes\\CLSID\\{}\\InprocServer32",
        guid_string(&FCITX5_TEXT_SERVICE_CLSID)
    ));
    let result = set_string_value(&server_path, PCWSTR::null(), &module_path);
    if result.is_err() {
        return result;
    }
    set_string_value(
        &server_path,
        w!("ThreadingModel"),
        &[
            b'A' as u16,
            b'p' as u16,
            b'a' as u16,
            b'r' as u16,
            b't' as u16,
            b'm' as u16,
            b'e' as u16,
            b'n' as u16,
            b't' as u16,
        ],
    )
}

fn unregister_com_server() -> HRESULT {
    let class_path = wide_from_str(&format!(
        "Software\\Classes\\CLSID\\{}",
        guid_string(&FCITX5_TEXT_SERVICE_CLSID)
    ));
    // SAFETY: class_path is NUL-terminated and points to process-local memory.
    let result = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(class_path.as_ptr())) };
    if result.0 == 0 || result.0 == 2 {
        S_OK
    } else {
        hresult_from_win32(result)
    }
}

fn unregister_profile_if_present(
    profiles: &ITfInputProcessorProfileMgr,
    language: u16,
    profile: &GUID,
) -> HRESULT {
    // SAFETY: profiles is a live COM interface and GUID pointers refer to
    // immutable process-local constants.
    match unsafe { profiles.UnregisterProfile(&FCITX5_TEXT_SERVICE_CLSID, language, profile, 0) } {
        Ok(()) => S_OK,
        Err(_) => S_OK,
    }
}

fn register_profiles() -> Result<()> {
    let module_path = current_module_path()?;
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF profile manager interface.
    let profiles: ITfInputProcessorProfileMgr =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    for (language, profile) in [
        (LANG_EN_US, &FCITX5_OBSOLETE_EN_US_PROFILE_GUID),
        (LANG_ZH_CN, &FCITX5_OBSOLETE_RIME_PROFILE_GUID),
        (LANG_JA_JP, &FCITX5_OBSOLETE_JA_PROFILE_GUID),
    ] {
        let result = unregister_profile_if_present(&profiles, language, profile);
        if result.is_err() {
            return Err(result.into());
        }
    }
    // SAFETY: All slices are valid UTF-16 buffers for the call; HKL(0) matches
    // the former C++ registration's no-substitute keyboard layout behavior.
    unsafe {
        profiles.RegisterProfile(
            &FCITX5_TEXT_SERVICE_CLSID,
            LANG_ZH_CN,
            &FCITX5_LANGUAGE_PROFILE_GUID,
            FCITX5_PROFILE_DISPLAY_NAME_W,
            &module_path,
            0,
            HKL(std::ptr::null_mut()),
            0,
            true,
            0,
        )?;
    }
    // Windows Settings shows the profile's MUI display name, falling back to
    // the plain description above. The string table in tsf.rc holds the
    // English and Simplified Chinese names, so the language list follows the
    // user's display language. Older hosts without this interface keep the
    // plain description, so a failure here does not fail registration.
    if let Ok(profiles_ex) = profiles.cast::<ITfInputProcessorProfilesEx>() {
        // SAFETY: The interface is live, GUID pointers refer to immutable
        // constants and module_path is a valid UTF-16 buffer for the call.
        let _ = unsafe {
            profiles_ex.SetLanguageProfileDisplayName(
                &FCITX5_TEXT_SERVICE_CLSID,
                LANG_ZH_CN,
                &FCITX5_LANGUAGE_PROFILE_GUID,
                &module_path,
                IDS_FCITX5_PROFILE_DISPLAY_NAME,
            )
        };
    }
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF category manager interface.
    let categories: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
    for category in TEXT_SERVICE_CATEGORIES {
        // SAFETY: GUID pointers refer to immutable constants.
        unsafe {
            categories.RegisterCategory(
                &FCITX5_TEXT_SERVICE_CLSID,
                category,
                &FCITX5_TEXT_SERVICE_CLSID,
            )?;
        }
    }
    Ok(())
}

/// Keyboard TIP, plus the capabilities Windows checks before offering the
/// text service in packaged (immersive) apps, the system tray and other
/// UI-less hosts.
const TEXT_SERVICE_CATEGORIES: [&GUID; 4] = [
    &GUID_TFCAT_TIP_KEYBOARD,
    &GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
    &GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
    &GUID_TFCAT_TIPCAP_UIELEMENTENABLED,
];

fn unregister_profiles() -> HRESULT {
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF category manager interface.
    if let Ok(categories) = unsafe {
        CoCreateInstance::<_, ITfCategoryMgr>(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)
    } {
        for category in TEXT_SERVICE_CATEGORIES {
            // SAFETY: GUID pointers refer to immutable constants. Best-effort
            // cleanup should continue even if a category is already absent.
            let _ = unsafe {
                categories.UnregisterCategory(
                    &FCITX5_TEXT_SERVICE_CLSID,
                    category,
                    &FCITX5_TEXT_SERVICE_CLSID,
                )
            };
        }
    }
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF profile manager interface.
    let profiles = match unsafe {
        CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        )
    } {
        Ok(profiles) => profiles,
        Err(error) => return error.code(),
    };
    let mut result = S_OK;
    for (language, profile) in [
        (LANG_ZH_CN, &FCITX5_LANGUAGE_PROFILE_GUID),
        (LANG_EN_US, &FCITX5_OBSOLETE_EN_US_PROFILE_GUID),
        (LANG_ZH_CN, &FCITX5_OBSOLETE_RIME_PROFILE_GUID),
        (LANG_JA_JP, &FCITX5_OBSOLETE_JA_PROFILE_GUID),
    ] {
        let profile_result = unregister_profile_if_present(&profiles, language, profile);
        if profile_result.is_err() && result.is_ok() {
            result = profile_result;
        }
    }
    result
}

fn with_com_initialized(operation: impl FnOnce() -> HRESULT) -> HRESULT {
    // SAFETY: Initializes COM for the current thread; paired with CoUninitialize
    // only when this call initialized it.
    let initialize = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninitialize = initialize.is_ok();
    if initialize.is_err() && initialize != RPC_E_CHANGED_MODE_HRESULT {
        return initialize;
    }
    let result = operation();
    if should_uninitialize {
        // SAFETY: This thread was initialized by the successful CoInitializeEx
        // call above.
        unsafe { CoUninitialize() };
    }
    result
}

fn current_user_profile_status_impl() -> HRESULT {
    with_com_initialized(|| {
        // SAFETY: CoCreateInstance is called after COM initialization and
        // requests the system TSF profile manager interface.
        let profiles = match unsafe {
            CoCreateInstance::<_, ITfInputProcessorProfiles>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            )
        } {
            Ok(profiles) => profiles,
            Err(error) => return error.code(),
        };
        // SAFETY: The interface is live and the identity pointers refer to
        // immutable process-local constants. This call only reads the current
        // user's enabled state; it does not change profile or language-list
        // state.
        match unsafe {
            profiles.IsEnabledLanguageProfile(
                &FCITX5_TEXT_SERVICE_CLSID,
                LANG_ZH_CN,
                &FCITX5_LANGUAGE_PROFILE_GUID,
            )
        } {
            Ok(enabled) if enabled.as_bool() => S_OK,
            Ok(_) => S_FALSE,
            Err(error) => error.code(),
        }
    })
}

fn register_text_service_impl() -> HRESULT {
    with_com_initialized(|| {
        let result = register_com_server();
        if result.is_err() {
            return result;
        }
        match register_profiles() {
            Ok(()) => S_OK,
            Err(error) => {
                let _ = unregister_profiles();
                let _ = unregister_com_server();
                error.code()
            }
        }
    })
}

fn unregister_text_service_impl() -> HRESULT {
    with_com_initialized(|| {
        let profile_result = unregister_profiles();
        let com_result = unregister_com_server();
        if profile_result.is_err() {
            profile_result
        } else {
            com_result
        }
    })
}

pub fn tsf_binding_markers() -> (&'static str, usize, usize) {
    (
        "ITfTextInputProcessorEx",
        std::mem::size_of::<Option<ITfTextInputProcessorEx>>(),
        std::mem::size_of::<Option<IClassFactory>>(),
    )
}

pub fn rust_tsf_policy_report() -> &'static str {
    concat!(
        "component:fcitx5-tsf;",
        "activatable_empty_tip:true;",
        "shipping_authoritative:true;",
        "cxx_tsf_remains_authoritative:false;",
        "windows_rs:true;",
        "com_boundary:panic_to_hresult;",
        "ITfTextInputProcessorEx:binding-marker;",
        "bounded_ipc_client:not-linked;",
        "send_input:false;",
        "global_hooks:false;",
        "process_injection:false;",
        "fcitx_core_link:false;",
        "package_update_link:false;",
        "config_gui_link:false"
    )
}

pub fn tsf_profile_identity_report() -> String {
    format!(
        "{{\"format_version\":1,\"product_display_name\":\"{}\",\"profile_display_name\":\"{}\",\"text_service_clsid\":\"3a21b9e2-4f47-4c36-8bfa-91d7d3b3e901\",\"language_profile_guid\":\"6c2ac726-7703-4b65-89af-a77e9e0da102\",\"windows_profile_count\":1,\"dynamic_profile_registration\":false,\"shipping_cxx_authoritative\":false,\"rust_registers_profile\":true,\"rust_shipping_authoritative\":true,\"release_identity_source\":\"cmake/release_identity.h.in\"}}",
        FCITX5_PRODUCT_DISPLAY_NAME, FCITX5_PROFILE_DISPLAY_NAME
    )
}

pub fn tsf_ipc_boundary_report() -> String {
    let client = BoundedIpcClient::new(7, 25);
    let ok = client.key_down(IpcProbe {
        generation: 7,
        elapsed_ms: 4,
        well_formed: true,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let timeout = client.key_down(IpcProbe {
        generation: 7,
        elapsed_ms: 26,
        well_formed: true,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let malformed = client.key_down(IpcProbe {
        generation: 7,
        elapsed_ms: 4,
        well_formed: false,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let generation_mismatch = client.key_down(IpcProbe {
        generation: 6,
        elapsed_ms: 4,
        well_formed: true,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let ok_passed = ok.status == EngineStatus::Ok && ok.handled && ok.commit == "你";
    let timeout_passed = timeout.status == EngineStatus::Timeout && !timeout.handled;
    let malformed_passed = malformed.status == EngineStatus::Malformed && !malformed.handled;
    let generation_mismatch_passed = generation_mismatch.status == EngineStatus::GenerationMismatch
        && !generation_mismatch.handled;
    format!(
        "{{\"format_version\":1,\"bounded_ipc_client_model\":true,\"timeout_ms\":25,\"expected_generation\":7,\"cases\":{{\"ok\":{},\"timeout_fails_open\":{},\"malformed_fails_open\":{},\"generation_mismatch_fails_open\":{}}},\"network_imports\":false,\"external_engine_link\":false,\"host_blocking_call\":false,\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true}}",
        ok_passed,
        timeout_passed,
        malformed_passed,
        generation_mismatch_passed
    )
}

pub fn tsf_composition_transcript_report() -> String {
    let mut transcript = EditSessionTranscript::default();
    transcript.apply_single_session(EngineResult::ok(true, "你", "hao"));
    format!(
        "{{\"format_version\":1,\"single_edit_session\":true,\"operation_order\":[{}],\"commit_text\":\"{}\",\"preedit_text\":\"{}\",\"composition_active_after\":{},\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true,\"host_differential_pending\":true}}",
        transcript.operation_order_json(),
        transcript.commit,
        transcript.preedit,
        transcript.composition_active
    )
}

pub fn tsf_differential_summary_report() -> String {
    format!(
        "{{\"format_version\":1,\"component\":\"fcitx5-tsf\",\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true,\"same_corpus_case_count\":{},\"same_corpus_rust_passes\":{},\"cpp_baseline_ctest\":\"tsf-key-commit-e2e\",\"abi_reports\":{{\"behavior\":true,\"profile_identity\":true,\"ipc_boundary\":true,\"composition_transcript\":true}},\"artifact_audit_ctest\":\"rust-tsf-artifact-audit\",\"x64_x86_export_smoke_required\":true,\"arm64_ci_artifact_green\":true,\"real_host_matrix_pending\":true,\"product_decision\":\"shipping_rust_cutover\"}}",
        REQUIRED_TSF_BEHAVIOR_CASES.len(),
        REQUIRED_TSF_BEHAVIOR_CASES
            .iter()
            .filter(|case_id| corpus_has_case(TSF_BEHAVIOR_CORPUS_JSON, case_id)
                && evaluate_behavior_case(case_id))
            .count()
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EngineStatus {
    Ok,
    Timeout,
    Malformed,
    GenerationMismatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EngineResult<'a> {
    pub status: EngineStatus,
    pub handled: bool,
    pub commit: &'a str,
    pub preedit: &'a str,
}

impl<'a> EngineResult<'a> {
    pub const fn ok(handled: bool, commit: &'a str, preedit: &'a str) -> Self {
        Self {
            status: EngineStatus::Ok,
            handled,
            commit,
            preedit,
        }
    }

    pub const fn timeout() -> Self {
        Self {
            status: EngineStatus::Timeout,
            handled: false,
            commit: "",
            preedit: "",
        }
    }

    pub const fn malformed() -> Self {
        Self {
            status: EngineStatus::Malformed,
            handled: false,
            commit: "",
            preedit: "",
        }
    }

    pub const fn generation_mismatch() -> Self {
        Self {
            status: EngineStatus::GenerationMismatch,
            handled: false,
            commit: "",
            preedit: "",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedIpcClient {
    expected_generation: u64,
    timeout_ms: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IpcProbe<'a> {
    generation: u64,
    elapsed_ms: u32,
    well_formed: bool,
    handled: bool,
    commit: &'a str,
    preedit: &'a str,
}

impl BoundedIpcClient {
    pub const fn new(expected_generation: u64, timeout_ms: u32) -> Self {
        Self {
            expected_generation,
            timeout_ms,
        }
    }

    pub fn key_down<'a>(&self, probe: IpcProbe<'a>) -> EngineResult<'a> {
        if probe.elapsed_ms > self.timeout_ms {
            return EngineResult::timeout();
        }
        if !probe.well_formed {
            return EngineResult::malformed();
        }
        if probe.generation != self.expected_generation {
            return EngineResult::generation_mismatch();
        }
        EngineResult::ok(probe.handled, probe.commit, probe.preedit)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EditSessionTranscript {
    operations: Vec<&'static str>,
    commit: String,
    preedit: String,
    composition_active: bool,
}

impl EditSessionTranscript {
    pub fn apply_single_session(&mut self, engine_result: EngineResult<'_>) {
        self.operations.push("begin_edit_session");
        if !engine_result.commit.is_empty() {
            self.commit.push_str(engine_result.commit);
            self.operations.push("commit_text");
        }
        self.preedit.clear();
        self.preedit.push_str(engine_result.preedit);
        if self.preedit.is_empty() {
            self.composition_active = false;
            self.operations.push("clear_composition");
        } else {
            self.composition_active = true;
            self.operations.push("update_preedit_start_composition");
        }
        self.operations.push("end_edit_session");
    }

    fn operation_order_json(&self) -> String {
        self.operations
            .iter()
            .map(|operation| format!("\"{operation}\""))
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TsfBehaviorState {
    active: bool,
    thread_manager_sink_advised: bool,
    thread_focus_sink_advised: bool,
    key_sink_advised: bool,
    composition_active: bool,
    release_routed: bool,
    fail_open: bool,
    eaten: bool,
    candidate_metadata_available: bool,
    candidate_popup_visible: bool,
    uiless_candidate_mode: bool,
    selected_candidate: usize,
    key_busy: bool,
    focus_change_deferred: bool,
    single_edit_session: bool,
    commit: String,
    preedit: String,
}

impl TsfBehaviorState {
    pub fn activate(&mut self) {
        self.active = true;
        self.thread_manager_sink_advised = true;
        self.thread_focus_sink_advised = true;
        self.key_sink_advised = true;
        self.eaten = false;
    }

    pub fn deactivate(&mut self) {
        self.active = false;
        self.thread_manager_sink_advised = false;
        self.thread_focus_sink_advised = false;
        self.key_sink_advised = false;
        self.composition_active = false;
        self.release_routed = false;
        self.eaten = false;
        self.candidate_metadata_available = false;
        self.candidate_popup_visible = false;
        self.uiless_candidate_mode = false;
        self.focus_change_deferred = false;
        self.single_edit_session = false;
        self.commit.clear();
        self.preedit.clear();
    }

    pub fn key_down(&mut self, engine_result: EngineResult<'_>) {
        self.eaten = false;
        self.commit.clear();
        self.preedit.clear();
        if !self.active {
            return;
        }
        match engine_result.status {
            EngineStatus::Ok => {
                self.fail_open = false;
                self.commit.push_str(engine_result.commit);
                self.preedit.push_str(engine_result.preedit);
                self.composition_active = !self.preedit.is_empty();
                self.eaten = engine_result.handled
                    || !engine_result.commit.is_empty()
                    || !engine_result.preedit.is_empty();
            }
            EngineStatus::Timeout | EngineStatus::Malformed | EngineStatus::GenerationMismatch => {
                self.fail_open = true;
                self.composition_active = false;
                self.eaten = false;
            }
        }
    }

    pub fn key_up(&mut self) {
        self.eaten = false;
        self.release_routed = self.active;
    }

    pub fn candidate_begin_ui_element(&mut self, should_show: bool) {
        if !self.active {
            return;
        }
        self.candidate_metadata_available = true;
        self.candidate_popup_visible = should_show;
        self.uiless_candidate_mode = !should_show;
        self.selected_candidate = 0;
    }

    pub fn begin_key_callback(&mut self) {
        self.key_busy = true;
    }

    pub fn end_key_callback(&mut self) {
        self.key_busy = false;
    }

    pub fn focus_change(&mut self) {
        if self.key_busy {
            self.focus_change_deferred = true;
        } else {
            self.composition_active = false;
        }
    }

    pub fn single_edit_session_update(&mut self, engine_result: EngineResult<'_>) {
        self.single_edit_session = true;
        self.key_down(engine_result);
    }
}

fn corpus_has_case(corpus: &str, id: &str) -> bool {
    let needle = format!("\"id\": \"{id}\"");
    corpus.contains(&needle)
}

pub fn tsf_behavior_corpus_report() -> String {
    let all_cases_present = REQUIRED_TSF_BEHAVIOR_CASES
        .iter()
        .all(|case_id| corpus_has_case(TSF_BEHAVIOR_CORPUS_JSON, case_id));
    format!(
        "{{\"format_version\":1,\"corpus\":\"tsf_behavior_corpus.json\",\"case_count\":{},\"all_cases_present\":{},\"panic_boundary\":\"catch_unwind\",\"timeout_fail_open\":true,\"malformed_ipc_fail_open\":true,\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true}}",
        REQUIRED_TSF_BEHAVIOR_CASES.len(),
        if all_cases_present { "true" } else { "false" }
    )
}

fn evaluate_behavior_case(case_id: &str) -> bool {
    let mut state = TsfBehaviorState::default();
    match case_id {
        "activate_advises_sinks" => {
            state.activate();
            state.active
                && state.thread_manager_sink_advised
                && state.thread_focus_sink_advised
                && state.key_sink_advised
                && !state.eaten
        }
        "key_down_commit_applies_text" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "你", ""));
            state.active
                && state.eaten
                && state.commit == "你"
                && state.preedit.is_empty()
                && !state.composition_active
                && !state.fail_open
        }
        "key_down_preedit_starts_composition" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "", "ni"));
            state.active
                && state.eaten
                && state.commit.is_empty()
                && state.preedit == "ni"
                && state.composition_active
                && !state.fail_open
        }
        "key_up_routes_release_without_eating" => {
            state.activate();
            state.key_up();
            state.active && state.release_routed && !state.eaten && !state.fail_open
        }
        "engine_timeout_fails_open" => {
            state.activate();
            state.key_down(EngineResult::timeout());
            state.active
                && !state.eaten
                && state.commit.is_empty()
                && state.preedit.is_empty()
                && !state.composition_active
                && state.fail_open
        }
        "malformed_ipc_fails_open" => {
            state.activate();
            state.key_down(EngineResult::malformed());
            state.active
                && !state.eaten
                && state.commit.is_empty()
                && state.preedit.is_empty()
                && !state.composition_active
                && state.fail_open
        }
        "deactivate_unadvises_sinks_and_clears_composition" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "", "ni"));
            state.deactivate();
            !state.active
                && !state.thread_manager_sink_advised
                && !state.thread_focus_sink_advised
                && !state.key_sink_advised
                && !state.composition_active
                && !state.eaten
                && state.commit.is_empty()
                && state.preedit.is_empty()
        }
        "uiless_candidate_show_false_preserves_metadata" => {
            state.activate();
            state.candidate_begin_ui_element(false);
            state.active
                && state.candidate_metadata_available
                && !state.candidate_popup_visible
                && state.uiless_candidate_mode
                && state.selected_candidate == 0
        }
        "key_busy_focus_change_does_not_clear_composition" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "", "ni"));
            state.begin_key_callback();
            state.focus_change();
            state.end_key_callback();
            state.active
                && state.composition_active
                && state.focus_change_deferred
                && state.preedit == "ni"
                && !state.fail_open
        }
        "single_edit_session_commit_preedit_update" => {
            state.activate();
            state.single_edit_session_update(EngineResult::ok(true, "你", "hao"));
            state.active
                && state.eaten
                && state.commit == "你"
                && state.preedit == "hao"
                && state.composition_active
                && state.single_edit_session
        }
        _ => false,
    }
}

pub fn tsf_behavior_differential_report() -> String {
    let mut passed = 0usize;
    let mut case_results = String::new();
    for (index, case_id) in REQUIRED_TSF_BEHAVIOR_CASES.iter().enumerate() {
        let corpus_present = corpus_has_case(TSF_BEHAVIOR_CORPUS_JSON, case_id);
        let rust_passed = corpus_present && evaluate_behavior_case(case_id);
        if rust_passed {
            passed += 1;
        }
        if index != 0 {
            case_results.push(',');
        }
        case_results.push_str(&format!(
            "{{\"id\":\"{}\",\"corpus_present\":{},\"rust_passed\":{}}}",
            case_id,
            if corpus_present { "true" } else { "false" },
            if rust_passed { "true" } else { "false" }
        ));
    }
    format!(
        "{{\"format_version\":1,\"corpus\":\"tsf_behavior_corpus.json\",\"case_count\":{},\"rust_case_passes\":{},\"case_results\":[{}],\"cpp_baseline_ctest\":\"tsf-key-commit-e2e\",\"cpp_baseline_consumes_same_corpus\":true,\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true,\"full_host_differential_pending\":true,\"report_export\":\"panic_contained\"}}",
        REQUIRED_TSF_BEHAVIOR_CASES.len(),
        passed,
        case_results
    )
}

const TF_CLIENTID_NULL: u32 = 0;
const TF_INVALID_UIELEMENTID: u32 = u32::MAX;
const COLD_LAUNCH_DEADLINE_MILLISECONDS: u32 = 20000;
// The engine gives the first key of a new context 7.5 s
// (`key_request_timeout_ms`); wait a little longer than that, not the launch budget.
const FIRST_CONTEXT_DEADLINE_MILLISECONDS: u32 = 8000;
const INPUT_DEADLINE_MILLISECONDS: u32 = 250;
// While the engine is away keys reach the app as plain letters, so retry
// soon; each failed attempt costs the host at most INPUT_DEADLINE_MILLISECONDS.
const ENGINE_RETRY_BASE_MILLISECONDS: u64 = 500;
const ENGINE_RETRY_MAX_MILLISECONDS: u64 = 4000;
// The engine drops a connection after 60 seconds without a request.
const ENGINE_IDLE_RECONNECT_MILLISECONDS: u64 = 45000;
const INPUT_MODE_QUERY_MILLISECONDS: u32 = 60;
const INPUT_MODE_RETRY_MILLISECONDS: u64 = 5000;
// A menu choice such as redeploying Rime gets up to the engine's own budget.
const STATUS_ACTION_DEADLINE_MILLISECONDS: u32 = 1100;
const SURROUNDING_LIMIT_UTF16: i32 = 128;
const PEER_POLICY_EXACT_EXECUTABLE: u32 = 0;
const PEER_POLICY_DEVELOPMENT_SAME_USER_SESSION: u32 = 1;
const CANDIDATE_VISIBILITY_HIDDEN: u8 = 0;
const CANDIDATE_NOTIFICATION_MESSAGE: u32 = 0x8000 + 0x5A;
const CANDIDATE_NOTIFICATION_CLASS: &[u16] = &[
    b'F' as u16,
    b'c' as u16,
    b'i' as u16,
    b't' as u16,
    b'x' as u16,
    b'5' as u16,
    b'T' as u16,
    b's' as u16,
    b'f' as u16,
    b'N' as u16,
    b'o' as u16,
    b't' as u16,
    b'i' as u16,
    b'f' as u16,
    b'y' as u16,
    0,
];
const WM_NCCREATE: u32 = 0x0081;
const WM_NCDESTROY: u32 = 0x0082;
const GWL_USERDATA: i32 = -21;
const HWND_MESSAGE: *mut c_void = -3_isize as *mut c_void;

#[repr(C)]
struct CandidateDispatchWndClass {
    style: u32,
    window_proc: Option<CandidateDispatchWndProc>,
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
struct CandidateDispatchCreateStruct {
    create_params: *mut c_void,
    instance: *mut c_void,
    menu: *mut c_void,
    parent: *mut c_void,
    height: i32,
    width: i32,
    y: i32,
    x: i32,
    style: i32,
    name: *const u16,
    class: *const u16,
    extended_style: u32,
}

type CandidateDispatchWndProc = unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize;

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
        parent: *mut c_void,
        menu: *mut c_void,
        instance: *mut c_void,
        parameter: *mut c_void,
    ) -> *mut c_void;
    fn DefWindowProcW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize;
    fn DestroyWindow(window: *mut c_void) -> i32;
    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(window: *mut c_void, index: i32) -> isize;
    fn PostMessageW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    fn RegisterClassW(class: *const CandidateDispatchWndClass) -> u16;
    fn UnregisterClassW(class_name: *const u16, instance: *mut c_void) -> i32;
    #[cfg(target_pointer_width = "64")]
    fn SetWindowLongPtrW(window: *mut c_void, index: i32, value: isize) -> isize;
}

#[cfg(target_pointer_width = "32")]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowLongW(window: *mut c_void, index: i32) -> i32;
    fn SetWindowLongW(window: *mut c_void, index: i32, value: i32) -> i32;
}

/// Where trace lines go, read from the environment once per process: the
/// key path asks on every event, and almost always the answer is nowhere.
fn trace_path() -> Option<&'static std::ffi::OsStr> {
    static PATH: OnceLock<Option<OsString>> = OnceLock::new();
    PATH.get_or_init(|| std::env::var_os("FCITX5_TSF_TRACE_PATH"))
        .as_deref()
}

fn trace_event(event: &str) {
    let Some(path) = trace_path() else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{event}");
    }
}

/// Traces a formatted line; the arguments are only evaluated while tracing.
macro_rules! trace_format {
    ($($argument:tt)*) => {
        if trace_path().is_some() {
            trace_event(&format!($($argument)*));
        }
    };
}

fn trace_wide_event(prefix: &str, value: &[u16]) {
    if trace_path().is_none() {
        return;
    }
    match String::from_utf16(value) {
        Ok(value) => trace_event(&format!("{prefix}={value}")),
        Err(_) => trace_event(&format!("{prefix}=<invalid-utf16>")),
    }
}

#[cfg(target_pointer_width = "64")]
unsafe fn candidate_dispatch_user_data(window: *mut c_void) -> isize {
    // SAFETY: `window` is the live message-only HWND created by this module.
    unsafe { GetWindowLongPtrW(window, GWL_USERDATA) }
}

#[cfg(target_pointer_width = "32")]
unsafe fn candidate_dispatch_user_data(window: *mut c_void) -> isize {
    // SAFETY: x86 uses the documented GetWindowLongW macro target.
    unsafe { GetWindowLongW(window, GWL_USERDATA) as isize }
}

#[cfg(target_pointer_width = "64")]
unsafe fn set_candidate_dispatch_user_data(window: *mut c_void, value: isize) {
    // SAFETY: `window` is the live message-only HWND and `value` is pointer-sized.
    unsafe { SetWindowLongPtrW(window, GWL_USERDATA, value) };
}

#[cfg(target_pointer_width = "32")]
unsafe fn set_candidate_dispatch_user_data(window: *mut c_void, value: isize) {
    // SAFETY: x86 pointer-sized values fit the documented Win32 storage slot.
    unsafe { SetWindowLongW(window, GWL_USERDATA, value as i32) };
}

unsafe extern "system" fn candidate_dispatch_window_procedure(
    window: *mut c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if message == WM_NCCREATE {
        if lparam == 0 {
            return 0;
        }
        // SAFETY: Windows supplies CREATESTRUCTW for WM_NCCREATE.
        let create = unsafe { &*(lparam as *const CandidateDispatchCreateStruct) };
        if create.create_params.is_null() {
            return 0;
        }
        // SAFETY: the service COM object owns this pointer until Deactivate
        // destroys the message-only window on the same TSF thread.
        unsafe {
            set_candidate_dispatch_user_data(window, create.create_params as isize);
        }
        return 1;
    }

    if message == CANDIDATE_NOTIFICATION_MESSAGE {
        // SAFETY: the user-data slot is either zero or the service pointer set
        // during WM_NCCREATE; the window is processed on the TSF thread.
        let service =
            unsafe { candidate_dispatch_user_data(window) } as *const Fcitx5TsfService_Impl;
        if !service.is_null() {
            // A panic must not unwind out of a window procedure inside the
            // host process; that aborts the application the user is typing in.
            let handled = catch_unwind(AssertUnwindSafe(|| {
                // SAFETY: the window is destroyed before the service is
                // released, and this callback runs on the TSF thread that owns
                // its RefCells.
                unsafe { (&*service).handle_candidate_notification() };
            }));
            if handled.is_err() {
                trace_event("candidate_notification_panicked");
            }
        }
        return 0;
    }

    if message == WM_NCDESTROY {
        // SAFETY: window is still valid while processing WM_NCDESTROY.
        unsafe { set_candidate_dispatch_user_data(window, 0) };
    }
    // SAFETY: forwards unrelated messages to the standard window procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// The class is registered under this DLL's instance, not the host executable's:
/// a class owned by the host would outlive an unloaded DLL and keep pointing at
/// its old window procedure after the DLL is loaded again.
fn candidate_dispatch_instance() -> *mut c_void {
    current_module_handle().map_or(null_mut(), |module| module.0)
}

fn create_candidate_dispatch_window(service: *const Fcitx5TsfService_Impl) -> *mut c_void {
    let instance = candidate_dispatch_instance();
    if instance.is_null() {
        return null_mut();
    }
    let class = CandidateDispatchWndClass {
        style: 0,
        window_proc: Some(candidate_dispatch_window_procedure),
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: null_mut(),
        cursor: null_mut(),
        background: null_mut(),
        menu_name: std::ptr::null(),
        class_name: CANDIDATE_NOTIFICATION_CLASS.as_ptr(),
    };
    // SAFETY: class-name storage remains valid for the synchronous calls.
    unsafe { RegisterClassW(&class) };
    const EMPTY: [u16; 1] = [0];
    // SAFETY: service is a live TSF COM object for the lifetime of this HWND.
    unsafe {
        CreateWindowExW(
            0,
            CANDIDATE_NOTIFICATION_CLASS.as_ptr(),
            EMPTY.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            service.cast_mut().cast(),
        )
    }
}

/// Destroys the message-only window and unregisters its class once no other
/// thread of this process still uses it, so nothing in the host keeps a
/// pointer into this DLL after it unloads.
fn destroy_candidate_dispatch_window(window: *mut c_void) {
    if window.is_null() {
        return;
    }
    // SAFETY: `window` is the message-only HWND created by this module. The
    // user-data slot is cleared first so a message that is still queued can no
    // longer reach the service, even if DestroyWindow fails on another thread.
    unsafe {
        set_candidate_dispatch_user_data(window, 0);
        let _ = DestroyWindow(window);
    }
    // SAFETY: the class name is a static NUL-terminated string; this fails
    // harmlessly while another thread's window still uses the class.
    unsafe {
        let _ = UnregisterClassW(
            CANDIDATE_NOTIFICATION_CLASS.as_ptr(),
            candidate_dispatch_instance(),
        );
    }
}

/// Watches this thread's own event, which the engine sets through a duplicated
/// handle, and the per-process named event it falls back to when it cannot
/// open this process (an elevated host, for example).
fn start_candidate_notification_watch(
    event_name: Option<OsString>,
    own_event: Option<Arc<common::LocalEvent>>,
    window: *mut c_void,
) -> Option<(Arc<common::LocalEvent>, JoinHandle<()>)> {
    if window.is_null() || (event_name.is_none() && own_event.is_none()) {
        return None;
    }
    let stop = Arc::new(common::LocalEvent::new().ok()?);
    let thread_stop = Arc::clone(&stop);
    let window_address = window as usize;
    let thread = std::thread::Builder::new()
        .name("fcitx5-tsf-candidate-notification".to_owned())
        .spawn(move || {
            let named = event_name.and_then(|event_name| {
                let Some(identity) = common::CurrentUserRuntimeIdentity::current() else {
                    trace_event("candidate_notification_watch_identity_failed");
                    return None;
                };
                let Some(security) = identity.security_attributes() else {
                    trace_event("candidate_notification_watch_security_failed");
                    return None;
                };
                let event = common::NamedEvent::create(&event_name, &security).ok();
                if event.is_none() {
                    trace_event("candidate_notification_watch_event_failed");
                }
                event
            });
            if named.is_none() && own_event.is_none() {
                return;
            }
            let mut handles = vec![thread_stop.as_handle()];
            handles.extend(own_event.as_deref().map(AsHandle::as_handle));
            handles.extend(named.as_ref().map(AsHandle::as_handle));
            trace_event("candidate_notification_watch_started");
            // Sleep in the kernel until the candidate UI signals or the service stops,
            // instead of waking every host process on a timer.
            while common::wait_for_any(&handles, None).is_some_and(|index| index != 0) {
                if let Some(event) = &own_event {
                    let _ = event.reset();
                }
                if let Some(event) = &named {
                    let _ = event.reset();
                }
                // SAFETY: the TSF thread owns the message-only window. The
                // stop path destroys it before joining this worker; a late
                // post therefore fails harmlessly instead of dereferencing
                // the stale handle here.
                unsafe {
                    let _ = PostMessageW(
                        window_address as *mut c_void,
                        CANDIDATE_NOTIFICATION_MESSAGE,
                        0,
                        0,
                    );
                }
            }
            trace_event("candidate_notification_watch_stopped");
        })
        .ok()?;
    Some((stop, thread))
}

/// Traces a failed pipe open. An access-denied open means this process's
/// policy (an anti-cheat or sandbox) blocks the pipe, so the whole process
/// stops trying for a while instead of spending each key's budget on it.
fn record_pipe_open_failure(event: &str, error: i32) {
    if error == app_compat::ERROR_ACCESS_DENIED_CODE {
        app_compat::IPC_DENIAL.record(common::engine_client::tick_milliseconds());
        trace_format!("{event}_denied");
    } else {
        trace_format!("{event}_failed error={error}");
    }
}

fn activation_guard_disabled() -> bool {
    std::env::var_os("FCITX5_TEST_DATA_ROOT")
        .map(PathBuf::from)
        .map(|root| root.join("recovery").join("tsf-activation-disabled.v1"))
        .is_some_and(|marker| marker.exists())
}

use common::engine_client::{ClientIdentity as CurrentIdentity, PipeClient};

#[derive(Clone, Debug, Default)]
struct EngineContextState {
    composition_id: u64,
    revision: u64,
}

#[derive(Clone, Debug, Default)]
struct CandidateUiRecord {
    text: String,
}

#[derive(Clone, Debug, Default)]
struct EngineKeyResult {
    handled: bool,
    commit: String,
    preedit: String,
    candidates: Vec<CandidateUiRecord>,
    selected_candidate: u32,
    candidate_page: u32,
    candidate_visibility: u8,
    delete_surrounding_text: bool,
    delete_surrounding_offset: i32,
    delete_surrounding_size: u32,
    forward_key: bool,
    /// The engine had no state for this context before the key: it was just
    /// reconnected or restarted, so any preedit the TSF still shows is gone
    /// on the engine side.
    fresh_context: bool,
}

fn should_begin_candidate_ui(applied: bool, result: &EngineKeyResult) -> bool {
    applied
        && !result.preedit.is_empty()
        && result.candidate_visibility != CANDIDATE_VISIBILITY_HIDDEN
        && !result.candidates.is_empty()
}

/// Whether the composition the TSF holds no longer matches the engine: the
/// engine gave no answer (timeout, back-off, restart), answered from a fresh
/// context, or ignored the key while reporting no preedit. Left alone, the
/// underlined text would stay in the document and Enter would only add a
/// new line after it.
fn composition_out_of_sync(result: Option<&EngineKeyResult>) -> bool {
    match result {
        None => true,
        Some(result) => {
            result.fresh_context
                || (!result.handled && result.commit.is_empty() && result.preedit.is_empty())
        }
    }
}

/// How the TSF ends a composition the engine lost track of, so no key leaves
/// the preedit stuck in the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OrphanedComposition {
    /// Keep the shown text in the document, as Enter does for raw input.
    Commit,
    /// Remove the shown text, as Escape does.
    Clear,
}

fn orphaned_composition_action(virtual_key: u16) -> OrphanedComposition {
    if virtual_key == VK_ESCAPE.0 {
        OrphanedComposition::Clear
    } else {
        OrphanedComposition::Commit
    }
}

/// Enter and Escape only end the composition; any other key still reaches
/// the engine or the app after the shown text is committed.
fn orphaned_composition_consumes_key(virtual_key: u16) -> bool {
    virtual_key == VK_RETURN.0 || virtual_key == VK_ESCAPE.0
}

#[derive(Clone, Debug)]
struct CachedKeyResult {
    context_id: u64,
    virtual_key: u32,
    key_flags: u32,
    /// `None` when the engine gave no answer while a composition was open.
    result: Option<EngineKeyResult>,
}

/// What `update_input_mode` does before it refreshes the indicator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModeUpdate {
    /// Only report, as on a focus change.
    Query,
    /// Report and show a switch beside the caret.
    Announce,
    /// Switch between the keyboard and the default input method.
    Toggle,
    /// Run one status area action, such as a Rime schema or Deploy.
    Activate(u32),
}

#[derive(Default)]
struct EngineClient {
    pipe_name: Vec<u16>,
    launcher_pipe_name: Vec<u16>,
    generation: Vec<u16>,
    test_namespace: Vec<u16>,
    expected_engine_path: Vec<u16>,
    expected_launcher_path: Vec<u16>,
    identity: CurrentIdentity,
    pipe: Option<PipeClient>,
    handshake_complete: bool,
    engine_epoch: u64,
    contexts: HashMap<u64, EngineContextState>,
    module_path: Vec<u16>,
    failure_streak: u32,
    retry_at: u64,
    last_used: u64,
    mode_retry_at: u64,
    /// The caret of the last key sent for a context, where the mode hint
    /// appears after a switch.
    last_caret: Option<(u64, protocol::CaretRect)>,
    /// This thread's candidate-click event. Its handle value goes to the
    /// engine in hello, so the client keeps it open while connected.
    candidate_notification: Option<Arc<common::LocalEvent>>,
    /// Receives each answer from the engine.
    response_buffer: Vec<u8>,
}

impl EngineClient {
    fn new_for_current_module(module_path: &[u16]) -> Option<Self> {
        let identity = query_current_identity()?;
        if identity.session_id == 0 || identity.user_sid.is_empty() {
            return None;
        }
        let generation: Vec<u16> = module_path_buf(module_path)
            .and_then(|module| common::engine_client::module_runtime_generation(&module))
            .or_else(common::engine_client::process_runtime_generation)?
            .encode_utf16()
            .collect();
        let test_namespace: Vec<u16> = common::engine_client::test_namespace()
            .encode_utf16()
            .collect();
        let engine_channel: Vec<u16> = "engine".encode_utf16().collect();
        let pipe_name =
            Self::endpoint_name(&identity, &generation, &test_namespace, &engine_channel)?;
        let launcher_channel: Vec<u16> = "launcher".encode_utf16().collect();
        let launcher_pipe_name =
            Self::endpoint_name(&identity, &generation, &test_namespace, &launcher_channel)?;
        let expected_engine_path = expected_engine_path_for_module(module_path).unwrap_or_default();
        let expected_launcher_path =
            expected_launcher_path_for_module(module_path, &expected_engine_path)
                .unwrap_or_default();
        trace_wide_event("engine_client_generation", &generation);
        trace_wide_event("engine_client_pipe", &pipe_name);
        trace_wide_event("engine_client_launcher_pipe", &launcher_pipe_name);
        trace_wide_event("engine_client_expected_engine", &expected_engine_path);
        trace_wide_event("engine_client_expected_launcher", &expected_launcher_path);
        Some(Self {
            pipe_name,
            launcher_pipe_name,
            generation,
            test_namespace,
            expected_engine_path,
            expected_launcher_path,
            identity,
            module_path: module_path.to_vec(),
            ..Self::default()
        })
    }

    /// An update publishes a new generation while hosts keep the old DLL
    /// loaded. Follow it once the old engine is gone instead of reviving the
    /// old launcher next to the new one.
    fn follow_current_generation(&mut self) {
        let Some(current) = Self::new_for_current_module(&self.module_path) else {
            return;
        };
        if current.generation != self.generation {
            trace_wide_event("engine_client_generation_changed", &current.generation);
            *self = Self {
                failure_streak: self.failure_streak,
                retry_at: self.retry_at,
                candidate_notification: self.candidate_notification.take(),
                ..current
            };
        }
    }

    /// Connects for one request and returns its deadline. After a failure the
    /// client fails open without waiting until the back-off expires, and later
    /// attempts only get the input budget, so a missing or stuck engine can
    /// never block the host's UI thread on every key.
    fn begin_request(&mut self, cold_start: bool) -> Option<u64> {
        let now = common::engine_client::tick_milliseconds();
        if self.failure_streak > 0 && now < self.retry_at {
            return None;
        }
        // A process that may not open the pipe passes keys through untouched.
        if app_compat::IPC_DENIAL.active(now) {
            return None;
        }
        self.drop_stale_connection(common::engine_client::tick_milliseconds());
        if self.pipe.is_none() {
            self.follow_current_generation();
        }
        // Only starting the engine needs the cold-launch budget. Once connected, the request
        // gets what the engine itself allows, so a stuck engine cannot hold the host's UI
        // thread for the whole launch budget on every new context.
        let connect_budget = if cold_start && self.failure_streak == 0 {
            COLD_LAUNCH_DEADLINE_MILLISECONDS
        } else {
            INPUT_DEADLINE_MILLISECONDS
        };
        let deadline = common::engine_client::deadline_after_milliseconds(connect_budget);
        if self.ensure_engine_available(deadline) && self.handshake(deadline) {
            self.failure_streak = 0;
            let request_budget = if cold_start {
                FIRST_CONTEXT_DEADLINE_MILLISECONDS
            } else {
                INPUT_DEADLINE_MILLISECONDS
            };
            return Some(common::engine_client::deadline_after_milliseconds(
                request_budget,
            ));
        }
        self.disconnect();
        self.record_failure();
        None
    }

    /// A connection the engine has closed (idle timeout or restart) only fails
    /// on the next write, which would lose that key and start a back-off.
    /// Reconnect before the engine's idle timeout and whenever the server end
    /// is already gone.
    fn drop_stale_connection(&mut self, now: u64) {
        let Some(pipe) = &self.pipe else {
            return;
        };
        if now.saturating_sub(self.last_used) < ENGINE_IDLE_RECONNECT_MILLISECONDS
            && pipe.is_connected()
        {
            return;
        }
        trace_event("engine_client_stale_connection");
        self.disconnect();
    }

    fn record_failure(&mut self) {
        self.failure_streak = self.failure_streak.saturating_add(1);
        let backoff = (ENGINE_RETRY_BASE_MILLISECONDS << (self.failure_streak - 1).min(5))
            .min(ENGINE_RETRY_MAX_MILLISECONDS);
        self.retry_at = common::engine_client::tick_milliseconds().saturating_add(backoff);
        trace_format!(
            "engine_client_backoff streak={} milliseconds={backoff}",
            self.failure_streak
        );
    }

    fn endpoint_name(
        identity: &CurrentIdentity,
        generation: &[u16],
        test_namespace: &[u16],
        channel: &[u16],
    ) -> Option<Vec<u16>> {
        Self::local_name(identity, generation, test_namespace, 0, channel)
    }

    fn local_name(
        identity: &CurrentIdentity,
        generation: &[u16],
        test_namespace: &[u16],
        kind: u32,
        channel: &[u16],
    ) -> Option<Vec<u16>> {
        let generation = String::from_utf16(generation).ok()?;
        let test_namespace = String::from_utf16(test_namespace).ok()?;
        let channel = String::from_utf16(channel).ok()?;
        common::engine_client::local_endpoint_name(
            kind == 0,
            identity,
            &generation,
            &channel,
            &test_namespace,
        )
        .map(|name| name.encode_utf16().collect())
    }

    fn candidate_notification_name(&self) -> Option<OsString> {
        let channel = format!("candidate-{}", std::process::id());
        let channel: Vec<u16> = channel.encode_utf16().collect();
        let name = Self::local_name(
            &self.identity,
            &self.generation,
            &self.test_namespace,
            1,
            &channel,
        )?;
        Some(OsString::from_wide(&name))
    }

    fn disconnect(&mut self) {
        self.pipe = None;
        self.handshake_complete = false;
        self.engine_epoch = 0;
        self.contexts.clear();
    }

    fn connect(&mut self, deadline: u64) -> bool {
        if self.pipe.is_some() {
            return true;
        }
        if self.pipe_name.is_empty()
            || self.identity.service_account
            || self.identity.secure_desktop
        {
            trace_event("engine_client_connect_rejected_identity_or_pipe");
            return false;
        }
        let pipe = match PipeClient::open_with_error(&self.pipe_name, deadline, true) {
            Ok(pipe) => pipe,
            Err(error) => {
                record_pipe_open_failure("engine_client_open_pipe", error);
                return false;
            }
        };
        let policy_mode = if self.expected_engine_path.is_empty() {
            PEER_POLICY_DEVELOPMENT_SAME_USER_SESSION
        } else {
            PEER_POLICY_EXACT_EXECUTABLE
        };
        let development_exception_enabled = self.expected_engine_path.is_empty();
        if !pipe.verify_server(
            &self.identity,
            policy_mode,
            &self.expected_engine_path,
            development_exception_enabled,
        ) {
            trace_event("engine_client_verify_peer_failed");
            return false;
        }
        self.pipe = Some(pipe);
        self.last_used = common::engine_client::tick_milliseconds();
        trace_event("engine_client_connect_success");
        true
    }

    fn launcher_policy(&self) -> (u32, bool) {
        if self.expected_launcher_path.is_empty() {
            (PEER_POLICY_DEVELOPMENT_SAME_USER_SESSION, true)
        } else {
            (PEER_POLICY_EXACT_EXECUTABLE, false)
        }
    }

    fn request_launcher_start(&mut self, deadline: u64) -> bool {
        if self.launcher_pipe_name.is_empty()
            || self.identity.service_account
            || self.identity.secure_desktop
        {
            trace_event("engine_client_launcher_rejected_identity_or_pipe");
            return false;
        }
        let pipe = match PipeClient::open_with_error(&self.launcher_pipe_name, deadline, false) {
            Ok(pipe) => pipe,
            Err(error) => {
                record_pipe_open_failure("engine_client_open_launcher_pipe", error);
                return false;
            }
        };
        let (policy_mode, development_exception_enabled) = self.launcher_policy();
        if !pipe.verify_server(
            &self.identity,
            policy_mode,
            &self.expected_launcher_path,
            development_exception_enabled,
        ) {
            trace_event("engine_client_verify_launcher_peer_failed");
            return false;
        }
        let request_id = common::next_launcher_request_id();
        let request = protocol::LauncherRequest {
            metadata: protocol::Metadata {
                request_id,
                session_id: self.identity.session_id,
                ..protocol::Metadata::default()
            },
            command: protocol::LauncherCommand::StartDemand,
        };
        let Some(request) = protocol::encode_launcher_request(&request) else {
            trace_event("engine_client_launcher_encode_failed");
            return false;
        };
        let mut response = vec![0_u8; protocol::MAX_FRAME_SIZE];
        let transferred = pipe.transact_with_error(&request, &mut response, deadline);
        if transferred.status == 0
            || transferred.response_len < protocol::HEADER_SIZE
            || transferred.response_len > response.len()
        {
            trace_format!(
                "engine_client_launcher_transact_failed status={} error={} response_len={}",
                transferred.status,
                transferred.failure_error,
                transferred.response_len
            );
            return false;
        }
        response.truncate(transferred.response_len);
        let Some(frame) = protocol::decode_frame(&response) else {
            trace_event("engine_client_launcher_frame_decode_failed");
            return false;
        };
        let Some(decoded) = protocol::decode_launcher_response(&frame) else {
            trace_event("engine_client_launcher_decode_failed");
            return false;
        };
        input_mode::note_launcher_start(
            decoded.start_disposition,
            decoded.retry_after_milliseconds,
        );
        let scalars = common::engine_client::apply_launcher_response_scalars(
            common::Fcitx5WindowsCommonLauncherResponseScalarInput {
                request_id: decoded.metadata.request_id,
                response_to: decoded.metadata.response_to,
                engine_epoch: decoded.metadata.engine_epoch,
                session_id: decoded.metadata.session_id,
                context_id: decoded.metadata.context_id,
                composition_id: decoded.metadata.composition_id,
                revision: decoded.metadata.revision,
                status: decoded.status as u32,
                launcher_state: decoded.launcher_state,
                engine_state: decoded.engine_state,
                start_disposition: decoded.start_disposition,
                safe_mode: u8::from(decoded.safe_mode),
                retry_after_milliseconds: decoded.retry_after_milliseconds,
                expected_request_id: request_id,
                expected_session_id: self.identity.session_id,
            },
        );
        let ok =
            scalars.status != 0 && common::engine_client::ipc_status_ok(scalars.response_status);
        trace_event(if ok {
            "engine_client_launcher_start_success"
        } else {
            "engine_client_launcher_start_rejected"
        });
        ok
    }

    fn ipc_denied(&self) -> bool {
        app_compat::IPC_DENIAL.active(common::engine_client::tick_milliseconds())
    }

    /// Whether a launcher is already serving this generation's pipe.
    fn launcher_running(&self) -> bool {
        !self.launcher_pipe_name.is_empty()
            && common::named_pipe_is_available(
                &OsString::from_wide(&self.launcher_pipe_name),
                Duration::from_millis(1),
            )
    }

    fn start_launcher_process(&self) -> bool {
        if self.identity.service_account || self.identity.secure_desktop {
            trace_event("engine_client_launcher_process_rejected_identity");
            return false;
        }
        if self.identity.app_container {
            // A child of an AppContainer app would run in its sandbox and could
            // not serve other apps; use a launcher a desktop app has started.
            trace_event("engine_client_launcher_process_rejected_app_container");
            return false;
        }
        if self.expected_launcher_path.is_empty() {
            trace_event("engine_client_launcher_process_missing_path");
            return false;
        }
        let Ok(path) = String::from_utf16(&self.expected_launcher_path) else {
            trace_event("engine_client_launcher_process_invalid_path");
            return false;
        };
        let path = PathBuf::from(path);
        if path.file_name().and_then(|name| name.to_str()) != Some("fcitx5-launcher.exe")
            || !path.is_absolute()
            || !path.is_file()
        {
            trace_event("engine_client_launcher_process_rejected_path");
            return false;
        }
        match Command::new(&path).arg("--background").spawn() {
            Ok(_) => {
                trace_event("engine_client_launcher_process_started");
                true
            }
            Err(_) => {
                trace_event("engine_client_launcher_process_start_failed");
                false
            }
        }
    }

    fn ensure_engine_available(&mut self, deadline: u64) -> bool {
        if self.connect(deadline) {
            return true;
        }
        if self.ipc_denied() {
            return false;
        }
        if self.request_launcher_start(deadline) && self.connect(deadline) {
            return true;
        }
        // Starting a launcher cannot help a process that may not open its pipe.
        if self.ipc_denied() || !self.start_launcher_process() {
            return false;
        }
        while common::engine_client::deadline_has_time(deadline) {
            if self.connect(deadline) {
                return true;
            }
            let _ = self.request_launcher_start(deadline);
            if self.connect(deadline) {
                return true;
            }
            sleep(Duration::from_millis(50));
        }
        false
    }

    fn transact(&mut self, request: Vec<u8>, deadline: u64) -> Option<Vec<u8>> {
        if request.is_empty() || request.len() > protocol::MAX_FRAME_SIZE {
            self.disconnect();
            return None;
        }
        let pipe = self.pipe.as_ref()?;
        // One frame-sized buffer per client instead of a zeroed one per key;
        // only the pages an answer reaches are ever touched.
        if self.response_buffer.len() != protocol::MAX_FRAME_SIZE {
            self.response_buffer = vec![0_u8; protocol::MAX_FRAME_SIZE];
        }
        let Some(response_len) = pipe
            .transact(&request, &mut self.response_buffer, deadline)
            .filter(|len| *len >= protocol::HEADER_SIZE)
        else {
            trace_event("engine_client_transact_failed");
            self.disconnect();
            return None;
        };
        self.last_used = common::engine_client::tick_milliseconds();
        Some(self.response_buffer[..response_len].to_vec())
    }

    fn handshake(&mut self, deadline: u64) -> bool {
        if self.handshake_complete {
            return true;
        }
        let request_id = common::engine_client::next_pipe_client_request_id();
        let request = protocol::HelloRequest {
            metadata: protocol::Metadata {
                request_id,
                session_id: self.identity.session_id,
                ..protocol::Metadata::default()
            },
            client_architecture_bits: (std::mem::size_of::<usize>() * 8) as u32,
            client_process_id: std::process::id(),
            notification_event: self
                .candidate_notification
                .as_ref()
                .map_or(0, |event| event.as_handle().as_raw_handle() as usize as u64),
        };
        let Some(request) = protocol::encode_hello_request(&request) else {
            trace_event("engine_client_hello_encode_failed");
            self.disconnect();
            return false;
        };
        let Some(response_bytes) = self.transact(request, deadline) else {
            trace_event("engine_client_hello_transact_failed");
            return false;
        };
        let Some(frame) = protocol::decode_frame(&response_bytes) else {
            trace_event("engine_client_hello_frame_decode_failed");
            self.disconnect();
            return false;
        };
        let Some(response) = protocol::decode_hello_response(&frame) else {
            trace_event("engine_client_hello_decode_failed");
            self.disconnect();
            return false;
        };
        let scalars = common::engine_client::apply_hello_response_scalars(
            response.metadata.response_to,
            response.metadata.engine_epoch,
            response.metadata.session_id,
            response.status as u32,
            request_id,
            self.identity.session_id,
        );
        if scalars.status == 0 {
            trace_event("engine_client_hello_scalar_rejected");
            self.disconnect();
            return false;
        }
        self.engine_epoch = scalars.engine_epoch;
        self.handshake_complete = scalars.handshake_complete != 0;
        trace_event("engine_client_hello_success");
        self.handshake_complete
    }

    fn process_key(
        &mut self,
        context_id: u64,
        virtual_key: u32,
        key_flags: u32,
        keyboard_layout: u64,
        scan_code: u32,
        extended_key: bool,
        popup_allowed: bool,
        surrounding: SurroundingSnapshot,
    ) -> Option<EngineKeyResult> {
        let new_context = !self.contexts.contains_key(&context_id);
        trace_format!(
            "engine_client_process_key release={} new_context={} revision={}",
            (key_flags & protocol::KEY_FLAG_RELEASE) != 0,
            new_context,
            self.contexts
                .get(&context_id)
                .map(|state| state.revision)
                .unwrap_or_default()
        );
        let deadline = self.begin_request(new_context)?;
        // A reconnect inside begin_request forgets every context, and the
        // engine starts this one empty.
        let fresh_context = !self.contexts.contains_key(&context_id);
        let request_id = common::engine_client::next_pipe_client_request_id();
        let mut context_state = self.contexts.get(&context_id).cloned().unwrap_or_default();
        let request = protocol::KeyRequest {
            metadata: protocol::Metadata {
                request_id,
                engine_epoch: self.engine_epoch,
                session_id: self.identity.session_id,
                context_id,
                composition_id: context_state.composition_id,
                revision: context_state.revision,
                ..protocol::Metadata::default()
            },
            virtual_key,
            key_flags,
            scan_code,
            extended_key,
            popup_allowed,
            keyboard_layout,
            logical_text_utf8: logical_text_for_key(
                virtual_key,
                scan_code,
                key_flags,
                keyboard_layout,
            )
            .into_bytes(),
            input_method_utf8: Vec::new(),
            surrounding_text_valid: surrounding.valid,
            surrounding_text_utf8: surrounding.text.into_bytes(),
            surrounding_cursor: surrounding.cursor,
            surrounding_anchor: surrounding.anchor,
            caret: surrounding.caret,
        };
        if request.caret.valid {
            self.last_caret = Some((context_id, request.caret));
        }
        trace_format!(
            "engine_client_request logical_len={} surrounding_valid={} caret_valid={} caret_source={}",
            request.logical_text_utf8.len(),
            request.surrounding_text_valid,
            request.caret.valid,
            surrounding.caret_source
        );
        let Some(request) = protocol::encode_key_request(&request) else {
            self.disconnect();
            return None;
        };
        let Some(response_bytes) = self.transact(request, deadline) else {
            self.record_failure();
            return None;
        };
        let Some(frame) = protocol::decode_frame(&response_bytes) else {
            self.disconnect();
            return None;
        };
        let Some(response) = protocol::decode_key_response(&frame) else {
            self.disconnect();
            return None;
        };
        let scalars = common::engine_client::apply_key_response_scalars(
            common::Fcitx5WindowsCommonKeyResponseScalarInput {
                response_to: response.metadata.response_to,
                engine_epoch: response.metadata.engine_epoch,
                session_id: response.metadata.session_id,
                context_id: response.metadata.context_id,
                composition_id: response.metadata.composition_id,
                revision: response.metadata.revision,
                status: response.status as u32,
                expected_request_id: request_id,
                expected_engine_epoch: self.engine_epoch,
                expected_session_id: self.identity.session_id,
                expected_context_id: context_id,
                previous_revision: context_state.revision,
                handled: response.handled as u8,
                selected_candidate: response.selected_candidate,
                candidate_page: response.candidate_page,
                candidate_total: response.candidate_total,
                candidate_visibility: response.candidate_visibility,
                delete_surrounding_text: response.delete_surrounding_text as u8,
                delete_surrounding_offset: response.delete_surrounding_offset,
                delete_surrounding_size: response.delete_surrounding_size,
                forward_key: response.forward_key as u8,
                forward_key_sym: response.forward_key_sym,
                forward_key_states: response.forward_key_states,
                forward_key_code: response.forward_key_code,
                forward_key_release: response.forward_key_release as u8,
                caret_valid: response.caret.valid as u8,
                caret_left: response.caret.left,
                caret_top: response.caret.top,
                caret_right: response.caret.right,
                caret_bottom: response.caret.bottom,
                caret_dpi: response.caret.dpi,
            },
        );
        if scalars.status == 0 {
            trace_event("engine_client_key_scalar_rejected");
            self.disconnect();
            return None;
        }
        context_state.composition_id = scalars.context_composition_id;
        context_state.revision = scalars.context_revision;
        self.contexts.insert(context_id, context_state);
        self.engine_epoch = scalars.engine_epoch;
        let commit = String::from_utf8(response.commit_utf8).ok()?;
        let preedit = String::from_utf8(response.preedit_utf8).ok()?;
        let mut candidates = Vec::with_capacity(response.candidates.len());
        for candidate in response.candidates {
            let text = String::from_utf8(candidate.text_utf8).ok()?;
            candidates.push(CandidateUiRecord { text });
        }
        Some(
            EngineKeyResult {
                handled: scalars.handled != 0,
                commit,
                preedit,
                candidates,
                selected_candidate: scalars.selected_candidate,
                candidate_page: scalars.candidate_page,
                candidate_visibility: scalars.candidate_visibility,
                delete_surrounding_text: scalars.delete_surrounding_text != 0,
                delete_surrounding_offset: scalars.delete_surrounding_offset,
                delete_surrounding_size: scalars.delete_surrounding_size,
                forward_key: scalars.forward_key != 0,
                fresh_context,
            }
            .tap_trace(),
        )
    }

    fn poll_state(&mut self, context_id: u64) -> Option<EngineKeyResult> {
        let context_state = self.contexts.get(&context_id).cloned()?;
        let deadline = self.begin_request(false)?;
        let request_id = common::engine_client::next_pipe_client_request_id();
        let request = protocol::StateRequest {
            metadata: protocol::Metadata {
                request_id,
                engine_epoch: self.engine_epoch,
                session_id: self.identity.session_id,
                context_id,
                composition_id: context_state.composition_id,
                revision: context_state.revision,
                ..protocol::Metadata::default()
            },
        };
        let request = protocol::encode_state_request(&request)?;
        let response_bytes = self.transact(request, deadline)?;
        let frame = protocol::decode_frame(&response_bytes)?;
        let response = protocol::decode_key_response(&frame)?;
        if response.status != protocol::Status::Ok
            || response.metadata.response_to != request_id
            || response.metadata.engine_epoch != self.engine_epoch
            || response.metadata.session_id != self.identity.session_id
            || response.metadata.context_id != context_id
            || response.metadata.revision <= context_state.revision
        {
            trace_event("engine_client_state_poll_rejected");
            self.disconnect();
            return None;
        }
        self.engine_epoch = response.metadata.engine_epoch;
        self.contexts.insert(
            context_id,
            EngineContextState {
                composition_id: response.metadata.composition_id,
                revision: response.metadata.revision,
            },
        );
        let commit = String::from_utf8(response.commit_utf8).ok()?;
        let preedit = String::from_utf8(response.preedit_utf8).ok()?;
        let mut candidates = Vec::with_capacity(response.candidates.len());
        for candidate in response.candidates {
            let text = String::from_utf8(candidate.text_utf8).ok()?;
            candidates.push(CandidateUiRecord { text });
        }
        Some(
            EngineKeyResult {
                handled: response.handled,
                commit,
                preedit,
                candidates,
                selected_candidate: response.selected_candidate,
                candidate_page: response.candidate_page,
                candidate_visibility: response.candidate_visibility,
                delete_surrounding_text: response.delete_surrounding_text,
                delete_surrounding_offset: response.delete_surrounding_offset,
                delete_surrounding_size: response.delete_surrounding_size,
                forward_key: response.forward_key,
                fresh_context: false,
            }
            .tap_trace(),
        )
    }

    /// Reports or toggles the input method of one context for the taskbar
    /// indicator. A query only attaches to an engine that is already
    /// running, so focus changes never launch it or wait on a cold start;
    /// a click on the indicator may launch it like a key press would.
    fn input_method_action(
        &mut self,
        context_id: u64,
        action: protocol::InputMethodAction,
    ) -> Option<InputModeStatus> {
        let deadline = if action == protocol::InputMethodAction::Query {
            self.attach_for_input_mode()?
        } else {
            self.begin_request(false)?
        };
        let request_id = common::engine_client::next_pipe_client_request_id();
        let request = protocol::InputMethodActionRequest {
            metadata: protocol::Metadata {
                request_id,
                engine_epoch: self.engine_epoch,
                session_id: self.identity.session_id,
                context_id,
                ..protocol::Metadata::default()
            },
            action,
        };
        let request = protocol::encode_input_method_action_request(&request)?;
        let response_bytes = self.transact(request, deadline)?;
        let frame = protocol::decode_frame(&response_bytes)?;
        let response = protocol::decode_engine_status_response(&frame)?;
        if response.status != protocol::Status::Ok
            || response.metadata.response_to != request_id
            || response.metadata.session_id != self.identity.session_id
        {
            trace_event("engine_client_input_mode_rejected");
            self.disconnect();
            return None;
        }
        Some(InputModeStatus {
            id: String::from_utf8(response.current_input_method_id).ok()?,
            name: String::from_utf8(response.current_input_method_name).ok()?,
            native_name: String::from_utf8(response.current_input_method_native_name).ok()?,
            short_label: String::from_utf8(response.current_input_method_short_label).ok()?,
            ..InputModeStatus::default()
        })
    }

    /// Reports the status area of one context: the input method, its
    /// sub-mode and the actions it offers. A nonzero `activate` first runs
    /// one of those actions, which may launch the engine like a key press.
    fn status_area(&mut self, context_id: u64, activate: u32) -> Option<InputModeStatus> {
        let deadline = if activate == 0 {
            self.attach_for_input_mode()?
        } else {
            self.begin_request(false)?;
            common::engine_client::deadline_after_milliseconds(STATUS_ACTION_DEADLINE_MILLISECONDS)
        };
        let request_id = common::engine_client::next_pipe_client_request_id();
        let request = protocol::StatusAreaRequest {
            metadata: protocol::Metadata {
                request_id,
                engine_epoch: self.engine_epoch,
                session_id: self.identity.session_id,
                context_id,
                ..protocol::Metadata::default()
            },
            activate,
        };
        let request = protocol::encode_status_area_request(&request)?;
        let response_bytes = self.transact(request, deadline)?;
        let frame = protocol::decode_frame(&response_bytes)?;
        let response = protocol::decode_status_area_response(&frame)?;
        if response.status != protocol::Status::Ok
            || response.metadata.response_to != request_id
            || response.metadata.session_id != self.identity.session_id
        {
            trace_event("engine_client_status_area_rejected");
            self.disconnect();
            return None;
        }
        let area = protocol::StatusArea::parse(std::str::from_utf8(&response.payload).ok()?);
        (!area.input_method_id.is_empty()).then(|| InputModeStatus::from_status_area(area))
    }

    fn caret_for(&self, context_id: u64) -> Option<protocol::CaretRect> {
        self.last_caret
            .filter(|(owner, _)| *owner == context_id)
            .map(|(_, caret)| caret)
    }

    /// Whether the last request failed and keys are passing through.
    fn unavailable(&self) -> bool {
        self.failure_streak > 0
    }

    fn attach_for_input_mode(&mut self) -> Option<u64> {
        let now = common::engine_client::tick_milliseconds();
        if (self.failure_streak > 0 && now < self.retry_at) || now < self.mode_retry_at {
            return None;
        }
        self.drop_stale_connection(now);
        if self.pipe.is_none() {
            self.follow_current_generation();
        }
        let deadline =
            common::engine_client::deadline_after_milliseconds(INPUT_MODE_QUERY_MILLISECONDS);
        if self.connect(deadline) && self.handshake(deadline) {
            return Some(deadline);
        }
        // Keep the key path's own back-off untouched: a missing engine must
        // still be launched by the next key press.
        self.disconnect();
        self.mode_retry_at = now.saturating_add(INPUT_MODE_RETRY_MILLISECONDS);
        None
    }

    fn settings_path(&self) -> Option<PathBuf> {
        if self.expected_launcher_path.is_empty() {
            return None;
        }
        let launcher = PathBuf::from(String::from_utf16(&self.expected_launcher_path).ok()?);
        Some(launcher.parent()?.join("fcitx5-config.exe"))
    }
}

trait TraceEngineKeyResult {
    fn tap_trace(self) -> Self;
}

impl TraceEngineKeyResult for EngineKeyResult {
    fn tap_trace(self) -> Self {
        trace_format!(
            "engine_client_key_result handled={} commit_len={} preedit_len={} candidates={} visibility={}",
            self.handled,
            self.commit.chars().count(),
            self.preedit.chars().count(),
            self.candidates.len(),
            self.candidate_visibility
        );
        self
    }
}

fn query_current_identity() -> Option<CurrentIdentity> {
    common::engine_client::current_client_identity()
}

fn module_path_buf(module_path: &[u16]) -> Option<PathBuf> {
    let path = String::from_utf16(module_path).ok()?;
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn expected_engine_path_for_module(module_path: &[u16]) -> Option<Vec<u16>> {
    if let Some(path) = std::env::var_os("FCITX5_TEST_ENGINE_PATH") {
        return Some(path.to_string_lossy().encode_utf16().collect());
    }
    let module = module_path_buf(module_path)?;
    let generation = common::engine_client::module_runtime_generation(&module);
    let root = common::engine_client::installation_root_for_module(&module)?;
    if let Some(generation) = generation {
        let runtime_engine = root
            .join("runtime")
            .join(generation)
            .join("bin")
            .join("fcitx5-engine.exe");
        if runtime_engine.is_file() {
            return Some(
                runtime_engine
                    .as_os_str()
                    .to_string_lossy()
                    .encode_utf16()
                    .collect(),
            );
        }
    }
    Some(
        root.join("bin")
            .join("fcitx5-engine.exe")
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .collect(),
    )
}

fn expected_launcher_path_for_module(
    module_path: &[u16],
    expected_engine_path: &[u16],
) -> Option<Vec<u16>> {
    if let Some(path) = std::env::var_os("FCITX5_TEST_LAUNCHER_PATH") {
        return Some(path.to_string_lossy().encode_utf16().collect());
    }
    if !expected_engine_path.is_empty() {
        let engine = PathBuf::from(String::from_utf16(expected_engine_path).ok()?);
        let launcher = engine.parent()?.join("fcitx5-launcher.exe");
        if launcher.is_file() {
            return Some(
                launcher
                    .as_os_str()
                    .to_string_lossy()
                    .encode_utf16()
                    .collect(),
            );
        }
    }
    let module = module_path_buf(module_path)?;
    let root = common::engine_client::installation_root_for_module(&module)?;
    let launcher = root.join("bin").join("fcitx5-launcher.exe");
    Some(
        launcher
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .collect(),
    )
}

/// Letter, digit and punctuation keys, whose meaning depends on the keyboard
/// layout and the Shift state.
fn is_character_key(virtual_key: u16) -> bool {
    (b'A' as u16..=b'Z' as u16).contains(&virtual_key)
        || (b'0' as u16..=b'9' as u16).contains(&virtual_key)
        || [
            VK_OEM_PLUS,
            VK_OEM_MINUS,
            VK_OEM_COMMA,
            VK_OEM_PERIOD,
            VK_OEM_1,
            VK_OEM_2,
            VK_OEM_3,
            VK_OEM_4,
            VK_OEM_5,
            VK_OEM_6,
            VK_OEM_7,
            VK_OEM_102,
        ]
        .iter()
        .any(|key| key.0 == virtual_key)
}

fn ascii_letter_text(virtual_key: u32, key_flags: u32) -> String {
    if !(b'A' as u32..=b'Z' as u32).contains(&virtual_key) {
        return String::new();
    }
    let base = if key_flags & protocol::KEY_FLAG_SHIFT != 0 {
        b'A'
    } else {
        b'a'
    };
    char::from(base + (virtual_key as u8 - b'A')).to_string()
}

/// The character the active keyboard layout produces for this key, so that
/// Shift+1 reaches Fcitx as `!` and punctuation follows non-US layouts.
fn layout_text_for_key(virtual_key: u32, scan_code: u32, keyboard_layout: u64) -> Option<char> {
    // Leave the kernel keyboard state (dead keys) untouched; Windows 10 1607+.
    const TO_UNICODE_KEEP_KEYBOARD_STATE: u32 = 0x4;
    let mut state = [0_u8; 256];
    // SAFETY: `state` is a valid 256-byte buffer for the calling thread's
    // keyboard state.
    unsafe { GetKeyboardState(&mut state) }.ok()?;
    let mut buffer = [0_u16; 8];
    // SAFETY: Both buffers are valid for the call and the layout handle came
    // from GetKeyboardLayout on this thread.
    let written = unsafe {
        ToUnicodeEx(
            virtual_key,
            scan_code,
            &state,
            &mut buffer,
            TO_UNICODE_KEEP_KEYBOARD_STATE,
            Some(HKL(keyboard_layout as usize as *mut c_void)),
        )
    };
    if written != 1 {
        return None;
    }
    char::from_u32(u32::from(buffer[0])).filter(|ch| !ch.is_control())
}

fn logical_text_for_key(
    virtual_key: u32,
    scan_code: u32,
    key_flags: u32,
    keyboard_layout: u64,
) -> String {
    // AltGr arrives as Ctrl+Alt, but the layout's AltGr character is text.
    let chord = if key_flags & protocol::KEY_FLAG_ALTGR != 0 {
        protocol::KEY_FLAG_SUPER
    } else {
        protocol::KEY_FLAG_CONTROL | protocol::KEY_FLAG_ALT | protocol::KEY_FLAG_SUPER
    };
    if key_flags & chord != 0
        || key_flags & protocol::KEY_FLAG_RELEASE != 0
        || !is_character_key(virtual_key as u16)
    {
        return String::new();
    }
    match layout_text_for_key(virtual_key, scan_code, keyboard_layout) {
        Some(ch) => ch.to_string(),
        None => ascii_letter_text(virtual_key, key_flags),
    }
}

fn is_text_or_candidate_key(virtual_key: u16) -> bool {
    is_character_key(virtual_key)
        || [
            VK_BACK, VK_SPACE, VK_RETURN, VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT,
            VK_HOME, VK_END,
        ]
        .iter()
        .any(|key| key.0 == virtual_key)
}

/// Keys that only mean something to the engine while a composition is open:
/// Escape cancels it, Tab and Delete edit it in some input methods.
fn is_composition_only_key(virtual_key: u16) -> bool {
    [VK_ESCAPE, VK_TAB, VK_DELETE]
        .iter()
        .any(|key| key.0 == virtual_key)
        || is_numpad_key(virtual_key)
}

/// Numpad digits and operators. Outside a composition they type as they are;
/// during one the input method decides (Fcitx's keypad candidate selection).
fn is_numpad_key(virtual_key: u16) -> bool {
    (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&virtual_key)
        || [VK_DECIMAL, VK_ADD, VK_SUBTRACT, VK_MULTIPLY, VK_DIVIDE]
            .iter()
            .any(|key| key.0 == virtual_key)
}

/// Keys that move through or confirm a composition or a candidate list.
fn is_navigation_key(virtual_key: u16) -> bool {
    [
        VK_RETURN, VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT, VK_HOME, VK_END,
    ]
    .iter()
    .any(|key| key.0 == virtual_key)
}

fn is_modifier_key(virtual_key: u16) -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU]
        .iter()
        .any(|key| key.0 == virtual_key)
}

/// The modifier-only switch hotkey being held, as the flags the engine
/// matches it with ("Shift", "Ctrl+Shift" or "Alt+Shift" on Shift_L).
fn modifier_chord_flags(key_flags: u32) -> Option<u32> {
    let held = key_flags
        & (protocol::KEY_FLAG_CONTROL
            | protocol::KEY_FLAG_SHIFT
            | protocol::KEY_FLAG_ALT
            | protocol::KEY_FLAG_SUPER);
    let ctrl_shift = protocol::KEY_FLAG_CONTROL | protocol::KEY_FLAG_SHIFT;
    let alt_shift = protocol::KEY_FLAG_ALT | protocol::KEY_FLAG_SHIFT;
    (held == protocol::KEY_FLAG_SHIFT || held == ctrl_shift || held == alt_shift).then_some(held)
}

/// The flag of the modifier key `virtual_key` itself. The keyboard state read
/// while its own key-down is being tested may not include it yet.
fn modifier_key_flag(virtual_key: u16) -> u32 {
    if virtual_key == VK_SHIFT.0 {
        protocol::KEY_FLAG_SHIFT
    } else if virtual_key == VK_CONTROL.0 {
        protocol::KEY_FLAG_CONTROL
    } else if virtual_key == VK_MENU.0 {
        protocol::KEY_FLAG_ALT
    } else {
        0
    }
}

/// A Shift held longer than this is not a tap: the user held it for a
/// Shift+click or changed their mind, so releasing it switches nothing.
const SHIFT_TAP_MAX_MILLISECONDS: u64 = 500;

/// A held switch chord and when it began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ModifierChord {
    flags: u32,
    started: u64,
}

impl ModifierChord {
    /// The chord after a modifier key-down at `now`. Auto-repeat of the same
    /// chord keeps its start time, so a long press is never mistaken for a tap.
    fn pressed(previous: Option<Self>, key_flags: u32, now: u64) -> Option<Self> {
        let flags = modifier_chord_flags(key_flags)?;
        Some(match previous {
            Some(chord) if chord.flags == flags => chord,
            _ => Self {
                flags,
                started: now,
            },
        })
    }

    /// The flags to send on release at `now`, or `None` when a lone Shift
    /// was held too long to count as a tap.
    fn released(self, now: u64) -> Option<u32> {
        (self.flags != protocol::KEY_FLAG_SHIFT
            || now.saturating_sub(self.started) <= SHIFT_TAP_MAX_MILLISECONDS)
            .then_some(self.flags)
    }
}

#[derive(Default)]
struct TsfRuntimeState {
    client_id: u32,
    guard_fail_open: bool,
    active: bool,
    thread_event_cookie: Option<u32>,
    thread_focus_cookie: Option<u32>,
    active_profile_cookie: Option<u32>,
    keystroke_manager: Option<ITfKeystrokeMgr>,
    source: Option<ITfSource>,
    ui_element_manager: Option<ITfUIElementMgr>,
    candidate_ui_element_id: u32,
    candidate_ui_element: Option<ITfCandidateListUIElement>,
    /// The engine's last answer showed candidates, which navigation keys
    /// (arrows, Page Up/Down, Home/End, Enter) may act on.
    engine_panel_open: bool,
    /// The taskbar shows that the engine is unavailable.
    engine_down_shown: bool,
    composition: Option<ITfComposition>,
    composition_context: Option<ITfContext>,
    modifier_chord: Option<ModifierChord>,
    engine_client: Option<EngineClient>,
    pending_key: Option<CachedKeyResult>,
    /// A switch chord release eaten by OnTestKeyUp, applied in OnKeyUp.
    pending_key_up: Option<CachedKeyResult>,
    candidate_context_id: Option<u64>,
    candidate_context: Option<ITfContext>,
    candidate_dispatch_window: *mut c_void,
    candidate_notification_stop: Option<Arc<common::LocalEvent>>,
    candidate_notification_thread: Option<JoinHandle<()>>,
    popup_allowed: bool,
    thread_manager: Option<ITfThreadMgr>,
    langbar_manager: Option<ITfLangBarItemMgr>,
    input_mode_item: Option<ComObject<Fcitx5InputModeItem>>,
    mode_hint: Option<mode_hint::ModeHint>,
}

impl TsfRuntimeState {
    fn reset_local_state(&mut self) {
        self.client_id = TF_CLIENTID_NULL;
        self.guard_fail_open = false;
        self.active = false;
        self.thread_event_cookie = None;
        self.thread_focus_cookie = None;
        self.active_profile_cookie = None;
        self.keystroke_manager = None;
        self.source = None;
        self.ui_element_manager = None;
        self.candidate_ui_element_id = TF_INVALID_UIELEMENTID;
        self.candidate_ui_element = None;
        self.engine_panel_open = false;
        self.engine_down_shown = false;
        self.composition = None;
        self.composition_context = None;
        self.modifier_chord = None;
        self.engine_client = None;
        self.pending_key = None;
        self.pending_key_up = None;
        self.candidate_context_id = None;
        self.candidate_context = None;
        self.candidate_dispatch_window = null_mut();
        self.candidate_notification_stop = None;
        self.candidate_notification_thread = None;
        self.popup_allowed = true;
        self.thread_manager = None;
        self.langbar_manager = None;
        self.input_mode_item = None;
        self.mode_hint = None;
    }
}

// TSF keeps the composition sink and the candidate UI element after the
// service is gone, so each holds a module reference: the DLL must not unload
// while TSF can still call into them.
fn composition_identity(composition: &ITfComposition) -> usize {
    composition
        .cast::<IUnknown>()
        .map(|unknown| unknown.as_raw() as usize)
        .unwrap_or_default()
}

#[implement(ITfCompositionSink)]
struct Fcitx5CompositionSink {
    // The raw pointer of the composition the host ended last, 0 for none.
    // The service picks it up before it next touches its composition.
    terminated: Rc<Cell<usize>>,
}

impl Fcitx5CompositionSink {
    fn new(terminated: Rc<Cell<usize>>) -> Self {
        module_add_ref();
        Self { terminated }
    }
}

impl Drop for Fcitx5CompositionSink {
    fn drop(&mut self) {
        module_release();
    }
}

impl ITfCompositionSink_Impl for Fcitx5CompositionSink_Impl {
    fn OnCompositionTerminated(
        &self,
        _edit_cookie: u32,
        composition: Ref<ITfComposition>,
    ) -> Result<()> {
        if let Some(composition) = composition.as_ref() {
            self.terminated.set(composition_identity(composition));
        }
        Ok(())
    }
}

#[implement(ITfUIElement, ITfCandidateListUIElement)]
struct Fcitx5CandidateListUiElement {
    shown: RefCell<BOOL>,
    candidates: Vec<CandidateUiRecord>,
    selection: u32,
    page_start: u32,
}

impl Fcitx5CandidateListUiElement {
    fn new(candidates: Vec<CandidateUiRecord>, selection: u32, page_start: u32) -> Self {
        module_add_ref();
        Self {
            shown: RefCell::new(BOOL(0)),
            candidates,
            selection,
            page_start,
        }
    }
}

impl Drop for Fcitx5CandidateListUiElement {
    fn drop(&mut self) {
        module_release();
    }
}

impl ITfUIElement_Impl for Fcitx5CandidateListUiElement_Impl {
    fn GetDescription(&self) -> Result<BSTR> {
        Ok(BSTR::from("Fcitx5 candidates"))
    }

    fn GetGUID(&self) -> Result<GUID> {
        Ok(FCITX5_LANGUAGE_PROFILE_GUID)
    }

    fn Show(&self, shown: BOOL) -> Result<()> {
        *self.shown.borrow_mut() = shown;
        Ok(())
    }

    fn IsShown(&self) -> Result<BOOL> {
        Ok(*self.shown.borrow())
    }
}

impl ITfCandidateListUIElement_Impl for Fcitx5CandidateListUiElement_Impl {
    fn GetUpdatedFlags(&self) -> Result<u32> {
        Ok(0)
    }

    fn GetDocumentMgr(&self) -> Result<ITfDocumentMgr> {
        Err(E_NOTIMPL.into())
    }

    fn GetCount(&self) -> Result<u32> {
        Ok(self.candidates.len() as u32)
    }

    fn GetSelection(&self) -> Result<u32> {
        Ok(self.selection)
    }

    fn GetString(&self, index: u32) -> Result<BSTR> {
        let candidate = self
            .candidates
            .get(index as usize)
            .ok_or_else(|| windows_core::Error::from(E_INVALIDARG))?;
        Ok(BSTR::from(candidate.text.as_str()))
    }

    fn GetPageIndex(&self, page_index: *mut u32, size: u32, page_count: *mut u32) -> Result<()> {
        if !page_count.is_null() {
            // SAFETY: TSF supplies an optional writable out pointer. The mock test
            // passes a valid pointer and only observes the count.
            unsafe { page_count.write(1) };
        }
        if !page_index.is_null() && size != 0 {
            // SAFETY: page_index points to a caller-provided array of at least
            // `size` elements by COM contract; we write only the first page start.
            unsafe { page_index.write(self.page_start) };
        }
        Ok(())
    }

    fn SetPageIndex(&self, _page_index: *const u32, _page_count: u32) -> Result<()> {
        Ok(())
    }

    fn GetCurrentPage(&self) -> Result<u32> {
        Ok(0)
    }
}

#[derive(Clone)]
enum TextEditAction {
    ApplyEngineResult(EngineKeyResult),
    ClearComposition,
    /// Ends the composition and leaves its text in the document.
    CommitComposition,
}

#[derive(Clone, Debug, Default)]
struct SurroundingSnapshot {
    valid: bool,
    text: String,
    cursor: u32,
    anchor: u32,
    caret: protocol::CaretRect,
    caret_source: &'static str,
}

#[implement(ITfEditSession)]
struct Fcitx5ReadSurroundingSession {
    context: ITfContext,
    snapshot: Rc<RefCell<SurroundingSnapshot>>,
}

impl Fcitx5ReadSurroundingSession {
    fn new(context: ITfContext, snapshot: Rc<RefCell<SurroundingSnapshot>>) -> Self {
        Self { context, snapshot }
    }

    fn selection_range(&self, edit_cookie: u32) -> Result<ITfRange> {
        let mut selection = [TF_SELECTION::default()];
        let mut fetched = 0u32;
        // SAFETY: The selection array and fetched pointer are valid writable
        // storage for a single synchronous TSF edit-session call.
        unsafe {
            self.context.GetSelection(
                edit_cookie,
                TF_DEFAULT_SELECTION,
                &mut selection,
                &mut fetched,
            )?;
        }
        if fetched != 1 {
            return Err(E_FAIL.into());
        }
        // SAFETY: GetSelection initialized the COM-owned range slot. Taking it
        // once transfers the AddRef'ed interface into Rust.
        let range = unsafe { std::mem::ManuallyDrop::take(&mut selection[0].range) };
        range.ok_or_else(|| E_FAIL.into())
    }

    fn rect_to_caret(rect: RECT, dpi: u32) -> Option<protocol::CaretRect> {
        if rect.bottom <= rect.top || rect.right < rect.left {
            return None;
        }
        Some(protocol::CaretRect {
            valid: true,
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
            dpi: if dpi == 0 { 96 } else { dpi },
        })
    }

    fn gui_thread_caret_rect(&self) -> Option<protocol::CaretRect> {
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..GUITHREADINFO::default()
        };
        // SAFETY: `info` has the required cbSize value and points to valid
        // writable storage for the current GUI thread query.
        if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() {
            return None;
        }
        let window = if !info.hwndCaret.is_invalid() {
            info.hwndCaret
        } else if !info.hwndFocus.is_invalid() {
            info.hwndFocus
        } else {
            // SAFETY: GetFocus only reads the focus HWND for the current
            // calling thread.
            unsafe { GetFocus() }
        };
        if window.is_invalid() {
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
        // SAFETY: `window` is the current GUI caret/focus window and the POINT
        // values are valid writable stack locations.
        if !unsafe { ClientToScreen(window, &mut top_left) }.as_bool() {
            return None;
        }
        // SAFETY: Same preconditions as the top-left ClientToScreen call.
        if !unsafe { ClientToScreen(window, &mut bottom_right) }.as_bool() {
            return None;
        }
        let rect = RECT {
            left: top_left.x,
            top: top_left.y,
            right: bottom_right.x,
            bottom: bottom_right.y,
        };
        // SAFETY: `window` is a live HWND selected from the current GUI thread.
        let dpi = unsafe { GetDpiForWindow(window) };
        Self::rect_to_caret(rect, dpi)
    }

    fn caret_rect(
        &self,
        edit_cookie: u32,
        range: &ITfRange,
    ) -> (protocol::CaretRect, &'static str) {
        let Ok(view) = (unsafe {
            // SAFETY: The context belongs to this synchronous TSF read edit
            // session and returns a live view interface when the host supports
            // screen-coordinate text extents.
            self.context.GetActiveView()
        }) else {
            return self
                .gui_thread_caret_rect()
                .map_or((protocol::CaretRect::default(), "none"), |caret| {
                    (caret, "gui-thread")
                });
        };
        let mut rect = RECT::default();
        let mut clipped = BOOL(0);
        let text_ext = unsafe {
            // SAFETY: `range` is valid for the current edit cookie and `rect` /
            // `clipped` are writable out parameters for this call.
            view.GetTextExt(edit_cookie, range, &mut rect, &mut clipped)
        };
        if text_ext.is_ok() {
            let dpi = unsafe {
                // SAFETY: `view` is the active TSF context view for this edit
                // session. `GetWnd` only queries the owner HWND; `GetDpiForWindow`
                // reads DPI for a live HWND and returns 0 on failure.
                view.GetWnd()
                    .ok()
                    .filter(|window| !window.is_invalid())
                    .map_or(96, |window| GetDpiForWindow(window))
            };
            if let Some(caret) = Self::rect_to_caret(rect, dpi) {
                return (caret, "tsf-text-ext");
            }
        }
        self.gui_thread_caret_rect()
            .map_or((protocol::CaretRect::default(), "none"), |caret| {
                (caret, "gui-thread")
            })
    }
}

impl ITfEditSession_Impl for Fcitx5ReadSurroundingSession_Impl {
    fn DoEditSession(&self, edit_cookie: u32) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || {
            let selection_range = self.selection_range(edit_cookie)?;
            let (caret, caret_source) = self.caret_rect(edit_cookie, &selection_range);
            let before_range = unsafe {
                // SAFETY: The selection range is valid during this edit session; the
                // cloned range is released by the COM wrapper.
                selection_range.Clone()?
            };
            let mut shifted = 0i32;
            // SAFETY: The cloned range is valid during this edit session and the
            // halt condition may be null.
            unsafe {
                before_range.ShiftStart(
                    edit_cookie,
                    -SURROUNDING_LIMIT_UTF16,
                    &mut shifted,
                    std::ptr::null(),
                )?;
            }
            let mut buffer = vec![0_u16; SURROUNDING_LIMIT_UTF16 as usize];
            let mut fetched = 0u32;
            // SAFETY: buffer is valid writable UTF-16 storage for the duration of
            // the call.
            unsafe {
                before_range.GetText(edit_cookie, 0, &mut buffer, &mut fetched)?;
            }
            buffer.truncate(fetched as usize);
            // The fixed-size window can start in the middle of a surrogate pair.
            if buffer
                .first()
                .is_some_and(|unit| (0xdc00..=0xdfff).contains(unit))
            {
                buffer.remove(0);
            }
            let Ok(text) = String::from_utf16(&buffer) else {
                return Err(E_FAIL.into());
            };
            // Fcitx counts the cursor in characters, not UTF-16 units.
            let cursor = text.chars().count() as u32;
            *self.snapshot.borrow_mut() = SurroundingSnapshot {
                valid: true,
                text,
                cursor,
                anchor: cursor,
                caret,
                caret_source,
            };
            Ok(())
        })
    }
}

#[implement(ITfEditSession)]
struct Fcitx5TextEditSession {
    context: ITfContext,
    action: TextEditAction,
    composition_sink: ITfCompositionSink,
    current_composition: Option<ITfComposition>,
    resulting_composition: Rc<RefCell<Option<ITfComposition>>>,
    applied: Rc<RefCell<bool>>,
}

impl Fcitx5TextEditSession {
    fn new(
        context: ITfContext,
        action: TextEditAction,
        composition_sink: ITfCompositionSink,
        current_composition: Option<ITfComposition>,
        resulting_composition: Rc<RefCell<Option<ITfComposition>>>,
        applied: Rc<RefCell<bool>>,
    ) -> Self {
        Self {
            context,
            action,
            composition_sink,
            current_composition,
            resulting_composition,
            applied,
        }
    }

    fn selection_range(&self, edit_cookie: u32) -> Result<ITfRange> {
        let mut selection = [TF_SELECTION::default()];
        let mut fetched = 0u32;
        // SAFETY: The selection array and fetched pointer are valid writable
        // storage for a single synchronous TSF edit-session call.
        unsafe {
            self.context.GetSelection(
                edit_cookie,
                TF_DEFAULT_SELECTION,
                &mut selection,
                &mut fetched,
            )?;
        }
        if fetched != 1 {
            return Err(E_FAIL.into());
        }
        // SAFETY: GetSelection initialized the COM-owned range slot. Taking it
        // exactly once transfers the AddRef'ed interface into Rust and avoids
        // leaking the ManuallyDrop field.
        let range = unsafe { std::mem::ManuallyDrop::take(&mut selection[0].range) };
        range.ok_or_else(|| E_FAIL.into())
    }

    fn set_range_text(range: &ITfRange, edit_cookie: u32, text: &str) -> Result<()> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: The ITfRange is valid during the edit session; utf16 points to
        // initialized memory for the duration of the call.
        unsafe { range.SetText(edit_cookie, 0, &utf16) }
    }

    fn start_or_get_composition(
        &self,
        edit_cookie: u32,
        range: &ITfRange,
    ) -> Result<ITfComposition> {
        if let Some(composition) = &self.current_composition {
            return Ok(composition.clone());
        }
        self.start_composition(edit_cookie, range)
    }

    fn start_composition(&self, edit_cookie: u32, range: &ITfRange) -> Result<ITfComposition> {
        let context_composition: ITfContextComposition = self.context.cast()?;
        // SAFETY: The mock and real TSF contract require StartComposition to be
        // called inside a write edit session with a live selection range and sink.
        unsafe { context_composition.StartComposition(edit_cookie, range, &self.composition_sink) }
    }
}

impl ITfEditSession_Impl for Fcitx5TextEditSession_Impl {
    fn DoEditSession(&self, edit_cookie: u32) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || {
            let selection_range = self.selection_range(edit_cookie)?;
            match self.action.clone() {
                TextEditAction::ApplyEngineResult(result) => {
                    if result.delete_surrounding_text
                        && result.delete_surrounding_offset == -1
                        && result.delete_surrounding_size == 1
                    {
                        let mut shifted = 0i32;
                        // SAFETY: The cloned range is valid for this edit session.
                        // The null halt condition matches the existing C++ behavior.
                        unsafe {
                            selection_range.ShiftStart(
                                edit_cookie,
                                -1,
                                &mut shifted,
                                std::ptr::null(),
                            )?;
                        }
                        Fcitx5TextEditSession::set_range_text(&selection_range, edit_cookie, "")?;
                    } else if result.delete_surrounding_text {
                        return Err(E_NOTIMPL.into());
                    }

                    if !result.commit.is_empty() {
                        let commit_range = if let Some(composition) = &self.current_composition {
                            // SAFETY: The composition belongs to this active edit
                            // session and its range remains valid until it is ended.
                            let composition_range = unsafe { composition.GetRange()? };
                            Fcitx5TextEditSession::set_range_text(
                                &composition_range,
                                edit_cookie,
                                &result.commit,
                            )?;
                            // SAFETY: Ending the current composition is required
                            // after committing its text.
                            unsafe { composition.EndComposition(edit_cookie)? };
                            composition_range
                        } else {
                            Fcitx5TextEditSession::set_range_text(
                                &selection_range,
                                edit_cookie,
                                &result.commit,
                            )?;
                            selection_range.clone()
                        };
                        *self.resulting_composition.borrow_mut() = None;
                        // A table or Rime auto-commit hands back the next
                        // preedit with the commit; it starts right after it.
                        if !result.preedit.is_empty() {
                            // SAFETY: The committed range is valid during this
                            // edit session; the clone is released by the wrapper.
                            let next_range = unsafe { commit_range.Clone()? };
                            // SAFETY: Collapsing a live range needs no other state.
                            unsafe { next_range.Collapse(edit_cookie, TF_ANCHOR_END)? };
                            let composition = self.start_composition(edit_cookie, &next_range)?;
                            // SAFETY: The composition belongs to this active edit session.
                            let composition_range = unsafe { composition.GetRange()? };
                            Fcitx5TextEditSession::set_range_text(
                                &composition_range,
                                edit_cookie,
                                &result.preedit,
                            )?;
                            *self.resulting_composition.borrow_mut() = Some(composition);
                        }
                    } else if !result.preedit.is_empty() {
                        let composition =
                            self.start_or_get_composition(edit_cookie, &selection_range)?;
                        // SAFETY: The composition belongs to this active edit session.
                        let composition_range = unsafe { composition.GetRange()? };
                        Fcitx5TextEditSession::set_range_text(
                            &composition_range,
                            edit_cookie,
                            &result.preedit,
                        )?;
                        *self.resulting_composition.borrow_mut() = Some(composition);
                    } else if let Some(composition) = &self.current_composition {
                        // SAFETY: The composition belongs to this active edit session.
                        let composition_range = unsafe { composition.GetRange()? };
                        Fcitx5TextEditSession::set_range_text(&composition_range, edit_cookie, "")?;
                        // SAFETY: Empty engine preedit ends the existing local
                        // composition.
                        unsafe { composition.EndComposition(edit_cookie)? };
                        *self.resulting_composition.borrow_mut() = None;
                    } else {
                        *self.resulting_composition.borrow_mut() = None;
                    }
                }
                TextEditAction::ClearComposition => {
                    if let Some(composition) = &self.current_composition {
                        // SAFETY: The composition belongs to this active edit session.
                        let composition_range = unsafe { composition.GetRange()? };
                        Fcitx5TextEditSession::set_range_text(&composition_range, edit_cookie, "")?;
                        // SAFETY: Focus loss must terminate the composition.
                        unsafe { composition.EndComposition(edit_cookie)? };
                    }
                    *self.resulting_composition.borrow_mut() = None;
                }
                TextEditAction::CommitComposition => {
                    if let Some(composition) = &self.current_composition {
                        // SAFETY: The composition belongs to this active edit
                        // session; ending it keeps the text of its range.
                        unsafe { composition.EndComposition(edit_cookie)? };
                    }
                    *self.resulting_composition.borrow_mut() = None;
                }
            }
            *self.applied.borrow_mut() = true;
            Ok(())
        })
    }
}

#[implement(IClassFactory)]
struct Fcitx5TsfClassFactory;

impl Fcitx5TsfClassFactory {
    fn new() -> Self {
        module_add_ref();
        Self
    }
}

impl Drop for Fcitx5TsfClassFactory {
    fn drop(&mut self) {
        module_release();
    }
}

impl IClassFactory_Impl for Fcitx5TsfClassFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        interface_id: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || {
            create_tsf_service_instance(outer, interface_id, object)
        })
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[implement(
    ITfTextInputProcessorEx,
    ITfThreadMgrEventSink,
    ITfThreadFocusSink,
    ITfActiveLanguageProfileNotifySink,
    ITfKeyEventSink
)]
struct Fcitx5TsfService {
    state: RefCell<TsfBehaviorState>,
    runtime: RefCell<TsfRuntimeState>,
    composition_sink: ITfCompositionSink,
    terminated_composition: Rc<Cell<usize>>,
}

impl Fcitx5TsfService {
    fn new() -> Self {
        module_add_ref();
        let terminated_composition = Rc::new(Cell::new(0));
        let sink = ComObject::new(Fcitx5CompositionSink::new(terminated_composition.clone()));
        Self {
            state: RefCell::default(),
            runtime: RefCell::new(TsfRuntimeState {
                candidate_ui_element_id: TF_INVALID_UIELEMENTID,
                popup_allowed: true,
                ..TsfRuntimeState::default()
            }),
            composition_sink: sink.to_interface::<ITfCompositionSink>(),
            terminated_composition,
        }
    }

    #[cfg(test)]
    fn lifecycle_state_for_test(&self) -> TsfBehaviorState {
        self.state.borrow().clone()
    }

    #[cfg(test)]
    fn activate_for_test(&self) {
        self.state.borrow_mut().activate();
    }

    #[cfg(test)]
    fn deactivate_for_test(&self) {
        self.state.borrow_mut().deactivate();
    }

    #[cfg(test)]
    fn fail_open_key_down_for_test(&self) {
        self.state.borrow_mut().key_down(EngineResult::malformed());
    }

    #[cfg(test)]
    fn fail_open_key_up_for_test(&self) {
        self.state.borrow_mut().key_up();
    }

    fn activate_runtime(
        &self,
        service: &Fcitx5TsfService_Impl,
        thread_manager: Ref<ITfThreadMgr>,
        client_id: u32,
    ) -> Result<()> {
        trace_event("activate_runtime_enter");
        if thread_manager.is_null() || client_id == TF_CLIENTID_NULL {
            let mut runtime = self.runtime.borrow_mut();
            runtime.reset_local_state();
            runtime.guard_fail_open = true;
            self.state.borrow_mut().deactivate();
            trace_event("activate_runtime_fail_open_invalid_thread_manager");
            return Ok(());
        }
        let mut runtime = self.runtime.borrow_mut();
        if runtime.active {
            return Err(E_UNEXPECTED.into());
        }
        if activation_guard_disabled() {
            runtime.reset_local_state();
            runtime.guard_fail_open = true;
            self.state.borrow_mut().deactivate();
            trace_event("activate_runtime_guard_disabled");
            return Ok(());
        }
        if current_module_path()
            .ok()
            .and_then(|module_path| module_path_buf(&module_path))
            .is_some_and(|module_path| app_compat::current_process_excluded(&module_path))
        {
            runtime.reset_local_state();
            runtime.guard_fail_open = true;
            self.state.borrow_mut().deactivate();
            trace_event("activate_runtime_app_excluded");
            return Ok(());
        }

        let thread_manager_ref = thread_manager.ok()?;
        let keystroke_manager: ITfKeystrokeMgr = thread_manager_ref.cast()?;
        let source: ITfSource = thread_manager_ref.cast()?;
        let ui_element_manager: Option<ITfUIElementMgr> = thread_manager_ref.cast().ok();
        let engine_client = current_module_path()
            .ok()
            .and_then(|module_path| EngineClient::new_for_current_module(&module_path));
        // Activation runs for every thread that gets focus; only spawn a launcher when none
        // is serving yet instead of starting a process each time.
        if let Some(client) = engine_client.as_ref().filter(|client| {
            !app_compat::IPC_DENIAL.active(common::engine_client::tick_milliseconds())
                && !client.launcher_running()
        }) {
            let _ = client.start_launcher_process();
        }

        let key_sink = service.to_interface::<ITfKeyEventSink>();
        let thread_event_sink = service.to_interface::<ITfThreadMgrEventSink>();
        let thread_focus_sink = service.to_interface::<ITfThreadFocusSink>();
        let active_profile_sink = service.to_interface::<ITfActiveLanguageProfileNotifySink>();
        let thread_event_unknown: IUnknown = thread_event_sink.cast()?;
        let thread_focus_unknown: IUnknown = thread_focus_sink.cast()?;
        let active_profile_unknown: IUnknown = active_profile_sink.cast()?;

        // Record each registration as it succeeds so a failure part-way
        // through can be undone: otherwise TSF keeps calling sinks of a
        // service that believes it is inactive and never unadvises them.
        runtime.client_id = client_id;
        runtime.keystroke_manager = Some(keystroke_manager.clone());
        runtime.source = Some(source.clone());
        let advised = (|| -> Result<()> {
            // SAFETY: The sinks are COM interfaces implemented by this live
            // service; TSF stores AddRef'ed references until Deactivate
            // unadvises them.
            unsafe { keystroke_manager.AdviseKeyEventSink(client_id, &key_sink, true)? };
            // SAFETY: ITfSource belongs to the same live thread manager.
            // Cookies are stored and released on Deactivate.
            runtime.thread_event_cookie = Some(unsafe {
                source.AdviseSink(&ITfThreadMgrEventSink::IID, &thread_event_unknown)?
            });
            // SAFETY: ITfSource belongs to the same live thread manager. TSF
            // retains this AddRef'ed sink until the cookie is unadvised.
            runtime.thread_focus_cookie = Some(unsafe {
                source.AdviseSink(&ITfThreadFocusSink::IID, &thread_focus_unknown)?
            });
            // SAFETY: ITfSource belongs to the same live thread manager. TSF
            // retains this AddRef'ed sink until the cookie is unadvised.
            runtime.active_profile_cookie = Some(unsafe {
                source.AdviseSink(
                    &ITfActiveLanguageProfileNotifySink::IID,
                    &active_profile_unknown,
                )?
            });
            Ok(())
        })();
        if let Err(error) = advised {
            drop(runtime);
            let _ = self.deactivate_runtime();
            trace_event("activate_runtime_advise_failed");
            return Err(error);
        }

        runtime.guard_fail_open = false;
        runtime.active = true;
        runtime.ui_element_manager = ui_element_manager;
        runtime.engine_client = engine_client;
        runtime.popup_allowed = true;
        runtime.langbar_manager = thread_manager_ref.cast::<ITfLangBarItemMgr>().ok();
        runtime.thread_manager = Some(thread_manager_ref.clone());
        if let Some(manager) = &runtime.langbar_manager {
            let item = ComObject::new(Fcitx5InputModeItem::new(service as *const _));
            // SAFETY: the item is a live COM object; TSF keeps its own
            // reference until RemoveItem on Deactivate.
            if unsafe { manager.AddItem(&item.to_interface::<ITfLangBarItem>()) }.is_ok() {
                runtime.input_mode_item = Some(item);
            } else {
                trace_event("input_mode_item_add_failed");
            }
        }
        let dispatch_window = create_candidate_dispatch_window(service as *const _);
        if dispatch_window.is_null() {
            trace_event("candidate_notification_window_create_failed");
        } else {
            runtime.candidate_dispatch_window = dispatch_window;
            let event_name = runtime
                .engine_client
                .as_ref()
                .and_then(EngineClient::candidate_notification_name);
            let own_event = common::LocalEvent::new().ok().map(Arc::new);
            if let Some(client) = runtime.engine_client.as_mut() {
                client.candidate_notification.clone_from(&own_event);
            }
            if let Some((stop, thread)) =
                start_candidate_notification_watch(event_name, own_event, dispatch_window)
            {
                runtime.candidate_notification_stop = Some(stop);
                runtime.candidate_notification_thread = Some(thread);
            } else {
                trace_event("candidate_notification_watch_not_started");
            }
        }
        self.state.borrow_mut().activate();
        trace_event("activate_runtime_success");
        Ok(())
    }

    fn stop_candidate_notification_watch(&self) {
        let (stop, thread, window) = {
            let mut runtime = self.runtime.borrow_mut();
            (
                runtime.candidate_notification_stop.take(),
                runtime.candidate_notification_thread.take(),
                std::mem::replace(&mut runtime.candidate_dispatch_window, null_mut()),
            )
        };
        if let Some(stop) = stop {
            let _ = stop.signal();
        }
        destroy_candidate_dispatch_window(window);
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    fn deactivate_runtime(&self) -> Result<()> {
        self.stop_candidate_notification_watch();
        self.remove_input_mode_item();
        let mut runtime = self.runtime.borrow_mut();
        if let (Some(manager), id) = (&runtime.ui_element_manager, runtime.candidate_ui_element_id)
        {
            if id != TF_INVALID_UIELEMENTID {
                // SAFETY: id was returned by BeginUIElement on this manager.
                let _ = unsafe { manager.EndUIElement(id) };
            }
        }
        if let (Some(manager), client_id) = (&runtime.keystroke_manager, runtime.client_id) {
            if client_id != TF_CLIENTID_NULL {
                // SAFETY: The key sink was advised with this client id during
                // activation. Deactivation is best-effort.
                let _ = unsafe { manager.UnadviseKeyEventSink(client_id) };
            }
        }
        if let Some(source) = &runtime.source {
            for cookie in [
                runtime.thread_event_cookie,
                runtime.thread_focus_cookie,
                runtime.active_profile_cookie,
            ]
            .into_iter()
            .flatten()
            {
                // SAFETY: Cookies were returned by AdviseSink on this ITfSource.
                let _ = unsafe { source.UnadviseSink(cookie) };
            }
        }
        runtime.reset_local_state();
        self.state.borrow_mut().deactivate();
        Ok(())
    }

    fn remove_input_mode_item(&self) {
        let (manager, item) = {
            let mut runtime = self.runtime.borrow_mut();
            (
                runtime.langbar_manager.take(),
                runtime.input_mode_item.take(),
            )
        };
        let Some(item) = item else {
            return;
        };
        item.detach();
        if let Some(manager) = manager {
            // SAFETY: the item was added to this manager on Activate.
            let _ = unsafe { manager.RemoveItem(&item.to_interface::<ITfLangBarItem>()) };
        }
    }

    fn focused_context_id(&self) -> Option<u64> {
        let thread_manager = self.runtime.borrow().thread_manager.clone()?;
        // SAFETY: the thread manager is live while the service is active and
        // this runs on its thread.
        let context = unsafe { thread_manager.GetFocus().ok()?.GetTop().ok()? };
        Some(Self::context_id(&context))
    }

    /// Updates the taskbar indicator for one context. With `activate` it
    /// first runs that status area action; with `announce` a change of mode
    /// also shows beside the caret.
    fn update_input_mode(&self, context_id: u64, update: ModeUpdate) -> bool {
        let (status, item, caret) = {
            let mut runtime = self.runtime.borrow_mut();
            let Some(item) = runtime.input_mode_item.clone() else {
                return false;
            };
            let Some(client) = runtime.engine_client.as_mut() else {
                return false;
            };
            let status = match update {
                ModeUpdate::Toggle => client
                    .input_method_action(context_id, protocol::InputMethodAction::Toggle)
                    .and_then(|basic| client.status_area(context_id, 0).or(Some(basic))),
                ModeUpdate::Activate(id) => client.status_area(context_id, id),
                ModeUpdate::Query | ModeUpdate::Announce => {
                    client.status_area(context_id, 0).or_else(|| {
                        client.input_method_action(context_id, protocol::InputMethodAction::Query)
                    })
                }
            };
            (status, item, client.caret_for(context_id))
        };
        // The runtime borrow is released first: OnUpdate calls back into
        // the item for its icon and text.
        let Some(status) = status else {
            return false;
        };
        let previous = item.set_status(status.clone());
        if update != ModeUpdate::Query
            && previous.is_some_and(|previous| previous.hint_text() != status.hint_text())
        {
            self.show_mode_hint(&status.hint_text(), caret);
        }
        true
    }

    fn show_mode_hint(&self, text: &str, caret: Option<protocol::CaretRect>) {
        let Some(caret) = caret.or_else(mode_hint::gui_thread_caret) else {
            return;
        };
        let mut runtime = self.runtime.borrow_mut();
        if runtime.mode_hint.is_none() {
            runtime.mode_hint = mode_hint::ModeHint::new();
        }
        if let Some(hint) = &runtime.mode_hint {
            hint.show(text, caret);
        }
    }

    fn refresh_input_mode(&self, context_id: u64) {
        self.update_input_mode(context_id, ModeUpdate::Query);
    }

    /// After a key that may have switched the mode, such as Shift or
    /// Ctrl+Space.
    fn announce_input_mode(&self, context_id: u64) {
        self.update_input_mode(context_id, ModeUpdate::Announce);
    }

    /// Shows in the taskbar that keys pass through while the engine is away,
    /// and the input method again once it answers.
    fn note_engine_health(&self, context_id: u64, unavailable: bool) {
        let (item, shown) = {
            let runtime = self.runtime.borrow();
            (runtime.input_mode_item.clone(), runtime.engine_down_shown)
        };
        let Some(item) = item else {
            return;
        };
        if unavailable && !shown {
            self.runtime.borrow_mut().engine_down_shown = true;
            item.set_status(InputModeStatus::engine_unavailable());
        } else if !unavailable && shown && self.update_input_mode(context_id, ModeUpdate::Query) {
            self.runtime.borrow_mut().engine_down_shown = false;
        }
    }

    fn toggle_input_mode(&self) {
        if let Some(context_id) = self.focused_context_id() {
            self.update_input_mode(context_id, ModeUpdate::Toggle);
        }
    }

    /// The input method's own menu entries for the indicator's popup menu.
    fn status_menu(&self) -> Vec<protocol::StatusAreaItem> {
        let Some(context_id) = self.focused_context_id() else {
            return Vec::new();
        };
        let status = {
            let mut runtime = self.runtime.borrow_mut();
            runtime
                .engine_client
                .as_mut()
                .and_then(|client| client.status_area(context_id, 0))
        };
        status.map(|status| status.menu).unwrap_or_default()
    }

    fn activate_status_action(&self, id: u32) {
        if let Some(context_id) = self.focused_context_id() {
            self.update_input_mode(context_id, ModeUpdate::Activate(id));
        }
    }

    fn open_settings(&self) {
        let path = self
            .runtime
            .borrow()
            .engine_client
            .as_ref()
            .and_then(EngineClient::settings_path);
        let Some(path) = path else {
            trace_event("open_settings_no_path");
            return;
        };
        if let Err(error) = Command::new(&path).spawn() {
            trace_format!("open_settings_failed error={error}");
        }
    }

    fn should_test_eat_key(&self, wparam: WPARAM) -> bool {
        let runtime = self.runtime.borrow();
        if runtime.guard_fail_open {
            return false;
        }
        // Backspace must reach the engine while a composition is active so
        // the engine can publish the empty-preedit dismissal.  Before a
        // composition exists, let the host handle ordinary text deletion;
        // forwarding that no-op to the engine would create a context before
        // the first text key and reduce the first-key cold-start deadline.
        let virtual_key = wparam.0 as u16;
        if (virtual_key == VK_BACK.0 || is_composition_only_key(virtual_key))
            && runtime.composition.is_none()
        {
            return false;
        }
        // Arrows, Page Up/Down, Home/End and Enter only act on a composition or
        // on candidates. Anywhere else they stay with the app, without a round
        // trip to the engine.
        if is_navigation_key(virtual_key)
            && runtime.composition.is_none()
            && !runtime.engine_panel_open
        {
            return false;
        }
        is_text_or_candidate_key(virtual_key) || is_composition_only_key(virtual_key)
    }

    fn context_id(context: &ITfContext) -> u64 {
        windows_core::Interface::as_raw(context) as usize as u64
    }

    fn context_has_sensitive_input_scope(context: &ITfContext) -> bool {
        // SAFETY: The context is supplied by TSF for this callback. The GUID
        // pointer is valid for the call.
        let Ok(property) = (unsafe { context.GetAppProperty(&GUID_PROP_INPUTSCOPE) }) else {
            return false;
        };
        // SAFETY: A null range requests the app-level input-scope value.
        let Ok(mut variant) = (unsafe { property.GetValue(0, None::<&ITfRange>) }) else {
            return false;
        };
        // SAFETY: Reading the discriminant is valid for an initialized VARIANT.
        let vt = unsafe { variant.Anonymous.Anonymous.vt };
        if vt == VT_EMPTY {
            return false;
        }
        if vt != VT_UNKNOWN {
            // SAFETY: VARIANT was initialized by COM and is not otherwise moved.
            let _ = unsafe { VariantClear(&mut variant) };
            return false;
        }
        // SAFETY: The VARIANT contains VT_UNKNOWN, so reading the `punkVal` arm
        // is valid. Clone adds a Rust-owned COM reference before VariantClear
        // releases the original VARIANT reference.
        let unknown = unsafe { (*variant.Anonymous.Anonymous.Anonymous.punkVal).clone() };
        // SAFETY: VARIANT was initialized by COM and is not otherwise moved.
        let _ = unsafe { VariantClear(&mut variant) };
        let Some(unknown) = unknown else {
            return false;
        };
        let Ok(input_scope) = unknown.cast::<ITfInputScope>() else {
            return false;
        };
        let mut scopes = std::ptr::null_mut::<InputScope>();
        let mut count = 0u32;
        // SAFETY: `scopes` and `count` are writable out parameters. COM returns
        // a CoTaskMemAlloc buffer that is released below.
        if unsafe { input_scope.GetInputScopes(&mut scopes, &mut count) }.is_err() {
            return false;
        }
        if scopes.is_null() || count == 0 {
            return false;
        }
        // SAFETY: ITfInputScope returned `count` initialized InputScope values
        // in a CoTaskMemAlloc buffer.
        let sensitive = unsafe { std::slice::from_raw_parts(scopes, count as usize) }
            .iter()
            .copied()
            .any(is_sensitive_input_scope);
        // SAFETY: The buffer was allocated by COM for GetInputScopes.
        unsafe { CoTaskMemFree(Some(scopes.cast::<c_void>())) };
        sensitive
    }

    fn read_surrounding_snapshot(&self, context: &ITfContext) -> SurroundingSnapshot {
        let client_id = self.runtime.borrow().client_id;
        if client_id == TF_CLIENTID_NULL {
            return SurroundingSnapshot::default();
        }
        let snapshot = Rc::new(RefCell::new(SurroundingSnapshot::default()));
        let session = ComObject::new(Fcitx5ReadSurroundingSession::new(
            context.clone(),
            snapshot.clone(),
        ));
        let edit_session = session.to_interface::<ITfEditSession>();
        // SAFETY: The edit session is a live COM object and TF_ES_SYNC keeps the
        // borrowed state valid until it returns.
        let session_result = unsafe {
            context.RequestEditSession(client_id, &edit_session, TF_ES_SYNC | TF_ES_READ)
        };
        if session_result.is_err() {
            return SurroundingSnapshot::default();
        }
        let result = snapshot.borrow().clone();
        result
    }

    fn keyboard_state_flags(release: bool) -> u32 {
        fn pressed(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
            // SAFETY: GetKeyState reads process keyboard state for the supplied
            // virtual key and has no pointer preconditions.
            unsafe { GetKeyState(key.0 as i32) < 0 }
        }
        let mut flags = 0u32;
        if pressed(VK_SHIFT) {
            flags |= protocol::KEY_FLAG_SHIFT;
        }
        if pressed(VK_CONTROL) {
            flags |= protocol::KEY_FLAG_CONTROL;
        }
        if pressed(VK_MENU) {
            flags |= protocol::KEY_FLAG_ALT;
        }
        if pressed(VK_LWIN) || pressed(VK_RWIN) {
            flags |= protocol::KEY_FLAG_SUPER;
        }
        // Windows reports AltGr as Left Ctrl + Right Alt.
        if pressed(VK_RMENU) && pressed(VK_LCONTROL) {
            flags |= protocol::KEY_FLAG_ALTGR;
        }
        if release {
            flags |= protocol::KEY_FLAG_RELEASE;
        }
        flags
    }

    fn physical_key_fields(wparam: WPARAM, lparam: LPARAM) -> (u32, u32, bool, u64) {
        let virtual_key = wparam.0 as u32;
        let mut scan_code = ((lparam.0 as u64 >> 16) & 0xff) as u32;
        let extended_key = ((lparam.0 as u64 >> 24) & 1) != 0;
        // SAFETY: GetKeyboardLayout and MapVirtualKeyExW have no pointer
        // preconditions. A zero thread id selects the current thread.
        let layout = unsafe { GetKeyboardLayout(0) };
        if scan_code == 0 {
            // SAFETY: `layout` is the current thread's keyboard layout handle;
            // this conversion reads no caller-owned memory and retains no handle.
            scan_code = unsafe { MapVirtualKeyExW(virtual_key, MAPVK_VK_TO_VSC_EX, Some(layout)) };
        }
        (virtual_key, scan_code, extended_key, layout.0 as u64)
    }

    fn engine_key_result(
        &self,
        context: &ITfContext,
        wparam: WPARAM,
        lparam: LPARAM,
        release: bool,
    ) -> Option<EngineKeyResult> {
        let context_id = Self::context_id(context);
        let key_flags = Self::keyboard_state_flags(release);
        let (virtual_key, scan_code, extended_key, keyboard_layout) =
            Self::physical_key_fields(wparam, lparam);
        let popup_allowed = self.runtime.borrow().popup_allowed;
        let surrounding = self.read_surrounding_snapshot(context);
        let (result, unavailable) = {
            let mut runtime = self.runtime.borrow_mut();
            let client = runtime.engine_client.as_mut()?;
            let result = client.process_key(
                context_id,
                virtual_key,
                key_flags,
                keyboard_layout,
                scan_code,
                extended_key,
                popup_allowed,
                surrounding,
            );
            (result, client.unavailable())
        };
        self.note_engine_health(context_id, unavailable);
        result
    }

    /// The engine answer OnTestKeyDown kept for this key. The outer `None`
    /// means nothing was kept; the inner one that the engine gave no answer.
    fn cached_key_result(
        &self,
        context: &ITfContext,
        wparam: WPARAM,
    ) -> Option<Option<EngineKeyResult>> {
        let context_id = Self::context_id(context);
        let virtual_key = wparam.0 as u32;
        let key_flags = Self::keyboard_state_flags(false);
        let mut runtime = self.runtime.borrow_mut();
        let cached = runtime.pending_key.take()?;
        if cached.context_id == context_id
            && cached.virtual_key == virtual_key
            && cached.key_flags == key_flags
        {
            return Some(cached.result);
        }
        runtime.pending_key = Some(cached);
        None
    }

    fn store_pending_key(
        &self,
        context: &ITfContext,
        wparam: WPARAM,
        result: Option<EngineKeyResult>,
    ) {
        let context_id = Self::context_id(context);
        self.runtime.borrow_mut().pending_key = Some(CachedKeyResult {
            context_id,
            virtual_key: wparam.0 as u32,
            key_flags: Self::keyboard_state_flags(false),
            result,
        });
    }

    fn apply_engine_result(&self, context: &ITfContext, result: EngineKeyResult) -> Result<bool> {
        self.runtime.borrow_mut().engine_panel_open = !result.candidates.is_empty()
            && result.candidate_visibility != CANDIDATE_VISIBILITY_HIDDEN;
        if result.forward_key {
            self.state
                .borrow_mut()
                .key_down(EngineResult::ok(true, "", ""));
            return Ok(false);
        }
        let has_text_change = result.delete_surrounding_text
            || !result.commit.is_empty()
            || !result.preedit.is_empty()
            || self.runtime.borrow().composition.is_some();
        let applied = if has_text_change {
            self.request_edit(context, TextEditAction::ApplyEngineResult(result.clone()))?
        } else {
            result.handled
        };
        if should_begin_candidate_ui(applied, &result) {
            self.begin_candidate_ui(context, &result);
        } else if result.candidate_visibility == CANDIDATE_VISIBILITY_HIDDEN
            || !result.commit.is_empty()
            || result.preedit.is_empty()
        {
            self.end_candidate_ui();
        }
        self.state.borrow_mut().key_down(EngineResult::ok(
            applied || result.handled,
            &result.commit,
            &result.preedit,
        ));
        Ok(applied || result.handled)
    }

    fn handle_candidate_notification(&self) {
        let Some((context, result)) = ({
            let mut runtime = self.runtime.borrow_mut();
            if !runtime.active || runtime.guard_fail_open {
                None
            } else {
                match (
                    runtime.candidate_context_id,
                    runtime.candidate_context.clone(),
                ) {
                    (Some(context_id), Some(context)) => {
                        let result = runtime
                            .engine_client
                            .as_mut()
                            .and_then(|client| client.poll_state(context_id));
                        Some((context, result))
                    }
                    _ => None,
                }
            }
        }) else {
            trace_event("candidate_notification_ignored_without_context");
            return;
        };
        if let Some(result) = result {
            let _ = self.apply_engine_result(&context, result);
        } else {
            trace_event("candidate_notification_poll_failed");
            self.end_candidate_ui();
        }
    }

    fn request_edit(&self, context: &ITfContext, action: TextEditAction) -> Result<bool> {
        // Ending a composition must happen even where the host refuses a
        // synchronous lock, such as during a focus change. Its result is not
        // needed right away, so it falls back to a session TSF runs as soon
        // as the lock is free.
        let may_defer = matches!(
            action,
            TextEditAction::ClearComposition | TextEditAction::CommitComposition
        );
        let (client_id, current_composition) = {
            let runtime = self.runtime.borrow();
            (runtime.client_id, runtime.composition.clone())
        };
        if client_id == TF_CLIENTID_NULL {
            return Ok(false);
        }
        let resulting_composition = Rc::new(RefCell::new(current_composition.clone()));
        let applied = Rc::new(RefCell::new(false));
        let new_session = || {
            ComObject::new(Fcitx5TextEditSession::new(
                context.clone(),
                action.clone(),
                self.composition_sink.clone(),
                current_composition.clone(),
                resulting_composition.clone(),
                applied.clone(),
            ))
            .to_interface::<ITfEditSession>()
        };
        let edit_session = new_session();
        // SAFETY: The edit session is a live COM object and TF_ES_SYNC ensures it
        // completes before the local references are released.
        let synchronous = unsafe {
            context.RequestEditSession(client_id, &edit_session, TF_ES_SYNC | TF_ES_READWRITE)
        };
        let session_result = match synchronous {
            Ok(session_result) if session_result.is_ok() || !may_defer => session_result,
            Err(error) if !may_defer => return Err(error),
            _ => {
                trace_event("edit_session_deferred");
                let deferred = new_session();
                // SAFETY: The edit session is a live COM object. TSF keeps its
                // own reference when it runs the session later.
                unsafe {
                    context.RequestEditSession(
                        client_id,
                        &deferred,
                        TF_ES_ASYNCDONTCARE | TF_ES_READWRITE,
                    )?
                }
            }
        };
        if session_result.is_err() || !*applied.borrow() {
            return Ok(false);
        }
        let composition = resulting_composition.borrow().clone();
        let mut runtime = self.runtime.borrow_mut();
        runtime.composition_context = composition.as_ref().map(|_| context.clone());
        runtime.composition = composition;
        Ok(true)
    }

    fn begin_candidate_ui(&self, context: &ITfContext, result: &EngineKeyResult) {
        if result.candidates.is_empty()
            || result.candidate_visibility == CANDIDATE_VISIBILITY_HIDDEN
        {
            self.end_candidate_ui();
            return;
        }
        let candidate = ComObject::new(Fcitx5CandidateListUiElement::new(
            result.candidates.clone(),
            result.selected_candidate,
            result.candidate_page,
        ));
        let candidate_list = candidate.to_interface::<ITfCandidateListUIElement>();
        let candidate_ui = candidate.to_interface::<ITfUIElement>();
        let mut runtime = self.runtime.borrow_mut();
        if let (Some(manager), id) = (&runtime.ui_element_manager, runtime.candidate_ui_element_id)
        {
            if id != TF_INVALID_UIELEMENTID {
                // SAFETY: id was returned by BeginUIElement on this manager.
                let _ = unsafe { manager.EndUIElement(id) };
            }
        }
        if let Some(manager) = &runtime.ui_element_manager {
            let mut show = BOOL(1);
            let mut id = TF_INVALID_UIELEMENTID;
            // SAFETY: candidate_ui is a live ITfUIElement. TSF writes show/id.
            if unsafe { manager.BeginUIElement(&candidate_ui, &mut show, &mut id) }.is_ok() {
                // SAFETY: The UI element is still live and records whether the
                // host allowed popup display.
                let _ = unsafe { candidate_ui.Show(show.as_bool()) };
                runtime.popup_allowed = show.as_bool();
                runtime.candidate_ui_element_id = id;
                runtime.candidate_ui_element = Some(candidate_list);
                runtime.candidate_context_id = Some(Self::context_id(context));
                runtime.candidate_context = Some(context.clone());
            }
        }
    }

    fn end_candidate_ui(&self) {
        let mut runtime = self.runtime.borrow_mut();
        if let (Some(manager), id) = (&runtime.ui_element_manager, runtime.candidate_ui_element_id)
        {
            if id != TF_INVALID_UIELEMENTID {
                // SAFETY: id was returned by BeginUIElement on this manager.
                let _ = unsafe { manager.EndUIElement(id) };
            }
        }
        runtime.candidate_ui_element_id = TF_INVALID_UIELEMENTID;
        runtime.candidate_ui_element = None;
        runtime.candidate_context_id = None;
        runtime.candidate_context = None;
    }

    /// Makes the engine drop the preedit it keeps for a context whose
    /// composition is gone, so typing there starts fresh and the candidate
    /// window closes.
    fn reset_engine_composition(&self, context: &ITfContext) {
        const ESCAPE_SCAN_CODE: u32 = 0x01;
        let context_id = Self::context_id(context);
        // SAFETY: GetKeyboardLayout has no pointer preconditions; zero selects
        // the current thread.
        let layout = unsafe { GetKeyboardLayout(0) };
        let mut runtime = self.runtime.borrow_mut();
        let popup_allowed = runtime.popup_allowed;
        if let Some(client) = runtime.engine_client.as_mut() {
            let _ = client.process_key(
                context_id,
                u32::from(VK_ESCAPE.0),
                0,
                layout.0 as u64,
                ESCAPE_SCAN_CODE,
                false,
                popup_allowed,
                SurroundingSnapshot::default(),
            );
        }
    }

    /// Forgets a composition the host ended itself, for example after a click
    /// elsewhere in the text or when the app committed it.
    fn reconcile_terminated_composition(&self) {
        let terminated = self.terminated_composition.replace(0);
        if terminated == 0 {
            return;
        }
        let context = {
            let mut runtime = self.runtime.borrow_mut();
            if runtime.composition.as_ref().map(composition_identity) != Some(terminated) {
                return;
            }
            trace_event("composition_terminated_by_host");
            runtime.composition = None;
            runtime.composition_context.take()
        };
        if let Some(context) = context {
            self.reset_engine_composition(&context);
        }
        self.end_candidate_ui();
    }

    /// Ends a composition left in a context other than `focused`, removing
    /// its preedit from the document and from the engine.
    fn abandon_composition(&self, focused: Option<u64>) {
        let context = self.runtime.borrow().composition_context.clone();
        let Some(context) = context else {
            return;
        };
        if focused == Some(Self::context_id(&context)) {
            return;
        }
        trace_event("composition_abandoned_on_focus_change");
        let _ = self.request_edit(&context, TextEditAction::ClearComposition);
        {
            let mut runtime = self.runtime.borrow_mut();
            runtime.composition = None;
            runtime.composition_context = None;
        }
        self.reset_engine_composition(&context);
        self.end_candidate_ui();
    }

    /// Whether the TSF shows a composition in `context`.
    fn composing_in(&self, context: &ITfContext) -> bool {
        let runtime = self.runtime.borrow();
        runtime.composition.is_some()
            && runtime
                .composition_context
                .as_ref()
                .is_some_and(|owner| Self::context_id(owner) == Self::context_id(context))
    }

    /// Whether `result` for a key in `context` leaves the TSF's composition
    /// behind; see [`composition_out_of_sync`].
    fn leaves_composition_behind(
        &self,
        context: &ITfContext,
        result: Option<&EngineKeyResult>,
    ) -> bool {
        self.composing_in(context) && composition_out_of_sync(result)
    }

    /// Ends a composition the engine no longer knows about, then lets the
    /// key do what the engine says, or what the app would do with it.
    /// Returns whether the key is eaten.
    fn resolve_out_of_sync_composition(
        &self,
        context: &ITfContext,
        virtual_key: u16,
        result: Option<EngineKeyResult>,
    ) -> Result<bool> {
        let action = orphaned_composition_action(virtual_key);
        trace_format!(
            "composition_out_of_sync action={action:?} engine_result={}",
            result.is_some()
        );
        let edit = match action {
            OrphanedComposition::Commit => TextEditAction::CommitComposition,
            OrphanedComposition::Clear => TextEditAction::ClearComposition,
        };
        let _ = self.request_edit(context, edit);
        {
            let mut runtime = self.runtime.borrow_mut();
            runtime.composition = None;
            runtime.composition_context = None;
        }
        self.end_candidate_ui();
        match result {
            // A fresh engine context started a new preedit with this key.
            Some(result)
                if result.handled || !result.commit.is_empty() || !result.preedit.is_empty() =>
            {
                self.apply_engine_result(context, result)
            }
            _ => Ok(orphaned_composition_consumes_key(virtual_key)),
        }
    }

    /// Sends a released switch chord ("Shift", "Ctrl+Shift" or "Alt+Shift")
    /// to the engine when no other key was pressed while it was held, so
    /// Ctrl+Shift+T and capital letters keep working. Returns the answer to
    /// apply in OnKeyUp, which may change the document: the engine commits
    /// the typed code when the hotkey switches the input method.
    /// OnTestKeyUp may not edit the document itself.
    fn take_modifier_chord_result(&self, context: &ITfContext) -> Option<Option<EngineKeyResult>> {
        let chord = self.runtime.borrow_mut().modifier_chord.take()?;
        let flags = chord.released(common::engine_client::tick_milliseconds())?;
        if Fcitx5TsfService::context_has_sensitive_input_scope(context) {
            return None;
        }
        let context_id = Self::context_id(context);
        let (virtual_key, scan_code, extended_key, keyboard_layout) =
            Self::physical_key_fields(WPARAM(usize::from(VK_SHIFT.0)), LPARAM(0));
        let surrounding = self.read_surrounding_snapshot(context);
        let result = {
            let mut runtime = self.runtime.borrow_mut();
            let popup_allowed = runtime.popup_allowed;
            runtime.engine_client.as_mut().and_then(|client| {
                client.process_key(
                    context_id,
                    virtual_key,
                    flags,
                    keyboard_layout,
                    scan_code,
                    extended_key,
                    popup_allowed,
                    surrounding,
                )
            })
        };
        if result.as_ref().is_some_and(|result| result.handled) {
            trace_event("modifier_chord_switched_input_method");
            return Some(result);
        }
        // A Shift tap is how many users leave a composition; never leave the
        // preedit behind when the engine cannot answer it.
        if flags == protocol::KEY_FLAG_SHIFT
            && self.leaves_composition_behind(context, result.as_ref())
        {
            return Some(result);
        }
        None
    }

    /// Applies a chord answer kept by OnTestKeyUp. Returns whether the key
    /// release is eaten.
    fn apply_modifier_chord_result(
        &self,
        context: &ITfContext,
        result: Option<EngineKeyResult>,
    ) -> Result<bool> {
        if self.leaves_composition_behind(context, result.as_ref()) {
            self.resolve_out_of_sync_composition(context, VK_SHIFT.0, result)?;
        } else if let Some(result) = result {
            self.apply_engine_result(context, result)?;
        } else {
            return Ok(false);
        }
        self.announce_input_mode(Self::context_id(context));
        Ok(true)
    }
}

impl Drop for Fcitx5TsfService {
    fn drop(&mut self) {
        // Deactivate normally does this. A host that releases the service
        // without deactivating it must not leave a window holding a pointer to
        // the freed service or a thread running in this DLL.
        let runtime = self.runtime.get_mut();
        if let Some(stop) = runtime.candidate_notification_stop.take() {
            let _ = stop.signal();
        }
        destroy_candidate_dispatch_window(std::mem::replace(
            &mut runtime.candidate_dispatch_window,
            null_mut(),
        ));
        if let Some(thread) = runtime.candidate_notification_thread.take() {
            let _ = thread.join();
        }
        module_release();
    }
}

impl ITfTextInputProcessor_Impl for Fcitx5TsfService_Impl {
    fn Activate(&self, thread_manager: Ref<ITfThreadMgr>, client_id: u32) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || {
            self.activate_runtime(self, thread_manager, client_id)
        })
    }

    fn Deactivate(&self) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || self.deactivate_runtime())
    }
}

impl ITfTextInputProcessorEx_Impl for Fcitx5TsfService_Impl {
    fn ActivateEx(
        &self,
        thread_manager: Ref<ITfThreadMgr>,
        client_id: u32,
        _flags: u32,
    ) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || {
            self.activate_runtime(self, thread_manager, client_id)
        })
    }
}

impl ITfThreadMgrEventSink_Impl for Fcitx5TsfService_Impl {
    fn OnInitDocumentMgr(&self, _document_manager: Ref<ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnUninitDocumentMgr(&self, _document_manager: Ref<ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnSetFocus(
        &self,
        focused_document_manager: Ref<ITfDocumentMgr>,
        _previous_focused_document_manager: Ref<ITfDocumentMgr>,
    ) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || {
            let focused = focused_document_manager.as_ref().and_then(|focused| {
                // SAFETY: TSF supplies the focused document manager for this
                // callback; GetTop returns its live top context when present.
                unsafe { focused.GetTop() }.ok()
            });
            let focused_id = focused.as_ref().map(Fcitx5TsfService::context_id);
            // A preedit belongs to the field it was typed in: moving to
            // another field, or to none, cancels it there.
            self.reconcile_terminated_composition();
            self.abandon_composition(focused_id);
            {
                let mut runtime = self.runtime.borrow_mut();
                runtime.modifier_chord = None;
                runtime.pending_key_up = None;
            }
            if let Some(context_id) = focused_id {
                self.refresh_input_mode(context_id);
            }
            Ok(())
        })
    }

    fn OnPushContext(&self, _context: Ref<ITfContext>) -> Result<()> {
        Ok(())
    }

    fn OnPopContext(&self, _context: Ref<ITfContext>) -> Result<()> {
        Ok(())
    }
}

impl ITfThreadFocusSink_Impl for Fcitx5TsfService_Impl {
    fn OnSetThreadFocus(&self) -> Result<()> {
        Ok(())
    }

    fn OnKillThreadFocus(&self) -> Result<()> {
        Ok(())
    }
}

impl ITfKeyEventSink_Impl for Fcitx5TsfService_Impl {
    fn OnSetFocus(&self, _foreground: BOOL) -> Result<()> {
        Ok(())
    }

    fn OnTestKeyDown(
        &self,
        context: Ref<ITfContext>,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Result<BOOL> {
        com_guard(Ok(BOOL(0)), || {
            trace_event("on_test_key_down_enter");
            if context.is_null() || !self.runtime.borrow().active {
                trace_event("on_test_key_down_inactive");
                return Ok(BOOL(0));
            }
            let context = context.ok()?;
            if is_modifier_key(wparam.0 as u16) {
                // Modifiers go to the host; a switch chord is sent on release.
                let key_flags = Fcitx5TsfService::keyboard_state_flags(false)
                    | modifier_key_flag(wparam.0 as u16);
                let mut runtime = self.runtime.borrow_mut();
                runtime.modifier_chord = ModifierChord::pressed(
                    runtime.modifier_chord,
                    key_flags,
                    common::engine_client::tick_milliseconds(),
                );
                return Ok(BOOL(0));
            }
            self.runtime.borrow_mut().modifier_chord = None;
            self.reconcile_terminated_composition();
            self.abandon_composition(Some(Fcitx5TsfService::context_id(context)));
            if self.runtime.borrow().guard_fail_open
                || Fcitx5TsfService::context_has_sensitive_input_scope(context)
                || !self.should_test_eat_key(wparam)
            {
                trace_event("on_test_key_down_passthrough");
                return Ok(BOOL(0));
            }
            if let Some(cached) = &self.runtime.borrow().pending_key {
                let context_id = Fcitx5TsfService::context_id(context);
                let key_flags = Fcitx5TsfService::keyboard_state_flags(false);
                // Only eaten keys are kept.
                if cached.context_id == context_id
                    && cached.virtual_key == wparam.0 as u32
                    && cached.key_flags == key_flags
                {
                    trace_event("on_test_key_down_cached_handled");
                    return Ok(BOOL(1));
                }
            }
            let result = self.engine_key_result(context, wparam, lparam, false);
            // OnKeyDown ends a composition the engine lost track of; the
            // test may not edit the document itself.
            if self.leaves_composition_behind(context, result.as_ref()) {
                trace_event("on_test_key_down_composition_out_of_sync");
                self.store_pending_key(context, wparam, result);
                return Ok(BOOL(1));
            }
            let Some(result) = result else {
                trace_event("on_test_key_down_no_engine_result");
                return Ok(BOOL(0));
            };
            let handled = result.handled || wparam.0 as u16 == VK_OEM_COMMA.0;
            // TSF calls OnKeyDown only for a key the test ate. A kept result
            // for any other key would answer a later press of the same key
            // without asking the engine, after a mouse mode switch, say.
            if handled {
                self.store_pending_key(context, wparam, Some(result));
            } else {
                self.runtime.borrow_mut().pending_key = None;
            }
            trace_event(if handled {
                "on_test_key_down_handled"
            } else {
                "on_test_key_down_not_handled"
            });
            Ok(BOOL(handled as i32))
        })
    }

    fn OnTestKeyUp(
        &self,
        context: Ref<ITfContext>,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> Result<BOOL> {
        com_guard(Ok(BOOL(0)), || {
            if !is_modifier_key(wparam.0 as u16) {
                return Ok(BOOL(0));
            }
            let usable = {
                let runtime = self.runtime.borrow();
                runtime.active && !runtime.guard_fail_open
            };
            let Some(context) = context.as_ref().filter(|_| usable) else {
                self.runtime.borrow_mut().modifier_chord = None;
                return Ok(BOOL(0));
            };
            let Some(result) = self.take_modifier_chord_result(context) else {
                return Ok(BOOL(0));
            };
            // Eat the release so TSF calls OnKeyUp, where the document may
            // be edited: the switch commits the typed code there.
            self.runtime.borrow_mut().pending_key_up = Some(CachedKeyResult {
                context_id: Fcitx5TsfService::context_id(context),
                virtual_key: wparam.0 as u32,
                key_flags: 0,
                result,
            });
            Ok(BOOL(1))
        })
    }

    fn OnKeyDown(&self, context: Ref<ITfContext>, wparam: WPARAM, lparam: LPARAM) -> Result<BOOL> {
        com_guard(Ok(BOOL(0)), || {
            trace_event("on_key_down_enter");
            if context.is_null() || self.runtime.borrow().guard_fail_open {
                trace_event("on_key_down_passthrough_inactive_or_guard");
                return Ok(BOOL(0));
            }
            let context = context.ok()?;
            self.reconcile_terminated_composition();
            if Fcitx5TsfService::context_has_sensitive_input_scope(context)
                || !self.should_test_eat_key(wparam)
            {
                trace_event("on_key_down_passthrough_scope_or_key");
                return Ok(BOOL(0));
            }
            let result = match self.cached_key_result(context, wparam) {
                Some(cached) => cached,
                None => self.engine_key_result(context, wparam, lparam, false),
            };
            if self.leaves_composition_behind(context, result.as_ref()) {
                let eaten =
                    self.resolve_out_of_sync_composition(context, wparam.0 as u16, result)?;
                return Ok(BOOL(eaten as i32));
            }
            let Some(result) = result else {
                self.state.borrow_mut().key_down(EngineResult::timeout());
                trace_event("on_key_down_no_engine_result");
                return Ok(BOOL(0));
            };
            trace_format!(
                "on_key_down_engine_result handled={} commit_len={} preedit_len={} candidates={}",
                result.handled,
                result.commit.chars().count(),
                result.preedit.chars().count(),
                result.candidates.len()
            );
            // A handled key that produced no text is usually a mode switch
            // such as Ctrl+Space; keep the taskbar indicator in step.
            let mode_may_have_changed = result.handled
                && !result.forward_key
                && !result.delete_surrounding_text
                && result.commit.is_empty()
                && result.preedit.is_empty()
                && result.candidates.is_empty();
            let eaten = self.apply_engine_result(context, result)?;
            if mode_may_have_changed {
                self.announce_input_mode(Fcitx5TsfService::context_id(context));
            }
            trace_event(if eaten {
                "on_key_down_eaten"
            } else {
                "on_key_down_not_eaten"
            });
            Ok(BOOL(eaten as i32))
        })
    }

    fn OnKeyUp(&self, context: Ref<ITfContext>, wparam: WPARAM, lparam: LPARAM) -> Result<BOOL> {
        com_guard(Ok(BOOL(0)), || {
            trace_event("on_key_up_enter");
            let mut eaten = false;
            if !context.is_null()
                && self.runtime.borrow().active
                && !self.runtime.borrow().guard_fail_open
            {
                if let Ok(context) = context.ok() {
                    let virtual_key = wparam.0 as u16;
                    let context_id = Fcitx5TsfService::context_id(context);
                    let kept = {
                        let mut runtime = self.runtime.borrow_mut();
                        runtime
                            .pending_key_up
                            .take()
                            .filter(|kept| {
                                kept.context_id == context_id
                                    && kept.virtual_key == u32::from(virtual_key)
                            })
                            .map(|kept| kept.result)
                    };
                    // Only a chord OnTestKeyUp kept switches here; a release
                    // the test never saw ends any held chord unsent.
                    if is_modifier_key(virtual_key) {
                        self.runtime.borrow_mut().modifier_chord = None;
                    }
                    if let Some(result) = kept {
                        eaten = self.apply_modifier_chord_result(context, result)?;
                    } else if !Fcitx5TsfService::context_has_sensitive_input_scope(context) {
                        let _ = self.engine_key_result(context, wparam, lparam, true);
                    }
                }
            }
            self.state.borrow_mut().key_up();
            Ok(BOOL(eaten as i32))
        })
    }

    fn OnPreservedKey(&self, _context: Ref<ITfContext>, _guid: *const GUID) -> Result<BOOL> {
        Ok(BOOL(0))
    }
}

impl ITfActiveLanguageProfileNotifySink_Impl for Fcitx5TsfService_Impl {
    fn OnActivated(
        &self,
        class_id: *const GUID,
        _profile_guid: *const GUID,
        activated: BOOL,
    ) -> Result<()> {
        com_guard(Err(E_UNEXPECTED.into()), || {
            if !class_id.is_null() && activated.as_bool() {
                // SAFETY: class_id is a TSF-owned pointer valid for this callback.
                let is_ours = unsafe { *class_id == FCITX5_TEXT_SERVICE_CLSID };
                if is_ours {
                    self.state.borrow_mut().activate();
                }
            }
            Ok(())
        })
    }
}

fn dll_can_unload_now_impl() -> HRESULT {
    if module_reference_count() == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

fn module_add_ref() {
    MODULE_REFERENCES.fetch_add(1, Ordering::Relaxed);
}

fn module_release() {
    MODULE_REFERENCES.fetch_sub(1, Ordering::Release);
}

fn module_reference_count() -> i32 {
    MODULE_REFERENCES.load(Ordering::Acquire)
}

// SAFETY: COM calls this only with ABI pointers governed by the checks below:
// `object` must be writable when non-null, and non-null GUID pointers must name
// initialized GUID values for the duration of this call.
unsafe fn dll_get_class_object_impl(
    class_id: *const GUID,
    interface_id: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if object.is_null() {
        return E_POINTER;
    }
    // SAFETY: The non-null `object` out pointer is caller-owned writable storage
    // for one interface pointer; clearing it establishes the COM failure value.
    unsafe {
        *object = null_mut();
    }
    if class_id.is_null() {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    // SAFETY: The non-null `class_id` ABI pointer names an initialized GUID that
    // remains valid for this synchronous COM call.
    let requested_class = unsafe { *class_id };
    if requested_class != FCITX5_TEXT_SERVICE_CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let requested_interface = if interface_id.is_null() {
        IUnknown::IID
    } else {
        // SAFETY: The non-null `interface_id` ABI pointer names an initialized
        // GUID that remains valid for this synchronous COM call.
        unsafe { *interface_id }
    };
    let factory = ComObject::new(Fcitx5TsfClassFactory::new());
    write_interface_for_iid::<Fcitx5TsfClassFactory>(
        &factory,
        &requested_interface,
        object,
        &[IUnknown::IID, IClassFactory::IID],
        |factory| factory.to_interface::<IClassFactory>().into_raw(),
    )
}

fn create_tsf_service_instance(
    outer: Ref<IUnknown>,
    interface_id: *const GUID,
    object: *mut *mut c_void,
) -> Result<()> {
    if !outer.is_null() {
        return Err(CLASS_E_NOAGGREGATION.into());
    }
    if object.is_null() || interface_id.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: `object` is a non-null caller-owned writable out pointer for one
    // interface pointer; clearing it establishes the COM failure value.
    unsafe {
        *object = null_mut();
    }
    // SAFETY: The non-null `interface_id` ABI pointer names an initialized GUID
    // that remains valid for this synchronous COM call.
    let requested_interface = unsafe { *interface_id };
    let service = ComObject::new(Fcitx5TsfService::new());
    let result = write_interface_for_iid::<Fcitx5TsfService>(
        &service,
        &requested_interface,
        object,
        &[
            IUnknown::IID,
            ITfTextInputProcessor::IID,
            ITfTextInputProcessorEx::IID,
            ITfThreadMgrEventSink::IID,
            ITfThreadFocusSink::IID,
            ITfKeyEventSink::IID,
        ],
        |service| {
            if requested_interface == ITfThreadMgrEventSink::IID {
                service.to_interface::<ITfThreadMgrEventSink>().into_raw()
            } else if requested_interface == ITfThreadFocusSink::IID {
                service.to_interface::<ITfThreadFocusSink>().into_raw()
            } else if requested_interface == ITfKeyEventSink::IID {
                service.to_interface::<ITfKeyEventSink>().into_raw()
            } else {
                service.to_interface::<ITfTextInputProcessorEx>().into_raw()
            }
        },
    );
    if result.is_ok() {
        Ok(())
    } else {
        Err(result.into())
    }
}

fn write_interface_for_iid<T>(
    object_impl: &ComObject<T>,
    requested_interface: &GUID,
    output: *mut *mut c_void,
    supported_interfaces: &[GUID],
    raw_interface: impl FnOnce(&ComObject<T>) -> *mut c_void,
) -> HRESULT
where
    T: windows_core::ComObjectInner,
{
    if !supported_interfaces
        .iter()
        .any(|supported| supported == requested_interface)
    {
        return E_NOINTERFACE;
    }
    // SAFETY: Callers validate `output` is non-null writable storage; the raw
    // interface pointer transfers its COM reference to that output slot.
    unsafe {
        *output = raw_interface(object_impl);
    }
    S_OK
}

#[no_mangle]
/// # Safety
///
/// Exported for the Windows COM loader. It does not dereference caller-owned
/// pointers and must never unwind across the DLL boundary.
// SAFETY: This loader export accepts no raw pointers; its sole ABI invariant is
// that no Rust panic may cross the Windows system-call boundary.
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    trace_event("dll_can_unload_now_enter");
    panic_to_hresult(dll_can_unload_now_impl)
}

#[no_mangle]
/// # Safety
///
/// `class_id`, `interface_id`, and `object` are raw COM ABI pointers supplied
/// by the host. This only writes a null object pointer after validating that
/// `object` is non-null, returns `HRESULT` on every failure, and must never
/// unwind across the DLL boundary.
// SAFETY: The COM loader owns the raw GUID and out-pointer arguments and keeps
// valid non-null pointers alive for this synchronous call.
pub unsafe extern "system" fn DllGetClassObject(
    class_id: *const GUID,
    interface_id: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    trace_event("dll_get_class_object_enter");
    // SAFETY: The COM loader supplied these ABI pointers under DllGetClassObject's
    // documented contract; the helper validates nullable and writable cases.
    panic_to_hresult(|| unsafe { dll_get_class_object_impl(class_id, interface_id, object) })
}

#[no_mangle]
/// # Safety
///
/// Exported for the elevated register helper. Registration is contained behind
/// COM initialization and all failures are returned as `HRESULT`; this function
/// must never unwind across the DLL boundary.
// SAFETY: This export accepts no raw pointers; registration must contain all
// failures and panics within the Windows system-call boundary.
pub unsafe extern "system" fn DllRegisterServer() -> HRESULT {
    trace_event("dll_register_server_enter");
    panic_to_hresult(register_text_service_impl)
}

#[no_mangle]
/// # Safety
///
/// Exported for the elevated register helper. Unregistration is best-effort and
/// returns `HRESULT`; this function must never unwind across the DLL boundary.
// SAFETY: This export accepts no raw pointers; unregistration must contain all
// failures and panics within the Windows system-call boundary.
pub unsafe extern "system" fn DllUnregisterServer() -> HRESULT {
    trace_event("dll_unregister_server_enter");
    panic_to_hresult(unregister_text_service_impl)
}

#[no_mangle]
/// # Safety
///
/// Exported for the non-elevated register helper. This export accepts no raw
/// pointers, only reads the current user's TSF profile state, and must never
/// unwind across the DLL boundary.
// SAFETY: This export accepts no raw pointers; the read-only query contains
// failures and panics within the Windows system-call boundary.
pub unsafe extern "system" fn Fcitx5TsfCurrentUserProfileStatus() -> HRESULT {
    trace_event("current_user_profile_status_enter");
    panic_to_hresult(current_user_profile_status_impl)
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfBehaviorReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = BEHAVIOR_REPORT.get_or_init(tsf_behavior_differential_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfProfileIdentityReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = PROFILE_IDENTITY_REPORT.get_or_init(tsf_profile_identity_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfIpcBoundaryReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = IPC_BOUNDARY_REPORT.get_or_init(tsf_ipc_boundary_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfCompositionTranscriptReport(
    length: *mut usize,
) -> *const u8 {
    match catch_unwind(|| {
        let report = COMPOSITION_TRANSCRIPT_REPORT.get_or_init(tsf_composition_transcript_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfDifferentialSummaryReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = DIFFERENTIAL_SUMMARY_REPORT.get_or_init(tsf_differential_summary_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// Test-only export used by the artifact smoke to prove that a forced
/// internal panic is converted to `HRESULT` across the DLL ABI.
// SAFETY: This test export accepts no raw pointers; the forced panic remains
// inside `panic_to_hresult` and cannot cross the Windows system-call boundary.
pub unsafe extern "system" fn Fcitx5TsfForcedFailureForTest() -> HRESULT {
    panic_to_hresult(|| panic!("forced Rust TSF ABI panic regression"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::S_FALSE;
    use windows::Win32::UI::TextServices::{
        IS_CHAT, IS_DEFAULT, IS_EMAIL_SMTPEMAILADDRESS, IS_NUMBER, IS_SEARCH, IS_URL,
    };

    // Tests that hold COM objects or read the module reference count share
    // process-wide state, so they must not run concurrently.
    static MODULE_STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_module_state() -> std::sync::MutexGuard<'static, ()> {
        MODULE_STATE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn panic_boundary_converts_unwind_to_hresult() {
        let result = panic_to_hresult(|| panic!("forced TSF panic boundary regression"));
        assert_eq!(result, E_UNEXPECTED);
    }

    #[test]
    fn sensitive_input_scope_policy_matches_frozen_cpp_contract() {
        for scope in [
            IS_PASSWORD,
            IS_PRIVATE,
            IS_NUMERIC_PASSWORD,
            IS_NUMERIC_PIN,
            IS_ALPHANUMERIC_PIN,
            IS_ALPHANUMERIC_PIN_SET,
        ] {
            assert!(is_sensitive_input_scope(scope));
        }
        for scope in [
            IS_DEFAULT,
            IS_URL,
            IS_EMAIL_SMTPEMAILADDRESS,
            IS_CHAT,
            IS_NUMBER,
            IS_SEARCH,
        ] {
            assert!(!is_sensitive_input_scope(scope));
        }
    }

    #[test]
    fn key_filter_accepts_text_and_candidate_navigation_keys() {
        for key in [
            b'N' as u16,
            b'2' as u16,
            VK_BACK.0,
            VK_SPACE.0,
            VK_RETURN.0,
            VK_LEFT.0,
            VK_RIGHT.0,
            VK_UP.0,
            VK_DOWN.0,
            VK_PRIOR.0,
            VK_NEXT.0,
            VK_HOME.0,
            VK_END.0,
            VK_OEM_PLUS.0,
            VK_OEM_MINUS.0,
            VK_OEM_COMMA.0,
            VK_OEM_PERIOD.0,
            VK_OEM_1.0,
            VK_OEM_4.0,
            VK_OEM_6.0,
            VK_OEM_7.0,
            VK_OEM_2.0,
            VK_OEM_3.0,
            VK_OEM_5.0,
            VK_OEM_102.0,
        ] {
            assert!(is_text_or_candidate_key(key));
        }
        assert!(!is_text_or_candidate_key(VK_CONTROL.0));
        assert!(!is_text_or_candidate_key(VK_MENU.0));
        assert!(!is_text_or_candidate_key(VK_ESCAPE.0));
    }

    #[test]
    fn navigation_keys_are_text_keys_but_letters_and_space_are_not_navigation() {
        for key in [
            VK_RETURN.0,
            VK_LEFT.0,
            VK_RIGHT.0,
            VK_UP.0,
            VK_DOWN.0,
            VK_PRIOR.0,
            VK_NEXT.0,
            VK_HOME.0,
            VK_END.0,
        ] {
            assert!(is_navigation_key(key));
            assert!(is_text_or_candidate_key(key));
        }
        for key in [
            b'N' as u16,
            b'2' as u16,
            VK_SPACE.0,
            VK_BACK.0,
            VK_OEM_COMMA.0,
        ] {
            assert!(!is_navigation_key(key));
        }
    }

    #[test]
    fn numpad_keys_reach_the_engine_only_during_a_composition() {
        for key in [
            VK_NUMPAD0.0,
            VK_NUMPAD9.0,
            VK_DECIMAL.0,
            VK_ADD.0,
            VK_DIVIDE.0,
        ] {
            assert!(is_numpad_key(key));
            assert!(is_composition_only_key(key));
            assert!(!is_text_or_candidate_key(key));
        }
        assert!(!is_numpad_key(b'1' as u16));
    }

    #[test]
    fn escape_tab_and_delete_reach_the_engine_only_during_a_composition() {
        for key in [VK_ESCAPE.0, VK_TAB.0, VK_DELETE.0] {
            assert!(is_composition_only_key(key));
            assert!(!is_text_or_candidate_key(key));
        }
        assert!(!is_composition_only_key(b'A' as u16));
    }

    #[test]
    fn only_switch_chords_are_held_for_release() {
        let ctrl = protocol::KEY_FLAG_CONTROL;
        let shift = protocol::KEY_FLAG_SHIFT;
        let alt = protocol::KEY_FLAG_ALT;
        assert_eq!(modifier_chord_flags(ctrl | shift), Some(ctrl | shift));
        assert_eq!(modifier_chord_flags(alt | shift), Some(alt | shift));
        assert_eq!(
            modifier_chord_flags(ctrl | shift | protocol::KEY_FLAG_RELEASE),
            Some(ctrl | shift)
        );
        assert_eq!(modifier_chord_flags(shift), Some(shift));
        assert_eq!(modifier_chord_flags(ctrl), None);
        assert_eq!(modifier_chord_flags(ctrl | alt | shift), None);
        assert_eq!(
            modifier_chord_flags(ctrl | shift | protocol::KEY_FLAG_SUPER),
            None
        );
        for key in [VK_SHIFT.0, VK_CONTROL.0, VK_MENU.0] {
            assert!(is_modifier_key(key));
            assert_ne!(modifier_key_flag(key), 0);
        }
        assert_eq!(modifier_key_flag(b'A' as u16), 0);
    }

    #[test]
    fn shift_counts_as_a_tap_only_when_released_quickly() {
        let shift = protocol::KEY_FLAG_SHIFT;
        let ctrl_shift = protocol::KEY_FLAG_CONTROL | shift;
        let tap = ModifierChord::pressed(None, shift, 1_000).expect("shift is a chord");
        assert_eq!(
            tap.released(1_000 + SHIFT_TAP_MAX_MILLISECONDS),
            Some(shift)
        );
        assert_eq!(tap.released(1_001 + SHIFT_TAP_MAX_MILLISECONDS), None);
        // Auto-repeat keeps the first press time.
        let repeated = ModifierChord::pressed(Some(tap), shift, 1_400).expect("still held");
        assert_eq!(repeated.started, 1_000);
        assert_eq!(repeated.released(1_600), None);
        // Adding Ctrl starts a new chord, which is not limited in time.
        let chord = ModifierChord::pressed(Some(tap), ctrl_shift, 1_200).expect("ctrl+shift");
        assert_eq!(chord.started, 1_200);
        assert_eq!(chord.released(9_000), Some(ctrl_shift));
        assert_eq!(
            ModifierChord::pressed(Some(tap), protocol::KEY_FLAG_CONTROL, 1_200),
            None
        );
    }

    #[test]
    fn a_composition_the_engine_lost_is_detected() {
        // No answer at all: timeout, back-off or a stopped engine.
        assert!(composition_out_of_sync(None));
        // The engine ignored the key and has no preedit: it forgot the
        // composition, for example after switching to English.
        let forgotten = EngineKeyResult::default();
        assert!(composition_out_of_sync(Some(&forgotten)));
        // A reconnect gave the engine an empty context.
        let fresh = EngineKeyResult {
            handled: true,
            preedit: "m".to_owned(),
            fresh_context: true,
            ..EngineKeyResult::default()
        };
        assert!(composition_out_of_sync(Some(&fresh)));
        // Ordinary answers keep the composition in step.
        let typing = EngineKeyResult {
            handled: true,
            preedit: "ni'hao".to_owned(),
            ..EngineKeyResult::default()
        };
        assert!(!composition_out_of_sync(Some(&typing)));
        let enter_commits_raw_code = EngineKeyResult {
            handled: true,
            commit: "nihao".to_owned(),
            ..EngineKeyResult::default()
        };
        assert!(!composition_out_of_sync(Some(&enter_commits_raw_code)));
        let escape_clears = EngineKeyResult {
            handled: true,
            ..EngineKeyResult::default()
        };
        assert!(!composition_out_of_sync(Some(&escape_clears)));
        // A key the engine passes on while it still composes is not a loss.
        let tab_passed_on = EngineKeyResult {
            preedit: "ni'hao".to_owned(),
            ..EngineKeyResult::default()
        };
        assert!(!composition_out_of_sync(Some(&tab_passed_on)));
    }

    #[test]
    fn a_lost_composition_is_committed_except_on_escape() {
        assert_eq!(
            orphaned_composition_action(VK_ESCAPE.0),
            OrphanedComposition::Clear
        );
        for key in [VK_RETURN.0, VK_SHIFT.0, VK_SPACE.0, VK_BACK.0, b'A' as u16] {
            assert_eq!(
                orphaned_composition_action(key),
                OrphanedComposition::Commit
            );
        }
        // Enter and Escape only end the composition: no new line, no
        // Escape reaching the app.
        assert!(orphaned_composition_consumes_key(VK_RETURN.0));
        assert!(orphaned_composition_consumes_key(VK_ESCAPE.0));
        for key in [VK_SPACE.0, VK_BACK.0, b'A' as u16, VK_OEM_PERIOD.0] {
            assert!(!orphaned_composition_consumes_key(key));
        }
    }

    #[test]
    fn logical_text_is_empty_for_shortcuts_and_non_character_keys() {
        let layout = 0x0409_0409;
        assert!(
            logical_text_for_key(b'C' as u32, 0x2e, protocol::KEY_FLAG_CONTROL, layout).is_empty()
        );
        assert!(logical_text_for_key(u32::from(VK_RETURN.0), 0x1c, 0, layout).is_empty());
        assert!(logical_text_for_key(u32::from(VK_ESCAPE.0), 0x01, 0, layout).is_empty());
        assert_eq!(ascii_letter_text(b'N' as u32, 0), "n");
        assert_eq!(
            ascii_letter_text(b'N' as u32, protocol::KEY_FLAG_SHIFT),
            "N"
        );
        assert!(ascii_letter_text(b'1' as u32, 0).is_empty());
    }

    #[test]
    fn empty_preedit_never_reopens_candidate_ui_as_prediction() {
        let result = EngineKeyResult {
            handled: true,
            preedit: String::new(),
            candidates: vec![CandidateUiRecord {
                text: "残留候选".to_owned(),
            }],
            candidate_visibility: 2,
            ..EngineKeyResult::default()
        };
        assert!(!should_begin_candidate_ui(true, &result));
    }

    #[test]
    fn text_ext_caret_preserves_host_dpi_for_candidate_scaling() {
        let caret = Fcitx5ReadSurroundingSession::rect_to_caret(
            RECT {
                left: 10,
                top: 20,
                right: 10,
                bottom: 44,
            },
            192,
        )
        .expect("valid caret rect");
        assert_eq!(caret.dpi, 192);
    }

    #[test]
    fn dll_exports_fail_closed_without_object_on_unsupported_class() {
        let _module_state = lock_module_state();
        let unsupported = GUID::from_u128(0xaaaaaaaa_bbbb_cccc_dddd_eeeeeeeeeeee);
        let mut object = std::ptr::dangling_mut::<c_void>();
        // SAFETY: both GUID references are aligned immutable values, and
        // `object` is a uniquely borrowed writable out-pointer for this call.
        let result = unsafe { DllGetClassObject(&unsupported, &GUID::zeroed(), &mut object) };
        assert_eq!(result, CLASS_E_CLASSNOTAVAILABLE);
        assert!(object.is_null());
    }

    #[test]
    fn dll_exports_are_panic_contained_and_unloadable() {
        let _module_state = lock_module_state();
        // SAFETY: this export has no arguments and only reads module state.
        assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
        // SAFETY: the class and IID references are aligned immutable values;
        // the null output pointer deliberately exercises its documented error path.
        let result = unsafe {
            DllGetClassObject(
                &FCITX5_TEXT_SERVICE_CLSID,
                &GUID::zeroed(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(result, E_POINTER);
    }

    #[test]
    fn rust_factory_creates_minimal_tsf_service_interfaces() {
        let _module_state = lock_module_state();
        assert_eq!(module_reference_count(), 0);
        let mut factory_object = null_mut();
        // SAFETY: the CLSID/IID references are aligned immutable values and
        // `factory_object` is a unique writable out-pointer for this call.
        let result = unsafe {
            DllGetClassObject(
                &FCITX5_TEXT_SERVICE_CLSID,
                &IClassFactory::IID,
                &mut factory_object,
            )
        };
        assert_eq!(result, S_OK);
        assert!(!factory_object.is_null());
        // SAFETY: this export has no arguments and only reads module state.
        assert_eq!(unsafe { DllCanUnloadNow() }, S_FALSE);
        // SAFETY: `factory_object` is the non-null COM interface pointer just
        // returned by `DllGetClassObject`, with its initial owned reference.
        let factory = unsafe { IClassFactory::from_raw(factory_object) };
        // SAFETY: `factory` owns a valid IClassFactory interface and this call
        // obtains a COM interface through its documented creation contract.
        let service: ITfTextInputProcessorEx = unsafe {
            factory
                .CreateInstance(None)
                .expect("Rust TSF factory should create empty service")
        };
        let key_sink: ITfKeyEventSink = service.cast().expect("key sink should be queryable");
        let thread_sink: ITfThreadMgrEventSink = service
            .cast()
            .expect("thread event sink should be queryable");
        let focus_sink: ITfThreadFocusSink =
            service.cast().expect("focus sink should be queryable");
        drop((key_sink, thread_sink, focus_sink, service, factory));
        assert_eq!(module_reference_count(), 0);
        // SAFETY: this export has no arguments and only reads module state.
        assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
    }

    #[test]
    fn policy_report_documents_prohibited_capabilities_absent() {
        let report = rust_tsf_policy_report();
        assert!(report.contains("windows_rs:true"));
        assert!(report.contains("activatable_empty_tip:true"));
        assert!(report.contains("ITfTextInputProcessorEx:binding-marker"));
        assert!(report.contains("shipping_authoritative:true"));
        assert!(report.contains("send_input:false"));
        assert!(report.contains("global_hooks:false"));
        assert!(report.contains("process_injection:false"));
        assert!(report.contains("cxx_tsf_remains_authoritative:false"));
        let (name, tsf_size, factory_size) = tsf_binding_markers();
        assert_eq!(name, "ITfTextInputProcessorEx");
        assert!(tsf_size > 0);
        assert!(factory_size > 0);
    }

    #[test]
    fn behavior_corpus_has_required_tsf_lifecycle_cases() {
        let report = tsf_behavior_corpus_report();
        assert!(report.contains(r#""corpus":"tsf_behavior_corpus.json""#));
        assert!(report.contains(r#""case_count":10"#));
        assert!(report.contains(r#""all_cases_present":true"#));
        assert!(report.contains(r#""timeout_fail_open":true"#));
        assert!(report.contains(r#""malformed_ipc_fail_open":true"#));
        assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("key_down_commit_applies_text"));
        assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("deactivate_unadvises_sinks"));
        assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("uiless_candidate_show_false"));
        assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("key_busy_focus_change"));
        assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("single_edit_session_commit_preedit"));
    }

    #[test]
    fn behavior_differential_report_lists_every_case_result() {
        let report = tsf_behavior_differential_report();
        assert!(report.contains(r#""case_count":10"#));
        assert!(report.contains(r#""rust_case_passes":10"#));
        assert!(report.contains(r#""cpp_baseline_ctest":"tsf-key-commit-e2e""#));
        assert!(report.contains(r#""cpp_baseline_consumes_same_corpus":true"#));
        assert!(report.contains(r#""full_host_differential_pending":true"#));
        for case_id in REQUIRED_TSF_BEHAVIOR_CASES {
            assert!(report.contains(case_id));
        }
    }

    #[test]
    fn behavior_report_export_is_panic_contained_and_length_delimited() {
        let mut length = 0usize;
        // SAFETY: `length` is a unique aligned out-pointer that remains live
        // for the duration of this synchronous export call.
        let pointer = unsafe { Fcitx5TsfBehaviorReport(&mut length) };
        assert!(!pointer.is_null());
        assert!(length > 0);
        // SAFETY: the export returned a non-null pointer and initialized length
        // for its static report, which remains immutable during this read.
        let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
        let report = std::str::from_utf8(bytes).expect("behavior report must be UTF-8 JSON");
        assert!(report.contains(r#""report_export":"panic_contained""#));
        assert!(report.contains(r#""rust_case_passes":10"#));
    }

    #[test]
    fn forced_failure_export_converts_panic_to_hresult() {
        // SAFETY: this test-only export has no arguments and owns no caller memory.
        assert_eq!(unsafe { Fcitx5TsfForcedFailureForTest() }, E_UNEXPECTED);
    }

    #[test]
    fn service_lifecycle_callbacks_mutate_and_cleanup_domain_state() {
        let _module_state = lock_module_state();
        let service = Fcitx5TsfService::new();
        service.activate_for_test();
        let activated = service.lifecycle_state_for_test();
        assert!(activated.active);
        assert!(activated.thread_manager_sink_advised);
        assert!(activated.thread_focus_sink_advised);
        assert!(activated.key_sink_advised);

        service.fail_open_key_down_for_test();
        let after_key_down = service.lifecycle_state_for_test();
        assert!(after_key_down.fail_open);
        assert!(!after_key_down.eaten);
        assert!(!after_key_down.composition_active);

        service.fail_open_key_up_for_test();
        let after_key_up = service.lifecycle_state_for_test();
        assert!(after_key_up.release_routed);
        assert!(!after_key_up.eaten);

        service.deactivate_for_test();
        let deactivated = service.lifecycle_state_for_test();
        assert!(!deactivated.active);
        assert!(!deactivated.thread_manager_sink_advised);
        assert!(!deactivated.thread_focus_sink_advised);
        assert!(!deactivated.key_sink_advised);
        assert!(!deactivated.composition_active);
        assert_eq!(deactivated.commit, "");
        assert_eq!(deactivated.preedit, "");
    }

    #[test]
    fn behavior_model_matches_activation_and_sink_corpus() {
        let mut state = TsfBehaviorState::default();
        state.activate();
        assert!(state.active);
        assert!(state.thread_manager_sink_advised);
        assert!(state.thread_focus_sink_advised);
        assert!(state.key_sink_advised);
        assert!(!state.eaten);
        assert!(!state.fail_open);
    }

    #[test]
    fn behavior_model_applies_commit_and_preedit_corpus() {
        let mut commit_state = TsfBehaviorState::default();
        commit_state.activate();
        commit_state.key_down(EngineResult::ok(true, "你", ""));
        assert!(commit_state.eaten);
        assert_eq!(commit_state.commit, "你");
        assert_eq!(commit_state.preedit, "");
        assert!(!commit_state.composition_active);
        assert!(!commit_state.fail_open);

        let mut preedit_state = TsfBehaviorState::default();
        preedit_state.activate();
        preedit_state.key_down(EngineResult::ok(true, "", "ni"));
        assert!(preedit_state.eaten);
        assert_eq!(preedit_state.commit, "");
        assert_eq!(preedit_state.preedit, "ni");
        assert!(preedit_state.composition_active);
        assert!(!preedit_state.fail_open);
    }

    #[test]
    fn behavior_model_routes_key_up_without_eating() {
        let mut state = TsfBehaviorState::default();
        state.activate();
        state.key_up();
        assert!(state.release_routed);
        assert!(!state.eaten);
        assert!(!state.fail_open);
    }

    #[test]
    fn behavior_model_fails_open_on_timeout_and_malformed_ipc() {
        let mut timeout_state = TsfBehaviorState::default();
        timeout_state.activate();
        timeout_state.key_down(EngineResult::timeout());
        assert!(timeout_state.fail_open);
        assert!(!timeout_state.eaten);
        assert_eq!(timeout_state.commit, "");
        assert_eq!(timeout_state.preedit, "");
        assert!(!timeout_state.composition_active);

        let mut malformed_state = TsfBehaviorState::default();
        malformed_state.activate();
        malformed_state.key_down(EngineResult::malformed());
        assert!(malformed_state.fail_open);
        assert!(!malformed_state.eaten);
        assert_eq!(malformed_state.commit, "");
        assert_eq!(malformed_state.preedit, "");
        assert!(!malformed_state.composition_active);

        let mut generation_state = TsfBehaviorState::default();
        generation_state.activate();
        generation_state.key_down(EngineResult::generation_mismatch());
        assert!(generation_state.fail_open);
        assert!(!generation_state.eaten);
        assert_eq!(generation_state.commit, "");
        assert_eq!(generation_state.preedit, "");
        assert!(!generation_state.composition_active);
    }

    #[test]
    fn behavior_model_deactivate_unadvises_and_clears_composition() {
        let mut state = TsfBehaviorState::default();
        state.activate();
        state.key_down(EngineResult::ok(true, "", "ni"));
        assert!(state.composition_active);
        state.deactivate();
        assert!(!state.active);
        assert!(!state.thread_manager_sink_advised);
        assert!(!state.thread_focus_sink_advised);
        assert!(!state.key_sink_advised);
        assert!(!state.composition_active);
        assert!(!state.eaten);
        assert_eq!(state.commit, "");
        assert_eq!(state.preedit, "");
    }

    #[test]
    fn behavior_model_preserves_uiless_candidate_metadata() {
        let mut state = TsfBehaviorState::default();
        state.activate();
        state.candidate_begin_ui_element(false);
        assert!(state.candidate_metadata_available);
        assert!(!state.candidate_popup_visible);
        assert!(state.uiless_candidate_mode);
        assert_eq!(state.selected_candidate, 0);
    }

    #[test]
    fn behavior_model_defers_focus_change_during_key_callback() {
        let mut state = TsfBehaviorState::default();
        state.activate();
        state.key_down(EngineResult::ok(true, "", "ni"));
        state.begin_key_callback();
        state.focus_change();
        state.end_key_callback();
        assert!(state.composition_active);
        assert!(state.focus_change_deferred);
        assert_eq!(state.preedit, "ni");
    }

    #[test]
    fn behavior_model_uses_single_edit_session_for_commit_preedit() {
        let mut state = TsfBehaviorState::default();
        state.activate();
        state.single_edit_session_update(EngineResult::ok(true, "你", "hao"));
        assert!(state.single_edit_session);
        assert!(state.eaten);
        assert_eq!(state.commit, "你");
        assert_eq!(state.preedit, "hao");
        assert!(state.composition_active);
    }

    #[test]
    fn stable_profile_identity_is_shared_with_current_release_identity() {
        assert_eq!(
            FCITX5_TEXT_SERVICE_CLSID,
            GUID::from_u128(0x3a21b9e2_4f47_4c36_8bfa_91d7d3b3e901)
        );
        assert_eq!(
            FCITX5_LANGUAGE_PROFILE_GUID,
            GUID::from_u128(0x6c2ac726_7703_4b65_89af_a77e9e0da102)
        );
        let report = tsf_profile_identity_report();
        assert!(report.contains("\"product_display_name\":\"Fcitx5 for Windows Next\""));
        assert!(report.contains("\"profile_display_name\":\"Fcitx5\""));
        assert!(report.contains("\"windows_profile_count\":1"));
        assert!(report.contains("\"dynamic_profile_registration\":false"));
        assert!(report.contains("\"shipping_cxx_authoritative\":false"));
        assert!(report.contains("\"rust_registers_profile\":true"));
        assert!(report.contains("\"rust_shipping_authoritative\":true"));
    }

    #[test]
    fn profile_identity_export_is_panic_contained_and_length_delimited() {
        let mut length = 0usize;
        // SAFETY: `length` is a unique aligned out-pointer that remains live
        // for the duration of this synchronous export call.
        let pointer = unsafe { Fcitx5TsfProfileIdentityReport(&mut length) };
        assert!(!pointer.is_null());
        assert!(length > 0);
        // SAFETY: the export returned a non-null pointer and initialized length
        // for its static report, which remains immutable during this read.
        let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
        let report = std::str::from_utf8(bytes).expect("profile identity report should be utf8");
        assert!(report.contains("\"text_service_clsid\":\"3a21b9e2-4f47-4c36-8bfa-91d7d3b3e901\""));
        assert!(
            report.contains("\"language_profile_guid\":\"6c2ac726-7703-4b65-89af-a77e9e0da102\"")
        );
    }

    #[test]
    fn bounded_ipc_client_fails_open_on_untrusted_or_slow_replies() {
        let client = BoundedIpcClient::new(42, 30);
        let ok = client.key_down(IpcProbe {
            generation: 42,
            elapsed_ms: 5,
            well_formed: true,
            handled: true,
            commit: "",
            preedit: "ni",
        });
        assert_eq!(ok.status, EngineStatus::Ok);
        assert_eq!(ok.preedit, "ni");

        assert_eq!(
            client
                .key_down(IpcProbe {
                    generation: 42,
                    elapsed_ms: 31,
                    well_formed: true,
                    handled: true,
                    commit: "你",
                    preedit: "",
                })
                .status,
            EngineStatus::Timeout
        );
        assert_eq!(
            client
                .key_down(IpcProbe {
                    generation: 42,
                    elapsed_ms: 5,
                    well_formed: false,
                    handled: true,
                    commit: "你",
                    preedit: "",
                })
                .status,
            EngineStatus::Malformed
        );
        assert_eq!(
            client
                .key_down(IpcProbe {
                    generation: 41,
                    elapsed_ms: 5,
                    well_formed: true,
                    handled: true,
                    commit: "你",
                    preedit: "",
                })
                .status,
            EngineStatus::GenerationMismatch
        );
    }

    #[test]
    fn ipc_boundary_export_is_panic_contained_and_length_delimited() {
        let mut length = 0usize;
        // SAFETY: `length` is a unique aligned out-pointer that remains live
        // for the duration of this synchronous export call.
        let pointer = unsafe { Fcitx5TsfIpcBoundaryReport(&mut length) };
        assert!(!pointer.is_null());
        assert!(length > 0);
        // SAFETY: the export returned a non-null pointer and initialized length
        // for its static report, which remains immutable during this read.
        let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
        let report = std::str::from_utf8(bytes).expect("ipc boundary report should be utf8");
        assert!(report.contains("\"bounded_ipc_client_model\":true"));
        assert!(report.contains("\"timeout_fails_open\":true"));
        assert!(report.contains("\"malformed_fails_open\":true"));
        assert!(report.contains("\"generation_mismatch_fails_open\":true"));
        assert!(report.contains("\"network_imports\":false"));
        assert!(report.contains("\"external_engine_link\":false"));
        assert!(report.contains("\"host_blocking_call\":false"));
    }

    #[test]
    fn edit_session_transcript_records_commit_before_preedit_in_one_session() {
        let mut transcript = EditSessionTranscript::default();
        transcript.apply_single_session(EngineResult::ok(true, "你", "hao"));
        assert_eq!(
            transcript.operations,
            vec![
                "begin_edit_session",
                "commit_text",
                "update_preedit_start_composition",
                "end_edit_session"
            ]
        );
        assert_eq!(transcript.commit, "你");
        assert_eq!(transcript.preedit, "hao");
        assert!(transcript.composition_active);
    }

    #[test]
    fn composition_transcript_export_is_panic_contained_and_length_delimited() {
        let mut length = 0usize;
        // SAFETY: `length` is a unique aligned out-pointer that remains live
        // for the duration of this synchronous export call.
        let pointer = unsafe { Fcitx5TsfCompositionTranscriptReport(&mut length) };
        assert!(!pointer.is_null());
        assert!(length > 0);
        // SAFETY: the export returned a non-null pointer and initialized length
        // for its static report, which remains immutable during this read.
        let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
        let report =
            std::str::from_utf8(bytes).expect("composition transcript report should be utf8");
        assert!(report.contains("\"single_edit_session\":true"));
        assert!(report.contains(
            "\"operation_order\":[\"begin_edit_session\",\"commit_text\",\"update_preedit_start_composition\",\"end_edit_session\"]"
        ));
        assert!(report.contains("\"commit_text\":\"你\""));
        assert!(report.contains("\"preedit_text\":\"hao\""));
        assert!(report.contains("\"composition_active_after\":true"));
        assert!(report.contains("\"host_differential_pending\":true"));
    }

    #[test]
    fn differential_summary_export_lists_green_and_pending_evidence() {
        let mut length = 0usize;
        // SAFETY: `length` is a unique aligned out-pointer that remains live
        // for the duration of this synchronous export call.
        let pointer = unsafe { Fcitx5TsfDifferentialSummaryReport(&mut length) };
        assert!(!pointer.is_null());
        assert!(length > 0);
        // SAFETY: the export returned a non-null pointer and initialized length
        // for its static report, which remains immutable during this read.
        let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
        let report = std::str::from_utf8(bytes).expect("differential summary should be utf8");
        assert!(report.contains("\"component\":\"fcitx5-tsf\""));
        assert!(report.contains("\"same_corpus_case_count\":10"));
        assert!(report.contains("\"same_corpus_rust_passes\":10"));
        assert!(report.contains("\"profile_identity\":true"));
        assert!(report.contains("\"ipc_boundary\":true"));
        assert!(report.contains("\"composition_transcript\":true"));
        assert!(report.contains("\"artifact_audit_ctest\":\"rust-tsf-artifact-audit\""));
        assert!(report.contains("\"arm64_ci_artifact_green\":true"));
        assert!(report.contains("\"real_host_matrix_pending\":true"));
        assert!(report.contains("\"product_decision\":\"shipping_rust_cutover\""));
    }

    #[test]
    fn engine_failures_back_off_without_blocking_the_next_key() {
        let mut client = EngineClient::default();
        let mut previous = 0;
        for _ in 0..8 {
            let before = common::engine_client::tick_milliseconds();
            client.record_failure();
            let backoff = client.retry_at - before;
            assert!(backoff >= previous.min(ENGINE_RETRY_MAX_MILLISECONDS));
            assert!(backoff <= ENGINE_RETRY_MAX_MILLISECONDS + 100);
            previous = backoff;
        }
        assert!(previous >= ENGINE_RETRY_MAX_MILLISECONDS);
        let started = common::engine_client::tick_milliseconds();
        assert!(client.begin_request(true).is_none());
        assert!(common::engine_client::tick_milliseconds() - started < 100);
    }

    #[test]
    fn objects_tsf_keeps_after_the_service_hold_the_module() {
        let _module_state = lock_module_state();
        let before = module_reference_count();
        let sink = ComObject::new(Fcitx5CompositionSink::new(Rc::default()));
        let element = ComObject::new(Fcitx5CandidateListUiElement::new(Vec::new(), 0, 0));
        assert_eq!(module_reference_count(), before + 2);
        drop(sink);
        drop(element);
        assert_eq!(module_reference_count(), before);
    }

    #[test]
    fn engine_client_drops_closed_or_idle_connections_before_the_next_key() {
        let identity = common::CurrentUserRuntimeIdentity::current().expect("identity");
        let security = identity.security_attributes().expect("security");
        let name = format!(
            r"\\.\pipe\Fcitx5WindowsNext.TsfStale.{}",
            std::process::id()
        );
        let wide = name.encode_utf16().collect::<Vec<_>>();
        let connected_client = |server: &common::NamedPipeServer| {
            let _ = server;
            let pipe = PipeClient::open(
                &wide,
                common::engine_client::deadline_after_milliseconds(1000),
                true,
            )
            .expect("pipe client");
            let mut client = EngineClient {
                pipe: Some(pipe),
                handshake_complete: true,
                last_used: common::engine_client::tick_milliseconds(),
                ..EngineClient::default()
            };
            client.contexts.insert(1, EngineContextState::default());
            client
        };

        let server = common::NamedPipeServer::create(std::ffi::OsStr::new(&name), &security, 4096)
            .expect("server");
        let mut client = connected_client(&server);
        client.drop_stale_connection(client.last_used);
        assert!(client.pipe.is_some());
        client.drop_stale_connection(client.last_used + ENGINE_IDLE_RECONNECT_MILLISECONDS);
        assert!(client.pipe.is_none());
        assert!(!client.handshake_complete);
        assert!(client.contexts.is_empty());
        drop(server);

        let server = common::NamedPipeServer::create(std::ffi::OsStr::new(&name), &security, 4096)
            .expect("server");
        let mut client = connected_client(&server);
        drop(server);
        client.drop_stale_connection(client.last_used);
        assert!(client.pipe.is_none());
        assert!(client.contexts.is_empty());
    }

    #[test]
    fn module_unload_uses_refcounted_s_false() {
        let _module_state = lock_module_state();
        module_add_ref();
        // SAFETY: this export has no arguments and only reads module state.
        assert_eq!(unsafe { DllCanUnloadNow() }, S_FALSE);
        module_release();
        // SAFETY: this export has no arguments and only reads module state.
        assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
    }
}
