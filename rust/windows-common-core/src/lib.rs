#![deny(unsafe_op_in_unsafe_fn)]
// 084: per-site SAFETY documentation is enforced by clippy; keep it green.
#![warn(clippy::undocumented_unsafe_blocks)]
// Rust-owned opaque candidate-select client used by the C++ Candidate
// renderer host (078 Stage 1).
mod candidate_select_client;
pub mod engine_client;
pub use candidate_select_client::safe::CandidateSelectClient;

use std::env;
use std::ffi::{c_void, OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const VERSION_FALLBACK: &str = env!("CARGO_PKG_VERSION");
const RELEASE_CHANNEL_FALLBACK: &str = "stable";
const ENDPOINT_MAX_WIDE_UNITS: usize = 32_768;
const SMALL_TEXT_FILE_MAX_BYTES: u64 = 64 * 1024;
const MAX_DWORD_MINUS_ONE: u64 = u32::MAX as u64 - 1;
const IPC_MAGIC: u32 = 0x3457_4346;
const IPC_VERSION: u16 = 14;
const IPC_HEADER_SIZE: usize = 64;
const IPC_MAX_HOT_FRAME_SIZE: usize = 256 * 1024;
/// Settings' configuration request and response (types 13 and 14) may carry
/// a whole configuration description, so they use the control frame limit.
const IPC_MAX_CONTROL_FRAME_SIZE: usize = 1024 * 1024;
const IPC_CONFIG_REQUEST_TYPE: u16 = 13;
const IPC_CONFIG_RESPONSE_TYPE: u16 = 14;
const IPC_STATUS_AREA_RESPONSE_TYPE: u16 = 16;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_SUCCESS: i32 = 0;
const ERROR_TIMEOUT: u32 = 1460;
const KF_FLAG_CREATE: u32 = 0x0000_8000;
const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001usize as *mut c_void;
const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const WAIT_OBJECT_0: u32 = 0;
const DEFAULT_CHARSET: u8 = 1;
const LF_FACESIZE: usize = 32;
static NEXT_LAUNCHER_REQUEST_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_PIPE_CLIENT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct LogFontW {
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u8,
    underline: u8,
    strike_out: u8,
    char_set: u8,
    out_precision: u8,
    clip_precision: u8,
    quality: u8,
    pitch_and_family: u8,
    face_name: [u16; LF_FACESIZE],
}

impl Default for LogFontW {
    fn default() -> Self {
        Self {
            height: 0,
            width: 0,
            escapement: 0,
            orientation: 0,
            weight: 0,
            italic: 0,
            underline: 0,
            strike_out: 0,
            char_set: DEFAULT_CHARSET,
            out_precision: 0,
            clip_precision: 0,
            quality: 0,
            pitch_and_family: 0,
            face_name: [0; LF_FACESIZE],
        }
    }
}

const FOLDERID_LOCAL_APP_DATA: Guid = Guid {
    data1: 0xf1b3_2785,
    data2: 0x6fba,
    data3: 0x4fcf,
    data4: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
};

fn version() -> &'static str {
    option_env!("FCITX_WINDOWS_VERSION").unwrap_or(VERSION_FALLBACK)
}

fn release_channel() -> &'static str {
    option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or(RELEASE_CHANNEL_FALLBACK)
}

fn pipe_prefix() -> &'static str {
    match release_channel() {
        "beta" => "Fcitx5WindowsNext.beta.v2",
        "nightly" => "Fcitx5WindowsNext.nightly.v2",
        _ => "Fcitx5WindowsNext.stable.v2",
    }
}

fn local_object_prefix() -> &'static str {
    match release_channel() {
        "beta" => "Fcitx5WindowsNext.Beta",
        "nightly" => "Fcitx5WindowsNext.Nightly",
        _ => "Fcitx5WindowsNext.Stable",
    }
}

fn valid_channel(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_generation(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn wide_string_from_raw(text: *const u16, len: usize) -> Option<String> {
    if text.is_null() {
        return (len == 0).then(String::new);
    }
    // SAFETY: The caller supplies exactly `len` readable UTF-16 code units. The
    // slice is copied into an owned String and not retained.
    String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }).ok()
}

fn write_wide_string(value: &str, out: *mut u16, capacity: usize) -> usize {
    let wide: Vec<u16> = value.encode_utf16().collect();
    write_wide_units(&wide, out, capacity)
}

fn write_wide_path(value: &Path, out: *mut u16, capacity: usize) -> usize {
    let wide: Vec<u16> = value.as_os_str().encode_wide().collect();
    write_wide_units(&wide, out, capacity)
}

fn write_wide_units(wide: &[u16], out: *mut u16, capacity: usize) -> usize {
    if !out.is_null() && capacity != 0 {
        let count = wide.len().min(capacity);
        if count != 0 {
            // SAFETY: The caller supplied writable storage for `capacity` u16
            // values. We copy at most that many initialized code units.
            unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), out, count) };
        }
    }
    wide.len()
}

fn path_from_raw(path: *const u16, len: usize) -> Option<PathBuf> {
    let value = wide_string_from_raw(path, len)?;
    (!value.is_empty()).then(|| PathBuf::from(value))
}

fn environment_generation() -> Option<String> {
    env::var("FCITX5_RELEASE_GENERATION")
        .ok()
        .filter(|value| valid_generation(value))
}

fn read_small_text_file(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > SMALL_TEXT_FILE_MAX_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn parse_plain_generation(bytes: &str) -> Option<String> {
    let candidate = bytes.trim_matches(['\n', '\r', ' ', '\t']);
    (candidate.is_ascii() && valid_generation(candidate)).then(|| candidate.to_owned())
}

fn parse_current_generation(json: &str) -> Option<String> {
    let key_position = json.find("\"current_generation\"")?;
    let colon = json[key_position..].find(':')? + key_position;
    let mut quote = colon + 1;
    while let Some(character) = json.as_bytes().get(quote) {
        if !matches!(character, b' ' | b'\t' | b'\r' | b'\n') {
            break;
        }
        quote += 1;
    }
    if json.as_bytes().get(quote) != Some(&b'"') {
        return None;
    }
    let begin = quote + 1;
    let end = json[begin..].find('"')? + begin;
    if end == begin {
        return None;
    }
    let candidate = &json[begin..end];
    (candidate.is_ascii() && valid_generation(candidate)).then(|| candidate.to_owned())
}

fn leaf_lower(path: &Path) -> String {
    path.file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn install_root_for_module(module_path: &Path) -> Option<PathBuf> {
    let directory = module_path.parent()?;
    let parent_name = leaf_lower(directory);
    let grand_parent = directory.parent().unwrap_or_else(|| Path::new(""));
    let grand_parent_name = leaf_lower(grand_parent);
    if matches!(parent_name.as_str(), "x64" | "x86") && grand_parent_name == "tsf" {
        return directory.parent()?.parent().map(Path::to_path_buf);
    }
    if parent_name == "bin"
        && directory
            .parent()
            .and_then(|path| path.file_name())
            .and_then(|value| value.to_str())
            .is_some_and(valid_generation)
        && directory
            .parent()
            .and_then(Path::parent)
            .is_some_and(|path| leaf_lower(path) == "runtime")
    {
        return directory
            .parent()?
            .parent()?
            .parent()
            .map(Path::to_path_buf);
    }
    if matches!(parent_name.as_str(), "bin" | "management") {
        return directory.parent().map(Path::to_path_buf);
    }
    if directory
        .file_name()
        .and_then(|value| value.to_str())
        .is_some_and(valid_generation)
        && grand_parent_name == "runtime"
    {
        return directory.parent()?.parent().map(Path::to_path_buf);
    }
    None
}

fn runtime_generation_for_runtime_module(module_path: &Path) -> Option<String> {
    let directory = module_path.parent()?;
    if leaf_lower(directory) == "bin"
        && directory
            .parent()
            .and_then(|path| path.file_name())
            .and_then(|value| value.to_str())
            .is_some_and(valid_generation)
        && directory
            .parent()
            .and_then(Path::parent)
            .is_some_and(|path| leaf_lower(path) == "runtime")
    {
        return directory
            .parent()?
            .file_name()
            .and_then(|value| value.to_str())
            .map(ToOwned::to_owned);
    }
    if directory
        .parent()
        .is_none_or(|path| leaf_lower(path) != "runtime")
    {
        return None;
    }
    let generation = directory.file_name()?.to_str()?;
    valid_generation(generation).then(|| generation.to_owned())
}

fn current_runtime_generation_from_install_root(root: &Path) -> Option<String> {
    if let Some(generation) = environment_generation() {
        return Some(generation);
    }
    if root.as_os_str().is_empty() {
        return None;
    }
    parse_current_generation(&read_small_text_file(&root.join("current.json"))?)
}

fn current_runtime_generation_for_module(module_path: &Path) -> Option<String> {
    if let Some(generation) = environment_generation() {
        return Some(generation);
    }
    if module_path.as_os_str().is_empty() {
        return None;
    }
    if let Some(generation) = runtime_generation_for_runtime_module(module_path) {
        return Some(generation);
    }
    if let Some(generation) = module_path
        .parent()
        .and_then(|directory| read_small_text_file(&directory.join("fcitx5-tsf.generation")))
        .and_then(|bytes| parse_plain_generation(&bytes))
    {
        return Some(generation);
    }
    let root = install_root_for_module(module_path)?;
    current_runtime_generation_from_install_root(&root)
}

fn portable_data_root_for_module(module_path: &Path) -> Option<PathBuf> {
    if module_path.as_os_str().is_empty() {
        return None;
    }
    if let Some(root) = install_root_for_module(module_path) {
        if root.join("portable.flag").exists() {
            return Some(root.join("data"));
        }
    }
    let directory = module_path.parent()?;
    if directory.join("portable.flag").exists() {
        return Some(directory.join("data"));
    }
    let parent = directory.parent()?;
    parent
        .join("portable.flag")
        .exists()
        .then(|| parent.join("data"))
}

fn release_data_directory_from_raw(path: *const u16, len: usize) -> Option<PathBuf> {
    let directory = path_from_raw(path, len)?;
    let mut components = directory.components();
    let first = components.next()?;
    if !matches!(first, Component::Normal(_))
        || !components.all(|component| matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(directory)
}

fn local_app_data_root() -> Option<PathBuf> {
    let mut local_app_data: *mut u16 = std::ptr::null_mut();
    // SAFETY: FOLDERID_LOCAL_APP_DATA is a stable KNOWNFOLDERID, the token is
    // null for the current user, and `local_app_data` is an out pointer freed
    // with CoTaskMemFree on success.
    let status = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LOCAL_APP_DATA,
            KF_FLAG_CREATE,
            std::ptr::null_mut(),
            &mut local_app_data,
        )
    };
    if status < 0 || local_app_data.is_null() {
        return None;
    }
    let mut len = 0usize;
    // SAFETY: SHGetKnownFolderPath returns a NUL-terminated UTF-16 string.
    unsafe {
        while *local_app_data.add(len) != 0 {
            len += 1;
        }
    }
    // SAFETY: `len` was measured up to the terminating NUL.
    let path = PathBuf::from(OsString::from_wide(unsafe {
        std::slice::from_raw_parts(local_app_data, len)
    }));
    // SAFETY: Buffer ownership belongs to the caller and is released with
    // CoTaskMemFree according to SHGetKnownFolderPath.
    unsafe {
        CoTaskMemFree(local_app_data.cast());
    }
    Some(path)
}

fn default_data_root_for_module_with_local<F>(
    module_path: &Path,
    data_directory: &Path,
    local_app_data: F,
) -> Option<PathBuf>
where
    F: FnOnce() -> Option<PathBuf>,
{
    if let Some(root) = portable_data_root_for_module(module_path) {
        return Some(root);
    }
    local_app_data().map(|root| root.join(data_directory))
}

fn default_data_root_for_module(module_path: &Path, data_directory: &Path) -> Option<PathBuf> {
    default_data_root_for_module_with_local(module_path, data_directory, local_app_data_root)
}

/// Channel data directory from the release-identity contract
/// (`Fcitx5`, `Fcitx5-Beta`, `Fcitx5-Nightly`).
#[must_use]
pub(crate) fn release_data_directory() -> &'static str {
    match release_channel() {
        "beta" => "Fcitx5-Beta",
        "nightly" => "Fcitx5-Nightly",
        _ => "Fcitx5",
    }
}

