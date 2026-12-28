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
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPEN_CREATE_OPTIONS, REG_SZ, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6464KEY,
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
    ITfCandidateListUIElementBehavior, ITfCandidateListUIElementBehavior_Impl,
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
    TF_AE_NONE, TF_ANCHOR_END, TF_DEFAULT_SELECTION, TF_ES_ASYNCDONTCARE, TF_ES_READ,
    TF_ES_READWRITE, TF_ES_SYNC, TF_SELECTION, TF_SELECTIONSTYLE,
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
const LANG_ZH_TW: u16 = 0x0404;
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
    /// The engine's name for this candidate, which a choice sends back.
    id: u64,
    text: String,
}

#[derive(Clone, Debug, Default)]
struct EngineKeyResult {
    handled: bool,
    commit: String,
    preedit: String,
    candidates: Vec<CandidateUiRecord>,
    selected_candidate: u32,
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
    /// The candidates of the list the host was last given, and that list's
    /// serial number: a choice made in an older list is ignored.
    candidate_ids: Vec<u64>,
    candidate_serial: isize,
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
    /// A menu entry that still works in the background.
    running_task: Option<status_task::RunningTask>,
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
        self.candidate_ids = Vec::new();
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
        self.running_task = None;
    }
}

// TSF keeps the composition sink and the candidate UI element after the
// service is gone, so each holds a module reference: the DLL must not unload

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

mod registration;
use registration::*;
mod behavior_report;
pub use behavior_report::*;
mod key_classify;
use key_classify::*;
mod edit_sessions;
use edit_sessions::*;
mod dll_exports;
pub use dll_exports::*;

mod candidate_dispatch;
use candidate_dispatch::*;
mod engine_client;
use engine_client::*;
mod ui_elements;
use ui_elements::*;
mod service_composition;
mod service_events;
mod service_lifecycle;
mod status_task;
mod width_sign;

#[cfg(test)]
mod tests;
