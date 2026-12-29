#![forbid(unsafe_code)]

//! The connection of this thread to the engine.

use super::*;

#[derive(Default)]
pub(super) struct EngineClient {
    pub(super) pipe_name: Vec<u16>,
    pub(super) launcher_pipe_name: Vec<u16>,
    pub(super) generation: Vec<u16>,
    pub(super) test_namespace: Vec<u16>,
    pub(super) expected_engine_path: Vec<u16>,
    pub(super) expected_launcher_path: Vec<u16>,
    pub(super) identity: CurrentIdentity,
    pub(super) pipe: Option<PipeClient>,
    pub(super) handshake_complete: bool,
    pub(super) engine_epoch: u64,
    pub(super) contexts: HashMap<u64, EngineContextState>,
    pub(super) module_path: Vec<u16>,
    pub(super) failure_streak: u32,
    pub(super) retry_at: u64,
    pub(super) last_used: u64,
    pub(super) mode_retry_at: u64,
    /// Whether the last key may have switched the input method. The first key
    /// after a switch reads dictionaries from disk and gets as long.
    pub(super) after_switch: bool,
    /// The caret of the last key sent for a context, where the mode hint
    /// appears after a switch.
    pub(super) last_caret: Option<(u64, protocol::CaretRect)>,
    /// This thread's candidate-click event. Its handle value goes to the
    /// engine in hello, so the client keeps it open while connected.
    pub(super) candidate_notification: Option<Arc<common::LocalEvent>>,
    /// Receives each answer from the engine.
    pub(super) response_buffer: Vec<u8>,
}