/// Local data root for the current process module: the portable data root
/// when present, otherwise the per-user known-folder root for the release
/// channel. Mirrors the C++ `localDataDirectory` host helper.
#[must_use]
pub fn local_data_directory() -> Option<PathBuf> {
    let module_path = CurrentUserRuntimeIdentity::current()?.executable_path;
    local_data_directory_for_module(&module_path)
}

/// Local data root for an installed module such as the TSF DLL, which runs
/// inside other apps' processes, so the current executable says nothing about
/// where the install keeps its data.
#[must_use]
pub fn local_data_directory_for_module(module_path: &Path) -> Option<PathBuf> {
    portable_data_root_for_module(module_path)
        .or_else(|| default_data_root_for_module(module_path, Path::new(release_data_directory())))
}

/// Local kernel-object class prefix from the release-identity contract
/// (`Fcitx5WindowsNext.Stable`, `.Beta`, `.Nightly`).
#[must_use]
pub fn release_local_object_prefix() -> &'static str {
    local_object_prefix()
}

/// Returns the Fcitx5 user-data root for the current executable.
///
/// This follows the shared portable-install and LocalAppData policy used by the
/// native adapters, so Rust product frontends do not derive a competing path.
#[must_use]
pub fn default_fcitx5_data_root_for_current_process() -> Option<PathBuf> {
    // The same channel directory the engine and the Candidate window read, so
    // a beta or nightly Settings writes the config.toml they load.
    local_data_directory_for_module(&env::current_exe().ok()?)
}

fn may_launch_user_engine(
    service_account: bool,
    session_id: u32,
    secure_desktop: bool,
    user_sid: &str,
) -> bool {
    !service_account && session_id != 0 && !secure_desktop && !user_sid.is_empty()
}

fn pipe_security_sddl(service_account: bool, session_id: u32, user_sid: &str) -> Option<String> {
    if service_account || session_id == 0 || user_sid.is_empty() {
        return None;
    }
    Some(format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;{user_sid})S:(ML;;NW;;;ME)"
    ))
}

/// Like [`pipe_security_sddl`], but also admits the same user's packaged
/// (AppContainer) apps, which run at low integrity. They get read/write on the
/// pipe only; the user ACE still has to match, so other users stay out.
fn app_container_pipe_security_sddl(
    service_account: bool,
    session_id: u32,
    user_sid: &str,
) -> Option<String> {
    if service_account || session_id == 0 || user_sid.is_empty() {
        return None;
    }
    Some(format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;{user_sid})(A;;GRGW;;;AC)S:(ML;;NW;;;LW)"
    ))
}

fn pipe_security_descriptor(
    service_account: bool,
    session_id: u32,
    user_sid: &str,
    allow_app_containers: bool,
) -> Option<*mut c_void> {
    let sddl = if allow_app_containers {
        app_container_pipe_security_sddl(service_account, session_id, user_sid)?
    } else {
        pipe_security_sddl(service_account, session_id, user_sid)?
    };
    let mut wide: Vec<u16> = sddl.encode_utf16().collect();
    wide.push(0);
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated UTF-16 and `descriptor` is a valid out
    // pointer. On success, Windows returns a LocalAlloc-owned descriptor that
    // the C++ RAII wrapper releases with LocalFree.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && !descriptor.is_null()).then_some(descriptor)
}

#[repr(C)]
/// Windows security attributes borrowed from a live descriptor owner.
///
/// The fields are intentionally private: callers can pass this borrowed value
/// to a native API during the borrow, but cannot safely extract or retain its
/// descriptor pointer.
pub(crate) struct SecurityAttributes {
    n_length: u32,
    security_descriptor: *mut c_void,
    inherit_handle: i32,
}

struct PipeSecurityState {
    descriptor: *mut c_void,
    attributes: SecurityAttributes,
}

/// Owns the current user's pipe security descriptor and its native attributes.
///
/// This type intentionally does not implement `Send` or `Sync`: its raw
/// LocalAlloc-backed descriptor is only exposed as an immutable borrow for a
/// synchronous native call on the constructing thread.
pub struct CurrentUserSecurityAttributes {
    state: PipeSecurityState,
}

impl CurrentUserSecurityAttributes {
    fn from_identity(
        service_account: bool,
        session_id: u32,
        secure_desktop: bool,
        user_sid: &str,
    ) -> Option<Self> {
        may_launch_user_engine(service_account, session_id, secure_desktop, user_sid)
            .then(|| Self::from_pipe_identity(service_account, session_id, user_sid))?
    }

    fn from_pipe_identity(service_account: bool, session_id: u32, user_sid: &str) -> Option<Self> {
        Some(Self {
            state: pipe_security_state(service_account, session_id, user_sid, false)?,
        })
    }

    fn from_app_container_pipe_identity(
        service_account: bool,
        session_id: u32,
        user_sid: &str,
    ) -> Option<Self> {
        Some(Self {
            state: pipe_security_state(service_account, session_id, user_sid, true)?,
        })
    }

    fn native_attributes(&self) -> *mut c_void {
        (&self.state.attributes as *const SecurityAttributes)
            .cast_mut()
            .cast::<c_void>()
    }
}

/// The current interactive user's process identity for namespaced IPC and
/// peer verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentUserRuntimeIdentity {
    process_id: u32,
    session_id: u32,
    user_sid: String,
    executable_path: PathBuf,
    service_account: bool,
    secure_desktop: bool,
}

impl CurrentUserRuntimeIdentity {
    /// Resolves the identity only when this process may run the per-user
    /// launcher and engine.
    #[must_use]
    pub fn current() -> Option<Self> {
        let query = current_identity(std::ptr::null_mut(), 0, std::ptr::null_mut(), 0);
        if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
            return None;
        }
        let mut user_sid = vec![0_u16; query.user_sid_len];
        let mut executable_path = vec![0_u16; query.executable_path_len];
        let identity = current_identity(
            user_sid.as_mut_ptr(),
            user_sid.len(),
            executable_path.as_mut_ptr(),
            executable_path.len(),
        );
        if identity.status == 0
            || identity.user_sid_len != user_sid.len()
            || identity.executable_path_len != executable_path.len()
        {
            return None;
        }
        let user_sid = String::from_utf16(&user_sid).ok()?;
        let executable_path = PathBuf::from(OsString::from_wide(&executable_path));
        may_launch_user_engine(
            identity.service_account != 0,
            identity.session_id,
            identity.secure_desktop != 0,
            &user_sid,
        )
        .then_some(Self {
            process_id: identity.process_id,
            session_id: identity.session_id,
            user_sid,
            executable_path,
            service_account: identity.service_account != 0,
            secure_desktop: identity.secure_desktop != 0,
        })
    }

    /// Returns the process id associated with this identity.
    #[must_use]
    pub const fn process_id(&self) -> u32 {
        self.process_id
    }

    /// Returns the interactive logon session id.
    #[must_use]
    pub const fn session_id(&self) -> u32 {
        self.session_id
    }

    /// Returns the launcher executable path captured with the identity.
    #[must_use]
    pub fn executable_path(&self) -> &Path {
        &self.executable_path
    }

    /// Creates security attributes for named objects restricted to this exact
    /// interactive user and session.
    #[must_use]
    pub fn security_attributes(&self) -> Option<CurrentUserSecurityAttributes> {
        CurrentUserSecurityAttributes::from_identity(
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
        )
    }

    /// Creates security attributes for a pipe that text-service clients use.
    /// Unlike [`Self::security_attributes`], the same user's AppContainer
    /// apps may also connect, so input works in packaged apps.
    #[must_use]
    pub fn app_container_pipe_security_attributes(&self) -> Option<CurrentUserSecurityAttributes> {
        may_launch_user_engine(
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
        )
        .then(|| {
            CurrentUserSecurityAttributes::from_app_container_pipe_identity(
                self.service_account,
                self.session_id,
                &self.user_sid,
            )
        })?
    }

    /// Creates the generation-aware, current-user/session named-pipe path.
    #[must_use]
    pub fn local_endpoint_name(&self, generation: &str, channel: &str) -> Option<OsString> {
        local_name(
            true,
            &self.user_sid,
            self.session_id,
            generation,
            channel,
            &local_test_namespace().unwrap_or_default(),
        )
        .map(OsString::from)
    }

    /// Creates the generation-aware, current-user/session local kernel-object
    /// name.
    #[must_use]
    pub fn local_object_name(&self, generation: &str, channel: &str) -> Option<OsString> {
        local_name(
            false,
            &self.user_sid,
            self.session_id,
            generation,
            channel,
            &local_test_namespace().unwrap_or_default(),
        )
        .map(OsString::from)
    }

    /// Accepts only a named-pipe client from the same interactive principal
    /// and session.
    #[must_use]
    pub(crate) fn verifies_pipe_client(&self, pipe: BorrowedHandle<'_>) -> bool {
        self.verified_pipe_client_process_id(pipe).is_some()
    }

    /// Returns the verified named-pipe client's process ID when it belongs to
    /// this exact interactive principal and session.
    #[must_use]
    pub(crate) fn verified_pipe_client_process_id(&self, pipe: BorrowedHandle<'_>) -> Option<u32> {
        let peer = verified_pipe_client_peer(
            pipe.as_raw_handle(),
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        (peer.status != 0 && peer.process_id != 0).then_some(peer.process_id)
    }

    /// Fully verifies a connected named-pipe client: user/session policy plus
    /// the client executable path and its on-disk file identity (082 slice 1).
    ///
    /// Mirrors the C++ `verifyPipeClient` two-phase query: the first call
    /// sizes the SID and path buffers, the second fills and validates them.
    #[must_use]
    pub(crate) fn verified_pipe_client(
        &self,
        pipe: BorrowedHandle<'_>,
    ) -> Option<VerifiedPipePeer> {
        let query = verified_pipe_client_peer(
            pipe.as_raw_handle(),
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
            return None;
        }
        let mut user_sid = vec![0_u16; query.user_sid_len];
        let mut executable_path = vec![0_u16; query.executable_path_len];
        let mut final_path = vec![0_u16; query.executable_final_path_len];
        let filled = verified_pipe_client_peer(
            pipe.as_raw_handle(),
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
            user_sid.as_mut_ptr(),
            user_sid.len(),
            executable_path.as_mut_ptr(),
            executable_path.len(),
            final_path.as_mut_ptr(),
            final_path.len(),
        );
        if filled.status == 0
            || filled.user_sid_len != user_sid.len()
            || filled.executable_path_len != executable_path.len()
        {
            return None;
        }
        let user_sid = String::from_utf16(&user_sid).ok()?;
        let executable_path = String::from_utf16_lossy(&executable_path);
        let executable_final_path = String::from_utf16_lossy(&final_path);
        // The C++ copyExecutableFileIdentity contract: a verified file needs
        // a non-empty final path that fits the queried buffer.
        let executable_file = if filled.executable_file_status != 0
            && filled.executable_final_path_len != 0
            && filled.executable_final_path_len <= final_path.len()
        {
            Some(VerifiedExecutableFileIdentity {
                volume_serial_number: filled.executable_file_volume_serial_number,
                file_index_high: filled.executable_file_index_high,
                file_index_low: filled.executable_file_index_low,
                number_of_links: filled.executable_file_number_of_links,
                contains_reparse_point: filled.executable_file_contains_reparse_point != 0,
                final_path: executable_final_path.clone(),
            })
        } else {
            None
        };
        Some(VerifiedPipePeer {
            process_id: filled.process_id,
            session_id: filled.session_id,
            service_account: filled.service_account != 0,
            user_sid,
            executable_path,
            executable_final_path,
            executable_file,
        })
    }
}

