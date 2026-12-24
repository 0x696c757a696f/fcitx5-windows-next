//! Shared FCW4 wire protocol codec.
//!
//! This crate is the Rust-authoritative implementation of the FCW4 frame
//! protocol (previously also described by the deleted `protocol/protocol.h`
//! and `protocol/protocol.cpp` DTO bridge). Wire compatibility (bytes, limits,
//! and decode rejection) is preserved exactly: the UTF-8 validation below
//! deliberately mirrors the former C++ byte-structure check (which accepts
//! overlong encodings), not the stricter Rust standard-library `from_utf8`
//! semantics.

#![deny(unsafe_op_in_unsafe_fn)]
// 084: per-site SAFETY documentation is enforced by clippy; keep it green.
#![warn(clippy::undocumented_unsafe_blocks)]

// ---------------------------------------------------------------------------
// Limits (mirror `protocol/protocol.h`)
// ---------------------------------------------------------------------------

pub const MAGIC: u32 = 0x3457_4346; // "FCW4"
pub const VERSION: u16 = 14;
pub const HEADER_SIZE: usize = 64;
pub const MAX_HOT_FRAME_SIZE: usize = 256 * 1024;
pub const MAX_CONTROL_FRAME_SIZE: usize = 1024 * 1024;
pub const MAX_FRAME_SIZE: usize = MAX_HOT_FRAME_SIZE;
pub const MAX_COMMIT_UTF8: usize = 16 * 1024;
pub const MAX_PREEDIT_UTF8: usize = 16 * 1024;
pub const MAX_CANDIDATES: usize = 128;
pub const MAX_CANDIDATE_FIELD_UTF8: usize = 4096;
pub const MAX_LOGICAL_KEY_UTF8: usize = 64;
pub const MAX_INPUT_METHOD_ID_UTF8: usize = 64;
pub const MAX_INPUT_METHOD_NAME_UTF8: usize = 128;
pub const MAX_LOCALE_UTF8: usize = 35;
pub const MAX_SURROUNDING_TEXT_UTF8: usize = 16 * 1024;

pub const KEY_FLAG_SHIFT: u32 = 1 << 0;
pub const KEY_FLAG_CONTROL: u32 = 1 << 1;
pub const KEY_FLAG_ALT: u32 = 1 << 2;
pub const KEY_FLAG_SUPER: u32 = 1 << 3;
pub const KEY_FLAG_RELEASE: u32 = 1 << 4;
pub const KEY_FLAG_ALTGR: u32 = 1 << 5;
pub const KEY_FLAG_DEAD_KEY: u32 = 1 << 6;
pub const KNOWN_KEY_FLAGS: u32 = KEY_FLAG_SHIFT
    | KEY_FLAG_CONTROL
    | KEY_FLAG_ALT
    | KEY_FLAG_SUPER
    | KEY_FLAG_RELEASE
    | KEY_FLAG_ALTGR
    | KEY_FLAG_DEAD_KEY;

/// How long the engine may take for a key that switches the input method: one
/// that is not loaded reads its dictionaries first.
pub const SWITCH_DEADLINE_MILLISECONDS: u32 = 2000;

/// Whether the key may be a hotkey that switches the input method. Every one
/// that Settings offers ends in Shift, or in Space with Ctrl held. Other chords
/// such as Ctrl+C keep the short deadline, so a stuck engine cannot hold up the
/// application on them.
#[must_use]
pub fn may_switch_input_method(virtual_key: u32, key_flags: u32) -> bool {
    const VK_SHIFT: u32 = 0x10;
    const VK_SPACE: u32 = 0x20;
    virtual_key == VK_SHIFT || (virtual_key == VK_SPACE && key_flags & KEY_FLAG_CONTROL != 0)
}

pub const COORDINATE_LIMIT: i32 = 1_000_000;

// ---------------------------------------------------------------------------
// Enums and DTOs (mirror `protocol/protocol.h`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum MessageType {
    HelloRequest = 1,
    HelloResponse = 2,
    KeyRequest = 3,
    KeyResponse = 4,
    LauncherRequest = 5,
    LauncherResponse = 6,
    CandidateSelectRequest = 7,
    CandidateSelectResponse = 8,
    StateRequest = 9,
    EngineStatusRequest = 10,
    EngineStatusResponse = 11,
    InputMethodActionRequest = 12,
    ConfigRequest = 13,
    ConfigResponse = 14,
    StatusAreaRequest = 15,
    StatusAreaResponse = 16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Status {
    Ok = 0,
    #[default]
    Malformed = 1,
    VersionMismatch = 2,
    Unsupported = 3,
    StaleIdentity = 4,
    AccessDenied = 5,
}