impl EngineClient {
    pub(super) fn new_for_current_module(module_path: &[u16]) -> Option<Self> {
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
    pub(super) fn follow_current_generation(&mut self) {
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
    pub(super) fn begin_request(&mut self, cold_start: bool) -> Option<u64> {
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
    pub(super) fn drop_stale_connection(&mut self, now: u64) {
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

    pub(super) fn record_failure(&mut self) {
        self.failure_streak = self.failure_streak.saturating_add(1);
        let backoff = (ENGINE_RETRY_BASE_MILLISECONDS << (self.failure_streak - 1).min(5))
            .min(ENGINE_RETRY_MAX_MILLISECONDS);
        self.retry_at = common::engine_client::tick_milliseconds().saturating_add(backoff);
        trace_format!(
            "engine_client_backoff streak={} milliseconds={backoff}",
            self.failure_streak
        );
    }

    pub(super) fn endpoint_name(
        identity: &CurrentIdentity,
        generation: &[u16],
        test_namespace: &[u16],
        channel: &[u16],
    ) -> Option<Vec<u16>> {
        Self::local_name(identity, generation, test_namespace, 0, channel)
    }

    pub(super) fn local_name(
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

    pub(super) fn candidate_notification_name(&self) -> Option<OsString> {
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

    pub(super) fn disconnect(&mut self) {
        self.pipe = None;
        self.handshake_complete = false;
        self.engine_epoch = 0;
        self.contexts.clear();
    }

    pub(super) fn connect(&mut self, deadline: u64) -> bool {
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
            trace_format!(
                "engine_client_verify_peer_failed error={}",
                std::io::Error::last_os_error()
            );
            return false;
        }
        self.pipe = Some(pipe);
        self.last_used = common::engine_client::tick_milliseconds();
        trace_event("engine_client_connect_success");
        true
    }

    pub(super) fn launcher_policy(&self) -> (u32, bool) {
        if self.expected_launcher_path.is_empty() {
            (PEER_POLICY_DEVELOPMENT_SAME_USER_SESSION, true)
        } else {
            (PEER_POLICY_EXACT_EXECUTABLE, false)
        }
    }

    pub(super) fn request_launcher_start(&mut self, deadline: u64) -> bool {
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
            trace_format!(
                "engine_client_verify_launcher_peer_failed error={}",
                std::io::Error::last_os_error()
            );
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

    pub(super) fn ipc_denied(&self) -> bool {
        app_compat::IPC_DENIAL.active(common::engine_client::tick_milliseconds())
    }

    /// Whether a launcher is already serving this generation's pipe.
    pub(super) fn launcher_running(&self) -> bool {
        !self.launcher_pipe_name.is_empty()
            && common::named_pipe_is_available(
                &OsString::from_wide(&self.launcher_pipe_name),
                Duration::from_millis(1),
            )
    }

    pub(super) fn start_launcher_process(&self) -> bool {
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

    pub(super) fn ensure_engine_available(&mut self, deadline: u64) -> bool {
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

    pub(super) fn transact(&mut self, request: Vec<u8>, deadline: u64) -> Option<Vec<u8>> {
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

    pub(super) fn handshake(&mut self, deadline: u64) -> bool {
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

    pub(super) fn process_key(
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
        let switch = protocol::may_switch_input_method(virtual_key, key_flags);
        let after_switch = std::mem::replace(&mut self.after_switch, switch);
        let mut deadline = self.begin_request(new_context)?;
        if !new_context && (switch || after_switch) {
            deadline =
                common::engine_client::deadline_after_milliseconds(SWITCH_DEADLINE_MILLISECONDS);
        }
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
            candidates.push(CandidateUiRecord {
                id: candidate.id,
                text,
            });
        }
        Some(
            EngineKeyResult {
                handled: scalars.handled != 0,
                commit,
                preedit,
                candidates,
                selected_candidate: scalars.selected_candidate,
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

    pub(super) fn poll_state(&mut self, context_id: u64) -> Option<EngineKeyResult> {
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
            candidates.push(CandidateUiRecord {
                id: candidate.id,
                text,
            });
        }
        Some(
            EngineKeyResult {
                handled: response.handled,
                commit,
                preedit,
                candidates,
                selected_candidate: response.selected_candidate,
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

    /// Chooses a candidate the last answer for this context showed. The
    /// engine then signals this thread, as after a click in the candidate
    /// window, and the text arrives with that notification.
    pub(super) fn select_candidate(&mut self, context_id: u64, candidate_id: u64) -> Option<()> {
        let context_state = self.contexts.get(&context_id).cloned()?;
        let deadline = self.begin_request(false)?;
        let request_id = common::engine_client::next_pipe_client_request_id();
        let request = protocol::CandidateSelectRequest {
            metadata: protocol::Metadata {
                request_id,
                engine_epoch: self.engine_epoch,
                session_id: self.identity.session_id,
                context_id,
                composition_id: context_state.composition_id,
                revision: context_state.revision,
                ..protocol::Metadata::default()
            },
            target_process_id: std::process::id(),
            candidate_id,
        };
        let request = protocol::encode_candidate_select_request(&request)?;
        let response_bytes = self.transact(request, deadline)?;
        let frame = protocol::decode_frame(&response_bytes)?;
        let response = protocol::decode_candidate_select_response(&frame)?;
        (response.status == protocol::Status::Ok && response.metadata.response_to == request_id)
            .then_some(())
    }

    /// Reports or toggles the input method of one context for the taskbar
    /// indicator. A query only attaches to an engine that is already
    /// running, so focus changes never launch it or wait on a cold start;
    /// a click on the indicator may launch it like a key press would.
    pub(super) fn input_method_action(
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
    pub(super) fn status_area(
        &mut self,
        context_id: u64,
        activate: u32,
    ) -> Option<InputModeStatus> {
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

    pub(super) fn caret_for(&self, context_id: u64) -> Option<protocol::CaretRect> {
        self.last_caret
            .filter(|(owner, _)| *owner == context_id)
            .map(|(_, caret)| caret)
    }

    /// Whether the last request failed and keys are passing through.
    pub(super) fn unavailable(&self) -> bool {
        self.failure_streak > 0
    }

    pub(super) fn attach_for_input_mode(&mut self) -> Option<u64> {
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

    /// A program installed next to the launcher, such as `fcitx5-config.exe`.
    pub(super) fn sibling_program(&self, file_name: &str) -> Option<PathBuf> {
        if self.expected_launcher_path.is_empty() {
            return None;
        }
        let launcher = PathBuf::from(String::from_utf16(&self.expected_launcher_path).ok()?);
        Some(launcher.parent()?.join(file_name))
    }
}