/// Returns the shared monotonic deadline clock in milliseconds.
#[must_use]
pub fn monotonic_milliseconds() -> u64 {
    tick_milliseconds()
}

/// Returns the shared absolute deadline `milliseconds` from now.
#[must_use]
pub fn deadline_after(milliseconds: u32) -> u64 {
    deadline_after_milliseconds(milliseconds)
}

/// Reports whether an absolute deadline has not expired.
#[must_use]
pub fn deadline_has_time_remaining(deadline: u64) -> bool {
    deadline_has_time(deadline)
}

/// Resolves the deployment generation for the current executable.
#[must_use]
pub fn current_runtime_generation_for_current_process() -> String {
    current_runtime_generation()
}

fn wide_nul(value: &OsStr) -> Vec<u16> {
    let mut wide = value.encode_wide().collect::<Vec<_>>();
    wide.push(0);
    wide
}

fn owned_kernel_handle(raw: *mut c_void) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == invalid_handle_value() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The successful Win32 creation call transfers sole ownership of
    // this non-null, non-invalid handle to the returned owner.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// Owns a per-user/session named mutex used to elect one launcher instance.
#[must_use = "keep this value alive while the launcher owns the singleton"]
pub struct SingleInstance {
    _handle: OwnedHandle,
    primary: bool,
}

impl SingleInstance {
    /// Acquires a named mutex using the supplied current-user security policy.
    ///
    /// A successful call always owns one mutex handle. `is_primary` distinguishes
    /// the launcher elected to host the command pipe from an existing instance.
    ///
    /// # Errors
    ///
    /// Returns the Win32 creation error when the named mutex cannot be opened
    /// or created.
    pub fn acquire(name: &OsStr, security: &CurrentUserSecurityAttributes) -> io::Result<Self> {
        let name = wide_nul(name);
        if name.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty mutex name",
            ));
        }
        // SAFETY: `name` is NUL-terminated UTF-16 and the security attributes
        // are borrowed for this synchronous call only.
        let raw = unsafe { CreateMutexW(security.native_attributes(), 0, name.as_ptr()) };
        let handle = owned_kernel_handle(raw)?;
        // SAFETY: Reads the thread-local result of CreateMutexW immediately.
        let primary = unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
        Ok(Self {
            _handle: handle,
            primary,
        })
    }

    /// Returns whether this process created the singleton mutex.
    #[must_use]
    pub const fn is_primary(&self) -> bool {
        self.primary
    }
}

/// Owns a manual-reset named event restricted to the current user/session.
#[must_use = "keep this value alive while another process must observe the event"]
pub struct NamedEvent {
    handle: OwnedHandle,
}

impl NamedEvent {
    /// Creates or opens a manual-reset event under the supplied security policy.
    ///
    /// # Errors
    ///
    /// Returns the Win32 creation error when the event cannot be opened or
    /// created.
    pub fn create(name: &OsStr, security: &CurrentUserSecurityAttributes) -> io::Result<Self> {
        let name = wide_nul(name);
        if name.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty event name",
            ));
        }
        // SAFETY: `name` is NUL-terminated UTF-16 and the security attributes
        // are borrowed for this synchronous call only.
        let raw = unsafe { CreateEventW(security.native_attributes(), 1, 0, name.as_ptr()) };
        Ok(Self {
            handle: owned_kernel_handle(raw)?,
        })
    }

    /// Signals the event.
    ///
    /// # Errors
    ///
    /// Returns the Win32 signaling error.
    pub fn signal(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { SetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Resets the event to its non-signaled state.
    ///
    /// # Errors
    ///
    /// Returns the Win32 reset error.
    pub fn reset(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { ResetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Returns whether the event is currently signaled without blocking.
    #[must_use]
    pub fn is_signaled(&self) -> bool {
        // SAFETY: `handle` owns a live waitable handle for this zero-time wait.
        (unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) }) == WAIT_OBJECT_0
    }
}

impl AsHandle for NamedEvent {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.handle.as_handle()
    }
}

/// Owns an unnamed manual-reset event, for waking a thread that waits on kernel objects.
pub struct LocalEvent {
    handle: OwnedHandle,
}

impl LocalEvent {
    /// Creates a non-signaled event.
    ///
    /// # Errors
    ///
    /// Returns the Win32 creation error.
    pub fn new() -> io::Result<Self> {
        // SAFETY: null attributes and a null name request a private, unnamed event.
        let raw = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        Ok(Self {
            handle: owned_kernel_handle(raw)?,
        })
    }

    /// Signals the event.
    ///
    /// # Errors
    ///
    /// Returns the Win32 signaling error.
    pub fn signal(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { SetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Returns the event to the non-signaled state.
    ///
    /// # Errors
    ///
    /// Returns the Win32 reset error.
    pub fn reset(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { ResetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl AsHandle for LocalEvent {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.handle.as_handle()
    }
}

/// Waits until one of `handles` is signaled and returns its index, or `None` when the wait
/// times out or fails.
#[must_use]
pub fn wait_for_any(handles: &[BorrowedHandle<'_>], timeout: Option<Duration>) -> Option<usize> {
    const WAIT_TIMEOUT_INFINITE: u32 = u32::MAX;
    const MAXIMUM_WAIT_OBJECTS: usize = 64;
    if handles.is_empty() || handles.len() > MAXIMUM_WAIT_OBJECTS {
        return None;
    }
    let milliseconds = match timeout {
        Some(timeout) => {
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE))).ok()?
        }
        None => WAIT_TIMEOUT_INFINITE,
    };
    let raw = handles
        .iter()
        .map(AsRawHandle::as_raw_handle)
        .collect::<Vec<_>>();
    // SAFETY: `raw` holds `handles.len()` (at most 64) live handles borrowed for the
    // duration of this synchronous wait.
    let result = unsafe { WaitForMultipleObjects(raw.len() as u32, raw.as_ptr(), 0, milliseconds) };
    let index = result.wrapping_sub(WAIT_OBJECT_0) as usize;
    (index < handles.len()).then_some(index)
}

/// Waits for a borrowed waitable handle until `timeout` expires.
#[must_use]
pub fn wait_for_handle(handle: BorrowedHandle<'_>, timeout: Duration) -> bool {
    let Ok(milliseconds) = u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE)))
    else {
        return false;
    };
    // SAFETY: `handle` remains borrowed and valid for this synchronous wait.
    (unsafe { WaitForSingleObject(handle.as_raw_handle(), milliseconds) }) == WAIT_OBJECT_0
}

/// Checks whether a primary launcher pipe is available without connecting to it.
#[must_use]
pub fn named_pipe_is_available(name: &OsStr, timeout: Duration) -> bool {
    let Ok(milliseconds) = u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE)))
    else {
        return false;
    };
    let name = wide_nul(name);
    if name.len() == 1 {
        return false;
    }
    // SAFETY: `name` is a live NUL-terminated UTF-16 pipe path.
    (unsafe { WaitNamedPipeW(name.as_ptr(), milliseconds) }) != 0
}

/// Owns one overlapped local named-pipe server instance.
#[must_use = "dropping the server closes its pipe instance"]
pub struct NamedPipeServer {
    handle: OwnedHandle,
}