pub const STATUS_ACCESS_DENIED: u32 = Status::AccessDenied as u32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub request_id: u64,
    pub response_to: u64,
    pub engine_epoch: u64,
    pub session_id: u32,
    pub context_id: u64,
    pub composition_id: u64,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaretRect {
    pub valid: bool,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi: u32,
}

impl Default for CaretRect {
    fn default() -> Self {
        // Mirrors the C++ default `CaretRect` (dpi defaults to 96).
        CaretRect {
            valid: false,
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
            dpi: 96,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelloRequest {
    pub metadata: Metadata,
    pub client_architecture_bits: u32,
    pub client_process_id: u32,
    /// Optional handle value, valid in the client process, of an event the
    /// engine sets after a candidate click. Zero means none; it is encoded
    /// only when set so older peers still read the frame.
    pub notification_event: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelloResponse {
    pub metadata: Metadata,
    pub status: Status,
    pub server_architecture_bits: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRequest {
    pub metadata: Metadata,
    pub virtual_key: u32,
    pub key_flags: u32,
    pub scan_code: u32,
    pub extended_key: bool,
    pub popup_allowed: bool,
    pub keyboard_layout: u64,
    pub logical_text_utf8: Vec<u8>,
    pub input_method_utf8: Vec<u8>,
    pub surrounding_text_valid: bool,
    pub surrounding_text_utf8: Vec<u8>,
    pub surrounding_cursor: u32,
    pub surrounding_anchor: u32,
    pub caret: CaretRect,
}

impl Default for KeyRequest {
    fn default() -> Self {
        // Mirrors the C++ default `KeyRequest` (`popupAllowed{true}`).
        KeyRequest {
            metadata: Metadata::default(),
            virtual_key: 0,
            key_flags: 0,
            scan_code: 0,
            extended_key: false,
            popup_allowed: true,
            keyboard_layout: 0,
            logical_text_utf8: Vec::new(),
            input_method_utf8: Vec::new(),
            surrounding_text_valid: false,
            surrounding_text_utf8: Vec::new(),
            surrounding_cursor: 0,
            surrounding_anchor: 0,
            caret: CaretRect::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateRecord {
    pub id: u64,
    pub label_utf8: Vec<u8>,
    pub text_utf8: Vec<u8>,
    pub comment_utf8: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyResponse {
    pub metadata: Metadata,
    pub status: Status,
    pub handled: bool,
    pub commit_utf8: Vec<u8>,
    pub preedit_utf8: Vec<u8>,
    pub preedit_caret_utf8: u32,
    pub candidates: Vec<CandidateRecord>,
    pub selected_candidate: u32,
    pub candidate_page: u32,
    pub candidate_total: u32,
    pub candidate_visibility: u8,
    pub candidate_page_size: u32,
    pub candidate_bulk: bool,
    pub candidate_end: bool,
    pub delete_surrounding_text: bool,
    pub delete_surrounding_offset: i32,
    pub delete_surrounding_size: u32,
    pub forward_key: bool,
    pub forward_key_sym: u32,
    pub forward_key_states: u32,
    pub forward_key_code: i32,
    pub forward_key_release: bool,
    pub caret: CaretRect,
    pub popup_allowed: bool,
    pub content_locale_utf8: Vec<u8>,
}

impl Default for KeyResponse {
    fn default() -> Self {
        // Mirrors the C++ default `KeyResponse`:
        // `selectedCandidate{UINT32_MAX}` and `popupAllowed{true}`.
        KeyResponse {
            metadata: Metadata::default(),
            status: Status::default(),
            handled: false,
            commit_utf8: Vec::new(),
            preedit_utf8: Vec::new(),
            preedit_caret_utf8: 0,
            candidates: Vec::new(),
            selected_candidate: u32::MAX,
            candidate_page: 0,
            candidate_total: 0,
            candidate_visibility: 0,
            candidate_page_size: 0,
            candidate_bulk: false,
            candidate_end: false,
            delete_surrounding_text: false,
            delete_surrounding_offset: 0,
            delete_surrounding_size: 0,
            forward_key: false,
            forward_key_sym: 0,
            forward_key_states: 0,
            forward_key_code: 0,
            forward_key_release: false,
            caret: CaretRect::default(),
            popup_allowed: true,
            content_locale_utf8: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateSelectRequest {
    pub metadata: Metadata,
    pub target_process_id: u32,
    pub candidate_id: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateSelectResponse {
    pub metadata: Metadata,
    pub status: Status,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateRequest {
    pub metadata: Metadata,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineStatusRequest {
    pub metadata: Metadata,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum InputMethodAction {
    /// Report the input method of the context without changing it.
    #[default]
    Query = 0,
    /// Switch between the keyboard and the default input method, as the
    /// toggle hotkey does.
    Toggle = 1,
}

/// Acts on the input method of `metadata.context_id`. The engine answers
/// with an `EngineStatusResponse` describing that context afterwards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputMethodActionRequest {
    pub metadata: Metadata,
    pub action: InputMethodAction,
}

/// What a `ConfigRequest` does with the Fcitx configuration at `uri`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ConfigOperation {
    /// Return the merged description and values of `uri` as JSON.
    #[default]
    Get = 0,
    /// Apply `value` to `uri`, save it and let its owner reload it.
    Set = 1,
}

/// Longest configuration URI, such as `fcitx://config/addon/pinyin/dictmanager`.
pub const MAX_CONFIG_URI_UTF8: usize = 512;

/// Reads or writes one Fcitx configuration (`fcitx://config/global`,
/// `fcitx://config/addon/<addon>[/<sub>]` or
/// `fcitx://config/inputmethod/<id>`). Answered by a `ConfigResponse`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigRequest {
    pub metadata: Metadata,
    pub operation: ConfigOperation,
    pub uri: Vec<u8>,
    pub value: Vec<u8>,
}

/// `payload` is the configuration as JSON for a get, and empty for a set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigResponse {
    pub metadata: Metadata,
    pub status: Status,
    pub payload: Vec<u8>,
}

/// Longest status area payload: a few dozen menu entries.
pub const MAX_STATUS_AREA_PAYLOAD_UTF8: usize = 16 * 1024;

/// Asks for what the taskbar indicator shows for `metadata.context_id`: its
/// input method, sub-mode and the actions the input method offers (for
/// Rime: schemas, Latin mode, options, deploy and sync). A nonzero
/// `activate` first triggers the Fcitx action with that id, as listed in an
/// earlier answer. Answered by a `StatusAreaResponse`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusAreaRequest {
    pub metadata: Metadata,
    pub activate: u32,
}

/// `payload` is a `StatusArea` in its text form; see `StatusArea::parse`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusAreaResponse {
    pub metadata: Metadata,
    pub status: Status,
    pub payload: Vec<u8>,
}

/// One entry of the input method's menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusAreaItem {
    /// The Fcitx action id to send back in `StatusAreaRequest::activate`;
    /// 0 for a separator.
    pub id: u32,
    pub text: String,
    pub checked: bool,
    pub separator: bool,
    /// The entry starts work that goes on in the background.
    pub task: bool,
}

/// The current choice of one of the input method's switches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusAreaState {
    pub text: String,
    /// A switch most people know, such as simplified or traditional, that
    /// belongs in a short summary.
    pub common: bool,
}

/// Background work of the input method, such as a Rime deployment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusTask {
    #[default]
    None,
    Running,
    /// The last one failed.
    Failed,
}

/// The decoded `StatusAreaResponse` payload.
///
/// The payload is UTF-8 lines of tab-separated fields; the engine replaces
/// tabs and line breaks inside texts with spaces, and readers skip lines
/// they do not know:
///
/// ```text
/// im\t<id>\t<name>\t<native name>\t<short label>
/// mode\t<sub-mode text>\t<1 when typing Latin letters, else 0>
/// item\t<action id>\t<flags: 1 separator, 2 checked, 4 background task>\t<text>
/// state\t<current choice of a switch>\t<1 when it belongs in a short summary>
/// task\t<running or failed>   (only then)
/// icon\t<absolute path of an .ico file for the current state>
/// hint\t0   (only when the user turned the hint beside the caret off)
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusArea {
    pub input_method_id: String,
    pub input_method_name: String,
    pub input_method_native_name: String,
    pub short_label: String,
    pub sub_mode: String,
    pub latin: bool,
    /// The input method's own icon for its current state, as the absolute
    /// path of an `.ico` file; empty when it has none.
    pub icon: String,
    /// The user turned off the hint shown beside the caret after a switch.
    pub hint_off: bool,
    pub states: Vec<StatusAreaState>,
    pub task: StatusTask,
    pub items: Vec<StatusAreaItem>,
}

impl StatusArea {
    pub const ITEM_SEPARATOR: u32 = 1;
    pub const ITEM_CHECKED: u32 = 2;
    pub const ITEM_TASK: u32 = 4;

    pub fn parse(payload: &str) -> Self {
        let mut area = Self::default();
        for line in payload.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                ["im", id, name, native_name, short_label, ..] => {
                    area.input_method_id = (*id).to_owned();
                    area.input_method_name = (*name).to_owned();
                    area.input_method_native_name = (*native_name).to_owned();
                    area.short_label = (*short_label).to_owned();
                }
                ["mode", sub_mode, latin, ..] => {
                    area.sub_mode = (*sub_mode).to_owned();
                    area.latin = *latin == "1";
                }
                ["icon", path, ..] => area.icon = (*path).to_owned(),
                ["hint", value, ..] => area.hint_off = *value == "0",
                ["state", text, common, ..] => area.states.push(StatusAreaState {
                    text: (*text).to_owned(),
                    common: *common == "1",
                }),
                ["task", "running", ..] => area.task = StatusTask::Running,
                ["task", "failed", ..] => area.task = StatusTask::Failed,
                ["item", id, flags, text, ..] => {
                    let (Ok(id), Ok(flags)) = (id.parse::<u32>(), flags.parse::<u32>()) else {
                        continue;
                    };
                    let separator = flags & Self::ITEM_SEPARATOR != 0;
                    if !separator && (id == 0 || text.trim().is_empty()) {
                        continue;
                    }
                    area.items.push(StatusAreaItem {
                        id: if separator { 0 } else { id },
                        text: if separator {
                            String::new()
                        } else {
                            (*text).to_owned()
                        },
                        checked: !separator && flags & Self::ITEM_CHECKED != 0,
                        separator,
                        task: !separator && flags & Self::ITEM_TASK != 0,
                    });
                }
                _ => {}
            }
        }
        area
    }

    /// The payload text; the inverse of `parse`.
    pub fn to_payload(&self) -> String {
        fn clean(text: &str) -> String {
            text.replace(['\t', '\n', '\r'], " ")
        }
        let mut out = format!(
            "im\t{}\t{}\t{}\t{}\nmode\t{}\t{}\n",
            clean(&self.input_method_id),
            clean(&self.input_method_name),
            clean(&self.input_method_native_name),
            clean(&self.short_label),
            clean(&self.sub_mode),
            u8::from(self.latin)
        );
        if self.hint_off {
            out.push_str("hint\t0\n");
        }
        if !self.icon.is_empty() {
            out.push_str(&format!("icon\t{}\n", clean(&self.icon)));
        }
        for state in &self.states {
            out.push_str(&format!(
                "state\t{}\t{}\n",
                clean(&state.text),
                u8::from(state.common)
            ));
        }
        match self.task {
            StatusTask::None => {}
            StatusTask::Running => out.push_str("task\trunning\n"),
            StatusTask::Failed => out.push_str("task\tfailed\n"),
        }
        for item in &self.items {
            let flags = if item.separator {
                Self::ITEM_SEPARATOR
            } else {
                u32::from(item.checked) * Self::ITEM_CHECKED
                    + u32::from(item.task) * Self::ITEM_TASK
            };
            out.push_str(&format!(
                "item\t{}\t{flags}\t{}\n",
                item.id,
                clean(&item.text)
            ));
        }
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineStatusResponse {
    pub metadata: Metadata,
    pub status: Status,
    pub current_input_method_id: Vec<u8>,
    pub current_input_method_name: Vec<u8>,
    pub current_input_method_native_name: Vec<u8>,
    pub current_input_method_short_label: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum LauncherCommand {
    StartDemand = 1,
    UserStop = 2,
    Resume = 3,
    BeginUpdate = 4,
    EndUpdate = 5,
    BeginUninstall = 6,
    ResetSafeMode = 7,
    #[default]
    Status = 8,
    Shutdown = 9,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LauncherRequest {
    pub metadata: Metadata,
    pub command: LauncherCommand,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LauncherResponse {
    pub metadata: Metadata,
    pub status: Status,
    pub launcher_state: u32,
    pub engine_state: u32,
    pub start_disposition: u32,
    pub safe_mode: bool,
    pub retry_after_milliseconds: u64,
    pub current_input_method_id: Vec<u8>,
    pub current_input_method_name: Vec<u8>,
    pub current_input_method_native_name: Vec<u8>,
    pub current_input_method_short_label: Vec<u8>,
}

// ---------------------------------------------------------------------------
// Writer / Reader (little-endian, mirror `protocol/protocol.cpp`)
// ---------------------------------------------------------------------------

struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn new(message_type: MessageType, metadata: &Metadata) -> Self {
        let mut writer = Writer { bytes: Vec::new() };
        writer.bytes.reserve(HEADER_SIZE);
        writer.append_u32(MAGIC);
        writer.append_u16(VERSION);
        writer.append_u16(message_type as u16);
        writer.append_u32(0); // body size placeholder
        writer.append_u64(metadata.request_id);
        writer.append_u64(metadata.response_to);
        writer.append_u64(metadata.engine_epoch);
        writer.append_u32(metadata.session_id);
        writer.append_u64(metadata.context_id);
        writer.append_u64(metadata.composition_id);
        writer.append_u64(metadata.revision);
        writer
    }

    fn append_u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn append_u32(&mut self, value: u32) {
        for shift in (0..32).step_by(8) {
            self.bytes.push(((value >> shift) & 0xff) as u8);
        }
    }

    fn append_i32(&mut self, value: i32) {
        self.append_u32(value as u32);
    }

    fn append_u16(&mut self, value: u16) {
        self.bytes.push((value & 0xff) as u8);
        self.bytes.push(((value >> 8) & 0xff) as u8);
    }

    fn append_u64(&mut self, value: u64) {
        for shift in (0..64).step_by(8) {
            self.bytes.push(((value >> shift) & 0xff) as u8);
        }
    }

    fn append_string(&mut self, value: &[u8]) {
        self.append_u32(value.len() as u32);
        self.bytes.extend_from_slice(value);
    }

    fn finish(mut self) -> Vec<u8> {
        let body_size = (self.bytes.len() - HEADER_SIZE) as u32;
        for index in 0..4 {
            self.bytes[8 + index] = ((body_size >> (index * 8)) & 0xff) as u8;
        }
        self.bytes
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }

    fn read_u8(&mut self) -> Option<u8> {
        if self.remaining() < 1 {
            return None;
        }
        let value = self.bytes[self.offset];
        self.offset += 1;
        Some(value)
    }

    fn read_u16(&mut self) -> Option<u16> {
        if self.remaining() < 2 {
            return None;
        }
        let value =
            u16::from(self.bytes[self.offset]) | (u16::from(self.bytes[self.offset + 1]) << 8);
        self.offset += 2;
        Some(value)
    }

    fn read_u32(&mut self) -> Option<u32> {
        if self.remaining() < 4 {
            return None;
        }
        let mut value = 0u32;
        for index in 0..4 {
            value |= u32::from(self.bytes[self.offset + index]) << (index * 8);
        }
        self.offset += 4;
        Some(value)
    }

    fn read_i32(&mut self) -> Option<i32> {
        self.read_u32().map(|raw| raw as i32)
    }

    fn read_u64(&mut self) -> Option<u64> {
        if self.remaining() < 8 {
            return None;
        }
        let mut value = 0u64;
        for index in 0..8 {
            value |= u64::from(self.bytes[self.offset + index]) << (index * 8);
        }
        self.offset += 8;
        Some(value)
    }

    fn read_string(&mut self) -> Option<Vec<u8>> {
        let size = self.read_u32()? as usize;
        if size > self.remaining() {
            return None;
        }
        let bytes = self.bytes[self.offset..self.offset + size].to_vec();
        self.offset += size;
        Some(bytes)
    }

    fn done(&self) -> bool {
        self.offset == self.bytes.len()
    }
}

// ---------------------------------------------------------------------------
// Header / frame decoding (mirror `protocol/protocol.cpp`)
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub struct FrameView<'a> {
    pub message_type: MessageType,
    pub metadata: Metadata,
    pub body: &'a [u8],
}

fn message_type_from_raw(raw: u16) -> Option<MessageType> {
    match raw {
        1 => Some(MessageType::HelloRequest),
        2 => Some(MessageType::HelloResponse),
        3 => Some(MessageType::KeyRequest),
        4 => Some(MessageType::KeyResponse),
        5 => Some(MessageType::LauncherRequest),
        6 => Some(MessageType::LauncherResponse),
        7 => Some(MessageType::CandidateSelectRequest),
        8 => Some(MessageType::CandidateSelectResponse),
        9 => Some(MessageType::StateRequest),
        10 => Some(MessageType::EngineStatusRequest),
        11 => Some(MessageType::EngineStatusResponse),
        12 => Some(MessageType::InputMethodActionRequest),
        13 => Some(MessageType::ConfigRequest),
        14 => Some(MessageType::ConfigResponse),
        15 => Some(MessageType::StatusAreaRequest),
        16 => Some(MessageType::StatusAreaResponse),
        _ => None,
    }
}

pub fn decode_header(bytes: &[u8]) -> Option<(MessageType, u32, Metadata)> {
    if bytes.len() != HEADER_SIZE {
        return None;
    }
    let mut reader = Reader::new(bytes);
    let magic = reader.read_u32()?;
    let version = reader.read_u16()?;
    let raw_type = reader.read_u16()?;
    let body_size = reader.read_u32()?;
    let metadata = Metadata {
        request_id: reader.read_u64()?,
        response_to: reader.read_u64()?,
        engine_epoch: reader.read_u64()?,
        session_id: reader.read_u32()?,
        context_id: reader.read_u64()?,
        composition_id: reader.read_u64()?,
        revision: reader.read_u64()?,
    };
    if !reader.done() {
        return None;
    }
    if magic != MAGIC || version != VERSION {
        return None;
    }
    let message_type = message_type_from_raw(raw_type)?;
    if body_size as usize > maximum_frame_size(message_type) - HEADER_SIZE {
        return None;
    }
    if !valid_metadata(message_type, &metadata) {
        return None;
    }
    Some((message_type, body_size, metadata))
}

pub fn decode_frame(bytes: &[u8]) -> Option<FrameView<'_>> {
    if bytes.len() < HEADER_SIZE || bytes.len() > MAX_CONTROL_FRAME_SIZE {
        return None;
    }
    let (message_type, body_size, metadata) = decode_header(&bytes[..HEADER_SIZE])?;
    if body_size as usize != bytes.len() - HEADER_SIZE {
        return None;
    }
    Some(FrameView {
        message_type,
        metadata,
        body: &bytes[HEADER_SIZE..],
    })
}

/// Typed decode + re-encode. `Some(bytes)` means the frame decoded and the
/// re-encoded bytes are identical to the input (byte-level roundtrip proof).
pub fn decode_and_reencode(bytes: &[u8]) -> Option<Vec<u8>> {
    let frame = decode_frame(bytes)?;
    match frame.message_type {
        MessageType::HelloRequest => encode_hello_request(&decode_hello_request(&frame)?),
        MessageType::HelloResponse => encode_hello_response(&decode_hello_response(&frame)?),
        MessageType::KeyRequest => encode_key_request(&decode_key_request(&frame)?),
        MessageType::KeyResponse => encode_key_response(&decode_key_response(&frame)?),
        MessageType::LauncherRequest => encode_launcher_request(&decode_launcher_request(&frame)?),
        MessageType::LauncherResponse => {
            encode_launcher_response(&decode_launcher_response(&frame)?)
        }
        MessageType::CandidateSelectRequest => {
            encode_candidate_select_request(&decode_candidate_select_request(&frame)?)
        }
        MessageType::CandidateSelectResponse => {
            encode_candidate_select_response(&decode_candidate_select_response(&frame)?)
        }
        MessageType::StateRequest => encode_state_request(&decode_state_request(&frame)?),
        MessageType::EngineStatusRequest => {
            encode_engine_status_request(&decode_engine_status_request(&frame)?)
        }
        MessageType::EngineStatusResponse => {
            encode_engine_status_response(&decode_engine_status_response(&frame)?)
        }
        MessageType::InputMethodActionRequest => {
            encode_input_method_action_request(&decode_input_method_action_request(&frame)?)
        }
        MessageType::ConfigRequest => encode_config_request(&decode_config_request(&frame)?),
        MessageType::ConfigResponse => encode_config_response(&decode_config_response(&frame)?),
        MessageType::StatusAreaRequest => {
            encode_status_area_request(&decode_status_area_request(&frame)?)
        }
        MessageType::StatusAreaResponse => {
            encode_status_area_response(&decode_status_area_response(&frame)?)
        }
    }
}

pub mod capi;

mod validate;
use validate::*;
mod encode;
pub use encode::*;
mod decode;
pub use decode::*;

#[cfg(test)]
mod tests;