impl NamedPipeServer {
    /// Creates a same-user/session, remote-client-rejecting duplex pipe.
    ///
    /// # Errors
    ///
    /// Returns a Win32 error for invalid buffer bounds or pipe creation failure.
    pub fn create(
        name: &OsStr,
        security: &CurrentUserSecurityAttributes,
        buffer_bytes: usize,
    ) -> io::Result<Self> {
        let Ok(buffer_bytes) = u32::try_from(buffer_bytes) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "pipe buffer too large",
            ));
        };
        if buffer_bytes == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty pipe buffer",
            ));
        }
        let name = wide_nul(name);
        if name.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty pipe name",
            ));
        }
        // SAFETY: `name` is NUL-terminated UTF-16 and the security attributes
        // are borrowed for this synchronous creation call only.
        let raw = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                // Let bounded server worker pools create every listener they
                // need; Windows still enforces the per-process pipe limit.
                255, // PIPE_UNLIMITED_INSTANCES
                buffer_bytes,
                buffer_bytes,
                100,
                security.native_attributes(),
            )
        };
        Ok(Self {
            handle: owned_kernel_handle(raw)?,
        })
    }

    /// Waits for one client until `deadline` or the supplied stop event.
    #[must_use]
    pub fn connect_until(&self, deadline: u64, stop: &NamedEvent) -> bool {
        pipe_connect_client(
            self.handle.as_raw_handle(),
            deadline,
            stop.handle.as_raw_handle(),
        )
    }

    /// Waits for one client until `deadline`, returning early without one
    /// when any of `wake` is signaled: a process that exited, an event. The
    /// caller sleeps in the kernel for as long as nothing needs it.
    #[must_use]
    pub fn connect_until_any(&self, deadline: u64, wake: &[BorrowedHandle<'_>]) -> bool {
        let wake = wake
            .iter()
            .map(AsRawHandle::as_raw_handle)
            .collect::<Vec<_>>();
        pipe_connect_client_or_wake(self.handle.as_raw_handle(), deadline, &wake)
    }

    /// Verifies the connected pipe client against this user/session identity.
    ///
    /// Read the client's first message before asking: Windows names a client
    /// that runs as administrator only after that.
    #[must_use]
    pub fn verifies_client(&self, identity: &CurrentUserRuntimeIdentity) -> bool {
        identity.verifies_pipe_client(self.handle.as_handle())
    }

    /// Waits for one client until `deadline`, or until `stop` is signaled
    /// when one is supplied.
    #[must_use]
    pub fn connect_waiting(&self, deadline: u64, stop: Option<BorrowedHandle<'_>>) -> bool {
        pipe_connect_client(
            self.handle.as_raw_handle(),
            deadline,
            stop.map_or(std::ptr::null_mut(), |stop| stop.as_raw_handle()),
        )
    }

    /// Returns the connected client's process ID after enforcing the same
    /// user/session peer policy as [`Self::verifies_client`].
    #[must_use]
    pub fn verified_client_process_id(&self, identity: &CurrentUserRuntimeIdentity) -> Option<u32> {
        identity.verified_pipe_client_process_id(self.handle.as_handle())
    }

    /// Fully verifies the connected client (peer policy + executable path and
    /// file identity) for same-executable gating such as the presentation
    /// pipe server (082 slice 1).
    #[must_use]
    pub fn verified_client(
        &self,
        identity: &CurrentUserRuntimeIdentity,
    ) -> Option<VerifiedPipePeer> {
        identity.verified_pipe_client(self.handle.as_handle())
    }

    /// Reads exactly `bytes.len()` bytes before `deadline`.
    #[must_use]
    pub fn read_exact(&self, bytes: &mut [u8], deadline: u64) -> bool {
        read_named_pipe_exact(self.handle.as_handle(), bytes, deadline)
    }

    /// Writes all bytes before `deadline`.
    #[must_use]
    pub fn write_all(&self, bytes: &[u8], deadline: u64) -> bool {
        write_named_pipe_all(self.handle.as_handle(), bytes, deadline)
    }

    /// Waits for the connected client to close after consuming a final response.
    ///
    /// This is bounded by `deadline`; it is intended only for process-shutdown
    /// responses where dropping the server immediately could discard unread bytes.
    #[must_use]
    pub fn wait_for_client_disconnect(&self, deadline: u64) -> bool {
        loop {
            // SAFETY: the pipe handle is live and all optional output buffers are
            // null because this call only probes whether the client remains connected.
            if unsafe {
                PeekNamedPipe(
                    self.handle.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return true;
            }
            if monotonic_milliseconds() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for NamedPipeServer {
    fn drop(&mut self) {
        // SAFETY: `handle` remains live until its OwnedHandle field drops. A
        // best-effort disconnect releases a connected client before closure.
        unsafe {
            let _ = DisconnectNamedPipe(self.handle.as_raw_handle());
        }
    }
}

/// Reads exactly `bytes.len()` bytes from an overlapped named pipe before the
/// absolute deadline expires.
#[must_use]
pub(crate) fn read_named_pipe_exact(
    pipe: BorrowedHandle<'_>,
    bytes: &mut [u8],
    deadline: u64,
) -> bool {
    pipe_transfer(
        pipe.as_raw_handle(),
        false,
        bytes.as_mut_ptr(),
        bytes.len(),
        deadline,
    )
}

/// Writes all bytes to an overlapped named pipe before the absolute deadline
/// expires.
#[must_use]
pub(crate) fn write_named_pipe_all(pipe: BorrowedHandle<'_>, bytes: &[u8], deadline: u64) -> bool {
    pipe_transfer(
        pipe.as_raw_handle(),
        true,
        bytes.as_ptr().cast_mut(),
        bytes.len(),
        deadline,
    )
}

impl Drop for PipeSecurityState {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: `descriptor` is a LocalAlloc-owned security descriptor
            // returned by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe {
                LocalFree(self.descriptor);
            }
            self.descriptor = std::ptr::null_mut();
            self.attributes.security_descriptor = std::ptr::null_mut();
        }
    }
}

#[repr(C)]
struct TrusteeW {
    multiple_trustee: *mut TrusteeW,
    multiple_trustee_operation: i32,
    trustee_form: i32,
    trustee_type: i32,
    name: *mut c_void,
}

#[repr(C)]
struct ExplicitAccessW {
    access_permissions: u32,
    access_mode: i32,
    inheritance: u32,
    trustee: TrusteeW,
}

/// Adds an allow ACE for ALL APPLICATION PACKAGES to the DACL of `object`.
fn grant_app_containers(object: *mut c_void, access: u32) -> bool {
    const SE_KERNEL_OBJECT: u32 = 6;
    const DACL_SECURITY_INFORMATION: u32 = 0x4;
    const GRANT_ACCESS: i32 = 1;
    const TRUSTEE_IS_SID: i32 = 0;
    const TRUSTEE_IS_WELL_KNOWN_GROUP: i32 = 5;
    const ERROR_SUCCESS_CODE: u32 = 0;

    let all_app_packages: Vec<u16> = "S-1-15-2-1\0".encode_utf16().collect();
    let mut sid = std::ptr::null_mut();
    // SAFETY: `all_app_packages` is NUL-terminated UTF-16 and `sid` is a
    // valid out pointer; a returned SID is released with LocalFree below.
    if unsafe { ConvertStringSidToSidW(all_app_packages.as_ptr(), &mut sid) } == 0 || sid.is_null()
    {
        return false;
    }
    let mut dacl = std::ptr::null_mut();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: `object` is a live handle opened with READ_CONTROL, and the out
    // pointers are valid. `dacl` points into `descriptor`, which is released
    // with LocalFree below.
    let read = unsafe {
        GetSecurityInfo(
            object,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    let mut granted = false;
    if read == ERROR_SUCCESS_CODE {
        let entry = ExplicitAccessW {
            access_permissions: access,
            access_mode: GRANT_ACCESS,
            inheritance: 0,
            trustee: TrusteeW {
                multiple_trustee: std::ptr::null_mut(),
                multiple_trustee_operation: 0,
                trustee_form: TRUSTEE_IS_SID,
                trustee_type: TRUSTEE_IS_WELL_KNOWN_GROUP,
                name: sid,
            },
        };
        let mut new_dacl = std::ptr::null_mut();
        // SAFETY: `entry` names a live SID, `dacl` is the object's current
        // DACL (or null), and `new_dacl` is a valid out pointer released with
        // LocalFree below.
        if unsafe { SetEntriesInAclW(1, &entry, dacl, &mut new_dacl) } == ERROR_SUCCESS_CODE
            && !new_dacl.is_null()
        {
            // SAFETY: `object` was opened with WRITE_DAC and `new_dacl` is a
            // valid ACL for the duration of the call.
            granted = unsafe {
                SetSecurityInfo(
                    object,
                    SE_KERNEL_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    new_dacl,
                    std::ptr::null_mut(),
                )
            } == ERROR_SUCCESS_CODE;
            // SAFETY: `new_dacl` was allocated by SetEntriesInAclW.
            unsafe { LocalFree(new_dacl) };
        }
    }
    // SAFETY: Each pointer is either null or was allocated by the matching
    // Windows call above.
    unsafe {
        if !descriptor.is_null() {
            LocalFree(descriptor);
        }
        LocalFree(sid);
    }
    granted
}

/// Lets the same user's AppContainer apps verify this process as a pipe
/// server. Their text service opens the server process for
/// `PROCESS_QUERY_LIMITED_INFORMATION` and its token for `TOKEN_QUERY` to
/// check who is serving the pipe, and the default DACLs do not admit
/// AppContainers.
pub fn allow_app_container_peer_queries() -> bool {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const TOKEN_QUERY: u32 = 0x0008;
    const READ_CONTROL: u32 = 0x0002_0000;
    const WRITE_DAC: u32 = 0x0004_0000;

    // SAFETY: GetCurrentProcess returns a pseudo-handle with full access that
    // does not need closing.
    let process = unsafe { GetCurrentProcess() };
    let process_granted = grant_app_containers(process, PROCESS_QUERY_LIMITED_INFORMATION);
    let mut token = std::ptr::null_mut();
    // SAFETY: `process` is the current-process pseudo-handle and `token` is a
    // valid out pointer; a returned token is closed below.
    if unsafe { OpenProcessToken(process, READ_CONTROL | WRITE_DAC, &mut token) } == 0
        || token.is_null()
    {
        return false;
    }
    let token_granted = grant_app_containers(token, TOKEN_QUERY);
    // SAFETY: `token` was returned by OpenProcessToken above.
    unsafe {
        CloseHandle(token);
    }
    process_granted && token_granted
}

/// Whether the current process runs inside an AppContainer (a packaged or
/// sandboxed app).
#[must_use]
pub fn current_process_is_app_container() -> bool {
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_IS_APP_CONTAINER: u32 = 29;

    let mut token = std::ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle and `token` is a valid
    // out pointer; a returned token is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0
        || token.is_null()
    {
        return false;
    }
    let mut value = 0_u32;
    let mut returned = 0_u32;
    // SAFETY: `value` provides four writable bytes for the DWORD result and
    // `returned` is a valid out pointer.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_IS_APP_CONTAINER,
            (&mut value as *mut u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
            &mut returned,
        )
    };
    // SAFETY: `token` was returned by OpenProcessToken above.
    unsafe {
        CloseHandle(token);
    }
    ok != 0 && value != 0
}

fn pipe_security_state(
    service_account: bool,
    session_id: u32,
    user_sid: &str,
    allow_app_containers: bool,
) -> Option<PipeSecurityState> {
    let descriptor =
        pipe_security_descriptor(service_account, session_id, user_sid, allow_app_containers)?;
    Some(PipeSecurityState {
        descriptor,
        attributes: SecurityAttributes {
            n_length: std::mem::size_of::<SecurityAttributes>() as u32,
            security_descriptor: descriptor,
            inherit_handle: 0,
        },
    })
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_security_descriptor: *const u16,
        string_sddl_revision: u32,
        security_descriptor: *mut *mut c_void,
        security_descriptor_size: *mut u32,
    ) -> i32;
    fn OpenProcessToken(process: *mut c_void, desired_access: u32, token: *mut *mut c_void) -> i32;
    fn OpenThreadToken(
        thread: *mut c_void,
        desired_access: u32,
        open_as_self: i32,
        token: *mut *mut c_void,
    ) -> i32;
    fn ImpersonateNamedPipeClient(pipe: *mut c_void) -> i32;
    fn RevertToSelf() -> i32;
    fn GetTokenInformation(
        token: *mut c_void,
        token_information_class: u32,
        token_information: *mut c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
    fn ConvertStringSidToSidW(string_sid: *const u16, sid: *mut *mut c_void) -> i32;
    fn GetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        security_descriptor: *mut *mut c_void,
    ) -> u32;
    fn SetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        owner: *mut c_void,
        group: *mut c_void,
        dacl: *mut c_void,
        sacl: *mut c_void,
    ) -> u32;
    fn SetEntriesInAclW(
        count: u32,
        entries: *const ExplicitAccessW,
        old_acl: *mut c_void,
        new_acl: *mut *mut c_void,
    ) -> u32;
    fn IsWellKnownSid(sid: *mut c_void, well_known_sid_type: i32) -> i32;
    fn RegGetValueW(
        key: *mut c_void,
        sub_key: *const u16,
        value: *const u16,
        flags: u32,
        value_type: *mut u32,
        data: *mut c_void,
        data_size: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        exe_name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn ProcessIdToSessionId(process_id: u32, session_id: *mut u32) -> i32;
    fn CreateFileW(
        file_name: *const u16,
        desired_access: u32,
        share_mode: u32,
        security_attributes: *mut c_void,
        creation_disposition: u32,
        flags_and_attributes: u32,
        template_file: *mut c_void,
    ) -> *mut c_void;
    fn GetFileInformationByHandle(
        file: *mut c_void,
        file_information: *mut ByHandleFileInformation,
    ) -> i32;
    fn GetFinalPathNameByHandleW(
        file: *mut c_void,
        file_path: *mut u16,
        file_path_size: u32,
        flags: u32,
    ) -> u32;
    fn GetCurrentThread() -> *mut c_void;
    fn GetNamedPipeClientProcessId(pipe: *mut c_void, client_process_id: *mut u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: *mut c_void, server_process_id: *mut u32) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, filename: *mut u16, size: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessTimes(
        process: *mut c_void,
        creation_time: *mut u64,
        exit_time: *mut u64,
        kernel_time: *mut u64,
        user_time: *mut u64,
    ) -> i32;
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        counters: *mut ProcessMemoryCounters,
        size: u32,
    ) -> i32;
    fn GetTickCount64() -> u64;
    fn CreateMutexW(
        mutex_attributes: *mut c_void,
        initial_owner: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn CreateEventW(
        event_attributes: *mut c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn SetEvent(event: *mut c_void) -> i32;
    fn ResetEvent(event: *mut c_void) -> i32;
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: u32,
        pipe_mode: u32,
        max_instances: u32,
        out_buffer_size: u32,
        in_buffer_size: u32,
        default_timeout: u32,
        security_attributes: *mut c_void,
    ) -> *mut c_void;
    fn DisconnectNamedPipe(pipe: *mut c_void) -> i32;
    fn PeekNamedPipe(
        pipe: *mut c_void,
        buffer: *mut c_void,
        buffer_size: u32,
        bytes_read: *mut u32,
        total_bytes_available: *mut u32,
        bytes_left_this_message: *mut u32,
    ) -> i32;
    fn WriteFile(
        file: *mut c_void,
        buffer: *const c_void,
        number_of_bytes_to_write: u32,
        number_of_bytes_written: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn ReadFile(
        file: *mut c_void,
        buffer: *mut c_void,
        number_of_bytes_to_read: u32,
        number_of_bytes_read: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn GetOverlappedResult(
        file: *mut c_void,
        overlapped: *mut Overlapped,
        number_of_bytes_transferred: *mut u32,
        wait: i32,
    ) -> i32;
    fn CancelIoEx(file: *mut c_void, overlapped: *mut Overlapped) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn CloseHandle(object: *mut c_void) -> i32;
    fn ConnectNamedPipe(pipe: *mut c_void, overlapped: *mut Overlapped) -> i32;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const *mut c_void,
        wait_all: i32,
        milliseconds: u32,
    ) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(window: *mut c_void) -> *mut c_void;
    fn ReleaseDC(window: *mut c_void, dc: *mut c_void) -> i32;
    fn RegisterWindowMessageW(string: *const u16) -> u32;
    fn PostMessageW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    fn OpenInputDesktop(flags: u32, inherit: i32, desired_access: u32) -> *mut c_void;
    fn GetUserObjectInformationW(
        object: *mut c_void,
        index: i32,
        information: *mut c_void,
        length: u32,
        length_needed: *mut u32,
    ) -> i32;
    fn CloseDesktop(desktop: *mut c_void) -> i32;
}

/// Notifies running Candidate windows that their resolved visual configuration changed.
pub fn broadcast_visual_config_changed() {
    let message_name: Vec<u16> = OsStr::new("Fcitx5WindowsNext.VisualConfigChanged.v1")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `message_name` is a live, NUL-terminated UTF-16 buffer for the call.
    let message = unsafe { RegisterWindowMessageW(message_name.as_ptr()) };
    if message != 0 {
        // SAFETY: HWND_BROADCAST is the documented pseudo-handle 0xffff; this posts a
        // registered message with no borrowed pointer payload.
        let _ = unsafe { PostMessageW(0xffffusize as *mut c_void, message, 0, 0) };
    }
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn EnumFontFamiliesExW(
        dc: *mut c_void,
        log_font: *mut LogFontW,
        callback: Option<
            unsafe extern "system" fn(*const LogFontW, *const c_void, u32, isize) -> i32,
        >,
        data: isize,
        flags: u32,
    ) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        known_folder_id: *const Guid,
        flags: u32,
        token: *mut c_void,
        path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
}

fn same_principal_and_session(
    peer_session_id: u32,
    peer_service_account: bool,
    peer_user_sid: &str,
    current_session_id: u32,
    current_user_sid: &str,
) -> bool {
    peer_session_id == current_session_id
        && !peer_service_account
        && peer_user_sid.eq_ignore_ascii_case(current_user_sid)
        && !peer_user_sid.is_empty()
}

fn peer_development_policy_allowed(development_exception_enabled: bool) -> bool {
    development_exception_enabled
}

fn remaining_milliseconds(deadline: u64) -> Option<u32> {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    let now = unsafe { GetTickCount64() };
    if now >= deadline {
        return None;
    }
    Some((deadline - now).min(MAX_DWORD_MINUS_ONE) as u32)
}

pub fn deadline_after_milliseconds(milliseconds: u32) -> u64 {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    unsafe { GetTickCount64() }.saturating_add(milliseconds as u64)
}

pub fn tick_milliseconds() -> u64 {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    unsafe { GetTickCount64() }
}

pub fn deadline_has_time(deadline: u64) -> bool {
    remaining_milliseconds(deadline).is_some()
}

fn pipe_transfer(
    pipe: *mut c_void,
    write: bool,
    data: *mut u8,
    size: usize,
    deadline: u64,
) -> bool {
    pipe_transfer_with_stop(pipe, write, data, size, deadline, std::ptr::null_mut())
}

fn pipe_transfer_with_stop(
    pipe: *mut c_void,
    write: bool,
    data: *mut u8,
    size: usize,
    deadline: u64,
    stop_handle: *mut c_void,
) -> bool {
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;

    if pipe.is_null() || pipe == invalid_handle_value() || (data.is_null() && size != 0) {
        return false;
    }
    let mut completed = 0_usize;
    while completed < size {
        let Some(wait) = remaining_milliseconds(deadline) else {
            return false;
        };
        let remaining = size - completed;
        if remaining > u32::MAX as usize {
            return false;
        }
        // SAFETY: Creates an unnamed manual-reset event for one overlapped I/O.
        let event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return false;
        }
        let mut operation = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            event,
        };
        let mut transferred = 0_u32;
        // SAFETY: The caller supplies a valid pipe handle and a buffer covering
        // `size` bytes for this operation. Windows validates the handle. The
        // event and OVERLAPPED live until the operation is completed/cancelled.
        let immediate = unsafe {
            if write {
                WriteFile(
                    pipe,
                    data.add(completed).cast::<c_void>(),
                    remaining as u32,
                    &mut transferred,
                    &mut operation,
                )
            } else {
                ReadFile(
                    pipe,
                    data.add(completed).cast::<c_void>(),
                    remaining as u32,
                    &mut transferred,
                    &mut operation,
                )
            }
        };
        let mut success = immediate != 0;
        if !success {
            // SAFETY: Reads the thread-local Win32 error for the I/O call above.
            let error = unsafe { GetLastError() };
            if error == ERROR_IO_PENDING {
                let wait_result = if stop_handle.is_null() {
                    // SAFETY: Waits on the event owned by this operation.
                    unsafe { WaitForSingleObject(event, wait) }
                } else {
                    let handles = [event, stop_handle];
                    // SAFETY: Waits on the operation event and the stop handle;
                    // both are live handles for the duration of the call.
                    unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait) }
                };
                if wait_result == WAIT_OBJECT_0 {
                    // SAFETY: The event signaled that this overlapped operation completed.
                    success = unsafe {
                        GetOverlappedResult(pipe, &mut operation, &mut transferred, 0) != 0
                    };
                } else {
                    // SAFETY: Cancels and drains this specific outstanding operation before
                    // closing the event handle.
                    unsafe {
                        CancelIoEx(pipe, &mut operation);
                        GetOverlappedResult(pipe, &mut operation, &mut transferred, 1);
                    }
                    success = false;
                }
            }
        }
        // SAFETY: `event` is a live handle from CreateEventW above.
        unsafe { CloseHandle(event) };
        if !success || transferred == 0 {
            return false;
        }
        completed += transferred as usize;
    }
    true
}

fn pipe_connect_client(pipe: *mut c_void, deadline: u64, stop_handle: *mut c_void) -> bool {
    if stop_handle.is_null() {
        pipe_connect_client_or_wake(pipe, deadline, &[])
    } else {
        pipe_connect_client_or_wake(pipe, deadline, &[stop_handle])
    }
}

/// Waits for a client until `deadline` or until one of `wake_handles` is
/// signaled, whichever comes first. Only a connected client returns true.
fn pipe_connect_client_or_wake(
    pipe: *mut c_void,
    deadline: u64,
    wake_handles: &[*mut c_void],
) -> bool {
    // WaitForMultipleObjects takes at most 64 handles; one is the connect event.
    const MAXIMUM_WAKE_HANDLES: usize = 63;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;

    if pipe.is_null() || pipe == invalid_handle_value() || wake_handles.len() > MAXIMUM_WAKE_HANDLES
    {
        return false;
    }
    // SAFETY: Creates an unnamed manual-reset event for one overlapped connect.
    let event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
    if event.is_null() {
        return false;
    }
    let mut operation = Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        event,
    };
    // SAFETY: The pipe is a live named-pipe server handle created for
    // overlapped I/O; the event/OVERLAPPED live until the connect completes.
    let immediate = unsafe { ConnectNamedPipe(pipe, &mut operation) };
    let mut connected = immediate != 0;
    if !connected {
        // SAFETY: Reads the thread-local Win32 error for the connect call above.
        let error = unsafe { GetLastError() };
        if error == ERROR_PIPE_CONNECTED {
            connected = true;
        } else if error == ERROR_IO_PENDING {
            let Some(wait) = remaining_milliseconds(deadline) else {
                let mut transferred = 0_u32;
                // SAFETY: `operation` is the outstanding connect on this live
                // pipe; Windows permits cancelling and then draining it before
                // the event handle is closed.
                unsafe {
                    CancelIoEx(pipe, &mut operation);
                    GetOverlappedResult(pipe, &mut operation, &mut transferred, 1);
                    CloseHandle(event);
                }
                return false;
            };
            let wait_result = if wake_handles.is_empty() {
                // SAFETY: Waits on the event owned by this operation.
                unsafe { WaitForSingleObject(event, wait) }
            } else {
                let mut handles = Vec::with_capacity(wake_handles.len() + 1);
                handles.push(event);
                handles.extend_from_slice(wake_handles);
                // SAFETY: Waits on the operation event and the caller's wake
                // handles; all are live for the duration of the call.
                unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, wait) }
            };
            if wait_result == WAIT_OBJECT_0 {
                let mut transferred = 0_u32;
                // SAFETY: The event signaled that the connect completed.
                connected =
                    unsafe { GetOverlappedResult(pipe, &mut operation, &mut transferred, 0) != 0 };
            } else {
                let mut transferred = 0_u32;
                // SAFETY: `operation` is the outstanding connect on this live
                // pipe; Windows permits cancelling and then draining it before
                // the event handle is closed.
                unsafe {
                    CancelIoEx(pipe, &mut operation);
                    GetOverlappedResult(pipe, &mut operation, &mut transferred, 1);
                }
            }
        }
    }
    // SAFETY: `event` is a live handle from CreateEventW above.
    unsafe { CloseHandle(event) };
    connected
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let chunk = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([chunk[0], chunk[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let chunk = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

fn read_u64_le(bytes: &[u8], offset: usize) -> Option<u64> {
    let chunk = bytes.get(offset..offset + 8)?;
    Some(u64::from_le_bytes([
        chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
    ]))
}

fn ipc_response_header_body_size(header: &[u8]) -> Option<usize> {
    if header.len() != IPC_HEADER_SIZE
        || read_u32_le(header, 0)? != IPC_MAGIC
        || read_u16_le(header, 4)? != IPC_VERSION
    {
        return None;
    }
    let message_type = read_u16_le(header, 6)?;
    let frame_limit = match message_type {
        IPC_CONFIG_RESPONSE_TYPE => IPC_MAX_CONTROL_FRAME_SIZE,
        3 | 5 => return None,
        2..=11 | IPC_STATUS_AREA_RESPONSE_TYPE => IPC_MAX_HOT_FRAME_SIZE,
        _ => return None,
    };
    let body_size = read_u32_le(header, 8)? as usize;
    let request_id = read_u64_le(header, 12)?;
    let response_to = read_u64_le(header, 20)?;
    if request_id == 0 || response_to == 0 {
        return None;
    }
    (body_size <= frame_limit - IPC_HEADER_SIZE).then_some(body_size)
}

/// The largest request frame the client sends for `request`'s type.
fn ipc_request_frame_limit(request: &[u8]) -> usize {
    match read_u16_le(request, 6) {
        Some(IPC_CONFIG_REQUEST_TYPE) => IPC_MAX_CONTROL_FRAME_SIZE,
        _ => IPC_MAX_HOT_FRAME_SIZE,
    }
}

fn pipe_transact(
    pipe: *mut c_void,
    request: &[u8],
    response_output: *mut u8,
    response_capacity: usize,
    deadline: u64,
) -> Fcitx5WindowsCommonPipeTransact {
    if request.is_empty()
        || request.len() > ipc_request_frame_limit(request)
        || response_output.is_null()
        || response_capacity < IPC_HEADER_SIZE
        || !pipe_transfer(
            pipe,
            true,
            request.as_ptr() as *mut u8,
            request.len(),
            deadline,
        )
    {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    let mut header = [0_u8; IPC_HEADER_SIZE];
    if !pipe_transfer(pipe, false, header.as_mut_ptr(), header.len(), deadline) {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    let Some(body_size) = ipc_response_header_body_size(&header) else {
        return Fcitx5WindowsCommonPipeTransact::default();
    };
    let response_len = IPC_HEADER_SIZE + body_size;
    if response_len > response_capacity {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    // SAFETY: The caller supplied writable response storage for
    // `response_capacity` bytes. The checked response length is within it.
    unsafe { std::ptr::copy_nonoverlapping(header.as_ptr(), response_output, header.len()) };
    if body_size != 0
        && !pipe_transfer(
            pipe,
            false,
            // SAFETY: `response_len <= response_capacity`, so the body starts
            // inside the same writable allocation.
            unsafe { response_output.add(IPC_HEADER_SIZE) },
            body_size,
            deadline,
        )
    {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    Fcitx5WindowsCommonPipeTransact {
        status: 1,
        response_len,
    }
}

fn pipe_transact_with_error(
    pipe: *mut c_void,
    request: &[u8],
    response_output: *mut u8,
    response_capacity: usize,
    deadline: u64,
) -> Fcitx5WindowsCommonPipeTransactWithError {
    if request.is_empty()
        || request.len() > ipc_request_frame_limit(request)
        || response_output.is_null()
        || response_capacity < IPC_HEADER_SIZE
    {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_INVALID_DATA,
            ..Default::default()
        };
    }
    if !pipe_transfer(
        pipe,
        true,
        request.as_ptr() as *mut u8,
        request.len(),
        deadline,
    ) {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_TIMEOUT,
            ..Default::default()
        };
    }
    let mut header = [0_u8; IPC_HEADER_SIZE];
    if !pipe_transfer(pipe, false, header.as_mut_ptr(), header.len(), deadline) {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_TIMEOUT,
            ..Default::default()
        };
    }
    let Some(body_size) = ipc_response_header_body_size(&header) else {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_INVALID_DATA,
            ..Default::default()
        };
    };
    let response_len = IPC_HEADER_SIZE + body_size;
    if response_len > response_capacity {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_INVALID_DATA,
            ..Default::default()
        };
    }
    // SAFETY: The caller supplied writable response storage for
    // `response_capacity` bytes. The checked response length is within it.
    unsafe { std::ptr::copy_nonoverlapping(header.as_ptr(), response_output, header.len()) };
    if body_size != 0
        && !pipe_transfer(
            pipe,
            false,
            // SAFETY: `response_len <= response_capacity`, so the body starts
            // inside the same writable allocation.
            unsafe { response_output.add(IPC_HEADER_SIZE) },
            body_size,
            deadline,
        )
    {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_TIMEOUT,
            ..Default::default()
        };
    }
    Fcitx5WindowsCommonPipeTransactWithError {
        status: 1,
        failure_error: 0,
        response_len,
    }
}

fn open_pipe_client(pipe_name: &[u16], deadline: u64, wait_when_busy: bool) -> *mut c_void {
    const ERROR_PIPE_BUSY: u32 = 231;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

    if pipe_name.is_empty() || remaining_milliseconds(deadline).is_none() {
        return invalid_handle_value();
    }
    let mut name = pipe_name.to_vec();
    name.push(0);
    loop {
        // SAFETY: `name` is an owned null-terminated UTF-16 string. The pipe is
        // opened for overlapped client I/O, matching the previous C++ clients.
        let pipe = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if !pipe.is_null() && pipe != invalid_handle_value() {
            return pipe;
        }
        // SAFETY: Reads the thread-local Win32 error for CreateFileW above.
        let error = unsafe { GetLastError() };
        let Some(wait) = remaining_milliseconds(deadline) else {
            // SAFETY: Restores the opening failure as the externally visible error.
            unsafe { SetLastError(error) };
            return invalid_handle_value();
        };
        if !wait_when_busy || error != ERROR_PIPE_BUSY || wait == 0 {
            // SAFETY: Restores the opening failure as the externally visible error.
            unsafe { SetLastError(error) };
            return invalid_handle_value();
        }
        // SAFETY: `name` remains alive and null-terminated for the wait call.
        if unsafe { WaitNamedPipeW(name.as_ptr(), wait) } == 0 {
            // SAFETY: Preserve the original busy/open failure, matching the C++
            // retry loop's externally visible error behavior.
            unsafe { SetLastError(error) };
            return invalid_handle_value();
        }
    }
}

fn close_pipe_client(pipe: *mut c_void) {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return;
    }
    // SAFETY: `pipe` is expected to be a live overlapped pipe client handle.
    // CancelIoEx is best-effort cleanup before CloseHandle, matching the
    // previous C++ client shutdown behavior.
    unsafe {
        CancelIoEx(pipe, std::ptr::null_mut());
        CloseHandle(pipe);
    }
}

/// Reports whether the server end of a client pipe is still connected. A
/// server that closed the pipe is only noticed by the next write otherwise,
/// after the request is already lost.
fn pipe_client_is_connected(pipe: *mut c_void) -> bool {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return false;
    }
    // SAFETY: `pipe` is a caller-owned pipe handle that Windows validates; all
    // optional output buffers are null because this only probes the connection.
    unsafe {
        PeekNamedPipe(
            pipe,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) != 0
    }
}

fn pipe_server_process_id(pipe: *mut c_void) -> Option<u32> {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return None;
    }
    let mut process_id = 0_u32;
    // SAFETY: `pipe` is a caller-supplied named-pipe handle. Windows validates
    // the handle and writes a process id only on success.
    let ok = unsafe { GetNamedPipeServerProcessId(pipe, &mut process_id) };
    (ok != 0 && process_id != 0).then_some(process_id)
}

fn pipe_client_process_id(pipe: *mut c_void) -> Option<u32> {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return None;
    }
    let mut process_id = 0_u32;
    // SAFETY: `pipe` is a caller-supplied named-pipe handle. Windows validates
    // the handle and writes a process id only on success.
    let ok = unsafe { GetNamedPipeClientProcessId(pipe, &mut process_id) };
    (ok != 0 && process_id != 0).then_some(process_id)
}

#[allow(clippy::too_many_arguments)]
fn verify_pipe_server_peer(
    pipe: *mut c_void,
    current_service_account: bool,
    current_session_id: u32,
    current_secure_desktop: bool,
    current_user_sid: &str,
    policy_mode: u32,
    expected_executable_path: &[u16],
    development_exception_enabled: bool,
) -> bool {
    const POLICY_EXACT_EXECUTABLE: u32 = 0;
    const POLICY_DEVELOPMENT_SAME_USER_SESSION: u32 = 1;

    if !may_launch_user_engine(
        current_service_account,
        current_session_id,
        current_secure_desktop,
        current_user_sid,
    ) {
        return false;
    }
    let Some(server_process_id) = pipe_server_process_id(pipe) else {
        return false;
    };
    let query = process_identity_with_executable_file(
        server_process_id,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
    );
    if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
        return false;
    }
    let mut server_user_sid = vec![0_u16; query.user_sid_len];
    let mut server_executable_path = vec![0_u16; query.executable_path_len];
    let mut server_final_path = vec![0_u16; query.executable_final_path_len];
    let filled = process_identity_with_executable_file(
        server_process_id,
        server_user_sid.as_mut_ptr(),
        server_user_sid.len(),
        server_executable_path.as_mut_ptr(),
        server_executable_path.len(),
        if server_final_path.is_empty() {
            std::ptr::null_mut()
        } else {
            server_final_path.as_mut_ptr()
        },
        server_final_path.len(),
    );
    if filled.status == 0
        || filled.user_sid_len != server_user_sid.len()
        || filled.executable_path_len != server_executable_path.len()
    {
        return false;
    }
    let Ok(server_user_sid) = String::from_utf16(&server_user_sid) else {
        return false;
    };
    if !same_principal_and_session(
        filled.session_id,
        filled.service_account != 0,
        &server_user_sid,
        current_session_id,
        current_user_sid,
    ) {
        return false;
    }
    if policy_mode == POLICY_DEVELOPMENT_SAME_USER_SESSION {
        return peer_development_policy_allowed(development_exception_enabled);
    }
    if policy_mode != POLICY_EXACT_EXECUTABLE
        || expected_executable_path.is_empty()
        || filled.executable_file_status == 0
        || filled.executable_final_path_len == 0
        || filled.executable_final_path_len > server_final_path.len()
    {
        return false;
    }
    server_final_path.truncate(filled.executable_final_path_len);
    let Ok(server_final_path) = String::from_utf16(&server_final_path) else {
        return false;
    };
    let Some((expected, expected_final_path)) =
        executable_file_identity_owned(expected_executable_path)
    else {
        return false;
    };
    let Ok(expected_final_path) = String::from_utf16(&expected_final_path) else {
        return false;
    };
    executable_files_match(
        filled.executable_file_volume_serial_number,
        filled.executable_file_index_high,
        filled.executable_file_index_low,
        filled.executable_file_number_of_links,
        filled.executable_file_contains_reparse_point != 0,
        &server_final_path,
        expected.volume_serial_number,
        expected.file_index_high,
        expected.file_index_low,
        expected.number_of_links,
        expected.contains_reparse_point != 0,
        &expected_final_path,
    )
}

#[allow(clippy::too_many_arguments)]
fn verified_pipe_client_peer(
    pipe: *mut c_void,
    current_service_account: bool,
    current_session_id: u32,
    current_secure_desktop: bool,
    current_user_sid: &str,
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonVerifiedPipeClient {
    if !may_launch_user_engine(
        current_service_account,
        current_session_id,
        current_secure_desktop,
        current_user_sid,
    ) {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    let Some(client_process_id) = pipe_client_process_id(pipe) else {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    };
    let user = process_user_sid(client_process_id).or_else(|| pipe_client_user_sid(pipe));
    let query = process_identity_with_executable_file_of(
        client_process_id,
        user.clone(),
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
    );
    if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    let mut client_user_sid = vec![0_u16; query.user_sid_len];
    let mut client_executable_path = vec![0_u16; query.executable_path_len];
    let mut client_final_path = vec![0_u16; query.executable_final_path_len];
    let filled = process_identity_with_executable_file_of(
        client_process_id,
        user,
        client_user_sid.as_mut_ptr(),
        client_user_sid.len(),
        client_executable_path.as_mut_ptr(),
        client_executable_path.len(),
        if client_final_path.is_empty() {
            std::ptr::null_mut()
        } else {
            client_final_path.as_mut_ptr()
        },
        client_final_path.len(),
    );
    if filled.status == 0
        || filled.user_sid_len != client_user_sid.len()
        || filled.executable_path_len != client_executable_path.len()
    {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    let Ok(client_user_sid_string) = String::from_utf16(&client_user_sid) else {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    };
    if !same_principal_and_session(
        filled.session_id,
        filled.service_account != 0,
        &client_user_sid_string,
        current_session_id,
        current_user_sid,
    ) {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    if filled.executable_file_status != 0 {
        if filled.executable_final_path_len == 0
            || filled.executable_final_path_len > client_final_path.len()
        {
            return Fcitx5WindowsCommonVerifiedPipeClient::default();
        }
        client_final_path.truncate(filled.executable_final_path_len);
    } else {
        client_final_path.clear();
    }
    write_wide_units(&client_user_sid, user_sid_output, user_sid_capacity);
    write_wide_units(
        &client_executable_path,
        executable_path_output,
        executable_path_capacity,
    );
    write_wide_units(
        &client_final_path,
        executable_final_path_output,
        executable_final_path_capacity,
    );
    Fcitx5WindowsCommonVerifiedPipeClient {
        status: 1,
        service_account: filled.service_account,
        executable_file_status: filled.executable_file_status,
        executable_file_contains_reparse_point: filled.executable_file_contains_reparse_point,
        process_id: client_process_id,
        session_id: filled.session_id,
        executable_file_volume_serial_number: filled.executable_file_volume_serial_number,
        executable_file_index_high: filled.executable_file_index_high,
        executable_file_index_low: filled.executable_file_index_low,
        executable_file_number_of_links: filled.executable_file_number_of_links,
        user_sid_len: client_user_sid.len(),
        executable_path_len: client_executable_path.len(),
        executable_final_path_len: client_final_path.len(),
    }
}

/// A named-pipe client whose server was verified as the exact expected
/// executable running under the current principal and session.
///
/// The pipe handle is owned privately and is closed when this value is
/// dropped.
#[must_use = "dropping the verified client closes its pipe handle"]
pub struct VerifiedPipeClient {
    pipe: *mut c_void,
}

impl VerifiedPipeClient {
    /// Connects to `pipe_name` and accepts it only when its server is exactly
    /// `expected_server` and passes the current peer-identity policy.
    ///
    /// Returns `None` if opening or verifying the pipe cannot complete within
    /// `timeout`.
    pub fn connect_exact(
        pipe_name: &OsStr,
        expected_server: &Path,
        timeout: Duration,
    ) -> Option<Self> {
        let timeout_milliseconds =
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE))).ok()?;
        if timeout_milliseconds == 0 {
            return None;
        }
        let deadline = deadline_after_milliseconds(timeout_milliseconds);
        let pipe_name = pipe_name.encode_wide().collect::<Vec<_>>();
        let expected_server = expected_server
            .as_os_str()
            .encode_wide()
            .collect::<Vec<_>>();
        if pipe_name.is_empty() || expected_server.is_empty() {
            return None;
        }

        let identity = current_identity_with_executable_file(
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        if identity.status == 0 || identity.user_sid_len == 0 {
            return None;
        }
        let mut user_sid = vec![0_u16; identity.user_sid_len];
        let identity = current_identity_with_executable_file(
            user_sid.as_mut_ptr(),
            user_sid.len(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        if identity.status == 0 || identity.user_sid_len != user_sid.len() {
            return None;
        }
        let Ok(user_sid) = String::from_utf16(&user_sid) else {
            return None;
        };

        let pipe = open_pipe_client(&pipe_name, deadline, true);
        if pipe.is_null() || pipe == invalid_handle_value() {
            return None;
        }
        if !verify_pipe_server_peer(
            pipe,
            identity.service_account != 0,
            identity.session_id,
            identity.secure_desktop != 0,
            &user_sid,
            0,
            &expected_server,
            false,
        ) {
            close_pipe_client(pipe);
            return None;
        }
        Some(Self { pipe })
    }

    /// Writes the complete `frame` before `timeout` expires.
    ///
    /// Returns `false` if the pipe disconnects, makes no progress, or the
    /// complete frame cannot be written before the deadline.
    pub fn write_all(&mut self, frame: &[u8], timeout: Duration) -> bool {
        if frame.is_empty() {
            return true;
        }
        let Ok(timeout_milliseconds) =
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE)))
        else {
            return false;
        };
        if timeout_milliseconds == 0 {
            return false;
        }
        pipe_transfer(
            self.pipe,
            true,
            frame.as_ptr().cast_mut(),
            frame.len(),
            deadline_after_milliseconds(timeout_milliseconds),
        )
    }

    /// Exchanges one complete request frame for one complete response frame
    /// before `timeout` expires.
    ///
    /// Returns the response length only when it fits in `response` and the
    /// underlying pipe transfer completes successfully.
    #[must_use]
    pub fn transact(
        &mut self,
        request: &[u8],
        response: &mut [u8],
        timeout: Duration,
    ) -> Option<usize> {
        let timeout_milliseconds =
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE))).ok()?;
        if timeout_milliseconds == 0 || request.is_empty() || response.is_empty() {
            return None;
        }
        let result = pipe_transact(
            self.pipe,
            request,
            response.as_mut_ptr(),
            response.len(),
            deadline_after_milliseconds(timeout_milliseconds),
        );
        (result.status != 0 && result.response_len <= response.len()).then_some(result.response_len)
    }
}

/// Returns a non-zero request id for a launcher-originated IPC request.
#[must_use]
pub fn next_launcher_request_id() -> u64 {
    NEXT_LAUNCHER_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
}

impl Drop for VerifiedPipeClient {
    fn drop(&mut self) {
        close_pipe_client(self.pipe);
    }
}

pub fn ipc_status_ok(status: u32) -> bool {
    status == 0
}

fn accept_hello_response(
    response_to: u64,
    session_id: u32,
    status: u32,
    expected_request_id: u64,
    expected_session_id: u32,
) -> bool {
    response_to == expected_request_id && session_id == expected_session_id && ipc_status_ok(status)
}

pub fn apply_hello_response_scalars(
    response_to: u64,
    engine_epoch: u64,
    session_id: u32,
    status: u32,
    expected_request_id: u64,
    expected_session_id: u32,
) -> Fcitx5WindowsCommonHelloResponseScalars {
    if !accept_hello_response(
        response_to,
        session_id,
        status,
        expected_request_id,
        expected_session_id,
    ) {
        return Fcitx5WindowsCommonHelloResponseScalars::default();
    }
    Fcitx5WindowsCommonHelloResponseScalars {
        status: 1,
        handshake_complete: 1,
        engine_epoch,
    }
}

#[allow(clippy::too_many_arguments)]
fn accept_key_response(
    response_to: u64,
    engine_epoch: u64,
    session_id: u32,
    context_id: u64,
    revision: u64,
    status: u32,
    expected_request_id: u64,
    expected_engine_epoch: u64,
    expected_session_id: u32,
    expected_context_id: u64,
    previous_revision: u64,
) -> bool {
    response_to == expected_request_id
        && engine_epoch == expected_engine_epoch
        && session_id == expected_session_id
        && context_id == expected_context_id
        && revision > previous_revision
        && ipc_status_ok(status)
}

#[allow(clippy::too_many_arguments)]
fn accept_candidate_select_response(
    response_to: u64,
    engine_epoch: u64,
    session_id: u32,
    context_id: u64,
    revision: u64,
    status: u32,
    expected_request_id: u64,
    expected_engine_epoch: u64,
    expected_session_id: u32,
    expected_context_id: u64,
    previous_revision: u64,
) -> bool {
    accept_key_response(
        response_to,
        engine_epoch,
        session_id,
        context_id,
        revision,
        status,
        expected_request_id,
        expected_engine_epoch,
        expected_session_id,
        expected_context_id,
        previous_revision,
    )
}

fn accept_candidate_select_request(
    current_engine_epoch: u64,
    expected_engine_epoch: u64,
    target_process_id: u32,
    context_id: u64,
    composition_id: u64,
    revision: u64,
    candidate_id: u64,
) -> bool {
    target_process_id != 0
        && expected_engine_epoch != 0
        && current_engine_epoch == expected_engine_epoch
        && context_id != 0
        && composition_id != 0
        && revision != 0
        && candidate_id != 0
}

fn accept_launcher_response(
    response_to: u64,
    session_id: u32,
    expected_request_id: u64,
    expected_session_id: u32,
) -> bool {
    response_to == expected_request_id && session_id == expected_session_id
}

pub fn next_pipe_client_request_id() -> u64 {
    NEXT_PIPE_CLIENT_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
}

pub fn apply_key_response_scalars(
    input: Fcitx5WindowsCommonKeyResponseScalarInput,
) -> Fcitx5WindowsCommonKeyResponseScalars {
    if !accept_key_response(
        input.response_to,
        input.engine_epoch,
        input.session_id,
        input.context_id,
        input.revision,
        input.status,
        input.expected_request_id,
        input.expected_engine_epoch,
        input.expected_session_id,
        input.expected_context_id,
        input.previous_revision,
    ) {
        return Fcitx5WindowsCommonKeyResponseScalars::default();
    }
    Fcitx5WindowsCommonKeyResponseScalars {
        status: 1,
        handled: input.handled,
        delete_surrounding_text: input.delete_surrounding_text,
        forward_key: input.forward_key,
        forward_key_release: input.forward_key_release,
        caret_valid: input.caret_valid,
        engine_epoch: input.engine_epoch,
        context_composition_id: input.composition_id,
        context_revision: input.revision,
        result_composition_id: input.composition_id,
        result_revision: input.revision,
        selected_candidate: input.selected_candidate,
        candidate_page: input.candidate_page,
        candidate_total: input.candidate_total,
        delete_surrounding_offset: input.delete_surrounding_offset,
        delete_surrounding_size: input.delete_surrounding_size,
        forward_key_sym: input.forward_key_sym,
        forward_key_states: input.forward_key_states,
        forward_key_code: input.forward_key_code,
        caret_left: input.caret_left,
        caret_top: input.caret_top,
        caret_right: input.caret_right,
        caret_bottom: input.caret_bottom,
        caret_dpi: input.caret_dpi,
        candidate_visibility: input.candidate_visibility,
    }
}

pub fn apply_launcher_response_scalars(
    input: Fcitx5WindowsCommonLauncherResponseScalarInput,
) -> Fcitx5WindowsCommonLauncherResponseScalars {
    if !accept_launcher_response(
        input.response_to,
        input.session_id,
        input.expected_request_id,
        input.expected_session_id,
    ) {
        return Fcitx5WindowsCommonLauncherResponseScalars::default();
    }
    Fcitx5WindowsCommonLauncherResponseScalars {
        status: 1,
        response_status: input.status,
        launcher_state: input.launcher_state,
        engine_state: input.engine_state,
        start_disposition: input.start_disposition,
        safe_mode: input.safe_mode,
        request_id: input.request_id,
        response_to: input.response_to,
        engine_epoch: input.engine_epoch,
        session_id: input.session_id,
        context_id: input.context_id,
        composition_id: input.composition_id,
        revision: input.revision,
        retry_after_milliseconds: input.retry_after_milliseconds,
    }
}

fn secure_input_desktop() -> bool {
    const DESKTOP_READOBJECTS: u32 = 0x0001;
    const UOI_NAME: i32 = 2;

    // SAFETY: Opens the current input desktop for read-only object metadata.
    // Failure is treated as secure/fail-closed, matching the C++ contract.
    let desktop = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
    if desktop.is_null() {
        return true;
    }
    let mut name = [0_u16; 256];
    let mut required = 0_u32;
    // SAFETY: `desktop` is valid and `name` is writable storage. The handle is
    // closed immediately after the metadata query.
    let read = unsafe {
        GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast::<c_void>(),
            (name.len() * std::mem::size_of::<u16>()) as u32,
            &mut required,
        )
    };
    // SAFETY: `desktop` was returned by OpenInputDesktop above.
    unsafe {
        CloseDesktop(desktop);
    }
    if read == 0 {
        return true;
    }
    let end = name
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(name.len());
    let lowered = String::from_utf16_lossy(&name[..end]).to_lowercase();
    lowered == "winlogon" || lowered == "disconnect"
}

#[allow(clippy::too_many_arguments)]
fn executable_files_match(
    left_volume_serial_number: u32,
    left_file_index_high: u32,
    left_file_index_low: u32,
    left_number_of_links: u32,
    left_contains_reparse_point: bool,
    left_final_path: &str,
    right_volume_serial_number: u32,
    right_file_index_high: u32,
    right_file_index_low: u32,
    right_number_of_links: u32,
    right_contains_reparse_point: bool,
    right_final_path: &str,
) -> bool {
    !left_contains_reparse_point
        && !right_contains_reparse_point
        && left_number_of_links == 1
        && right_number_of_links == 1
        && left_volume_serial_number == right_volume_serial_number
        && left_file_index_high == right_file_index_high
        && left_file_index_low == right_file_index_low
        && !left_final_path.is_empty()
        && !right_final_path.is_empty()
        && left_final_path.to_uppercase() == right_final_path.to_uppercase()
}

fn basic_file_identities_match(
    left_volume_serial_number: u32,
    left_file_index_high: u32,
    left_file_index_low: u32,
    right_volume_serial_number: u32,
    right_file_index_high: u32,
    right_file_index_low: u32,
) -> bool {
    left_volume_serial_number == right_volume_serial_number
        && left_file_index_high == right_file_index_high
        && left_file_index_low == right_file_index_low
}

/// Fully verified named-pipe client identity (082 slice 1): peer policy plus
/// the client executable path and its on-disk file identity when verifiable.
#[derive(Clone, Debug)]
pub struct VerifiedPipePeer {
    pub process_id: u32,
    pub session_id: u32,
    pub service_account: bool,
    pub user_sid: String,
    pub executable_path: String,
    pub executable_final_path: String,
    pub executable_file: Option<VerifiedExecutableFileIdentity>,
}

/// On-disk identity of the verified client's executable file.
#[derive(Clone, Debug)]
pub struct VerifiedExecutableFileIdentity {
    pub volume_serial_number: u32,
    pub file_index_high: u32,
    pub file_index_low: u32,
    pub number_of_links: u32,
    pub contains_reparse_point: bool,
    pub final_path: String,
}

/// Compares two paths by on-disk file identity, mirroring the C++
/// `pathsReferToSameFile` contract.
#[must_use]
pub fn paths_refer_to_same_file(left: &[u16], right: &[u16]) -> bool {
    let left = basic_file_identity(left);
    if left.status == 0 {
        return false;
    }
    let right = basic_file_identity(right);
    right.status != 0
        && basic_file_identities_match(
            left.volume_serial_number,
            left.file_index_high,
            left.file_index_low,
            right.volume_serial_number,
            right.file_index_high,
            right.file_index_low,
        )
}

mod system_appearance;
pub use system_appearance::*;
mod process_identity;
pub use process_identity::*;
mod abi_types;
pub use abi_types::*;
mod file_identity;
use file_identity::*;
mod capi;
pub use capi::*;

#[cfg(test)]
mod tests;
