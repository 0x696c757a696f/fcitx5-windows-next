#![deny(unsafe_op_in_unsafe_fn)]

//! Applies engine results to the document: composition, candidates and modifier chords.

use super::*;

impl Fcitx5TsfService {
    pub(super) fn apply_engine_result(
        &self,
        context: &ITfContext,
        result: EngineKeyResult,
    ) -> Result<bool> {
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

    /// The context whose candidate list with this serial number is still the
    /// one on display.
    pub(super) fn current_candidate_context(&self, serial: isize) -> Option<(u64, ITfContext)> {
        let runtime = self.runtime.borrow();
        if !runtime.active || runtime.guard_fail_open || runtime.candidate_serial != serial {
            return None;
        }
        Some((
            runtime.candidate_context_id?,
            runtime.candidate_context.clone()?,
        ))
    }

    pub(super) fn finalize_candidate(&self, index: usize, serial: isize) {
        let Some((context_id, _)) = self.current_candidate_context(serial) else {
            return;
        };
        let mut runtime = self.runtime.borrow_mut();
        let Some(candidate_id) = runtime.candidate_ids.get(index).copied() else {
            return;
        };
        let chosen = runtime
            .engine_client
            .as_mut()
            .and_then(|client| client.select_candidate(context_id, candidate_id));
        if chosen.is_none() {
            trace_event("host_candidate_choice_failed");
        }
    }

    pub(super) fn abort_candidates(&self, serial: isize) {
        let Some((_, context)) = self.current_candidate_context(serial) else {
            return;
        };
        self.reset_engine_composition(&context);
        let _ = self.request_edit(&context, TextEditAction::ClearComposition);
        self.end_candidate_ui();
    }

    pub(super) fn handle_candidate_notification(&self) {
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

    pub(super) fn request_edit(
        &self,
        context: &ITfContext,
        action: TextEditAction,
    ) -> Result<bool> {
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

    pub(super) fn begin_candidate_ui(&self, context: &ITfContext, result: &EngineKeyResult) {
        if result.candidates.is_empty()
            || result.candidate_visibility == CANDIDATE_VISIBILITY_HIDDEN
        {
            self.end_candidate_ui();
            return;
        }
        // SAFETY: `context` is a live TSF context on its own thread.
        let document = unsafe { context.GetDocumentMgr() }.ok();
        let target = {
            let mut runtime = self.runtime.borrow_mut();
            runtime.candidate_serial = runtime.candidate_serial.wrapping_add(1);
            runtime.candidate_ids = result.candidates.iter().map(|record| record.id).collect();
            CandidateChoiceTarget {
                window: runtime.candidate_dispatch_window,
                serial: runtime.candidate_serial,
            }
        };
        let candidate = ComObject::new(Fcitx5CandidateListUiElement::new(
            result.candidates.clone(),
            result.selected_candidate,
            document,
            target,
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

    pub(super) fn end_candidate_ui(&self) {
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
    pub(super) fn reset_engine_composition(&self, context: &ITfContext) {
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
    pub(super) fn reconcile_terminated_composition(&self) {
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
    pub(super) fn abandon_composition(&self, focused: Option<u64>) {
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
    pub(super) fn composing_in(&self, context: &ITfContext) -> bool {
        let runtime = self.runtime.borrow();
        runtime.composition.is_some()
            && runtime
                .composition_context
                .as_ref()
                .is_some_and(|owner| Self::context_id(owner) == Self::context_id(context))
    }

    /// Whether `result` for a key in `context` leaves the TSF's composition
    /// behind; see [`composition_out_of_sync`].
    pub(super) fn leaves_composition_behind(
        &self,
        context: &ITfContext,
        result: Option<&EngineKeyResult>,
    ) -> bool {
        self.composing_in(context) && composition_out_of_sync(result)
    }

    /// Ends a composition the engine no longer knows about, then lets the
    /// key do what the engine says, or what the app would do with it.
    /// Returns whether the key is eaten.
    pub(super) fn resolve_out_of_sync_composition(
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

    /// Notes that a modifier went down; released on its own, it may switch the
    /// input method.
    pub(super) fn hold_modifier(&self, virtual_key: u16) {
        let key_flags = Self::keyboard_state_flags(false) | modifier_key_flag(virtual_key);
        let mut runtime = self.runtime.borrow_mut();
        runtime.modifier_chord = ModifierChord::pressed(
            runtime.modifier_chord,
            key_flags,
            common::engine_client::tick_milliseconds(),
        );
    }

    /// Sends a released switch chord ("Shift", "Ctrl+Shift" or "Alt+Shift")
    /// to the engine when no other key was pressed while it was held, so
    /// Ctrl+Shift+T and capital letters keep working. Returns the answer to
    /// apply in OnKeyUp, which may change the document: the engine commits
    /// the typed code when the hotkey switches the input method.
    /// OnTestKeyUp may not edit the document itself.
    pub(super) fn take_modifier_chord_result(
        &self,
        context: &ITfContext,
    ) -> Option<Option<EngineKeyResult>> {
        let chord = self.runtime.borrow_mut().modifier_chord.take()?;
        let flags = chord.released(
            common::engine_client::tick_milliseconds(),
            self.composing_in(context),
        )?;
        if Fcitx5TsfService::context_has_sensitive_input_scope(context) {
            return None;
        }
        let context_id = Self::context_id(context);
        let (virtual_key, scan_code, extended_key, keyboard_layout) =
            Self::physical_key_fields(WPARAM(usize::from(VK_SHIFT.0)), LPARAM(0));
        let send = |flags: u32| {
            let surrounding = self.read_surrounding_snapshot(context);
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
        let mut result = send(flags);
        // Shift is not the switch hotkey, so it is the input method's own:
        // Rime commits the typed code and changes to Latin letters once it
        // sees the release too.
        if flags == protocol::KEY_FLAG_SHIFT
            && result
                .as_ref()
                .is_some_and(|result| !result.handled && result.commit.is_empty())
        {
            result = send(flags | protocol::KEY_FLAG_RELEASE);
        }
        if result
            .as_ref()
            .is_some_and(|result| result.handled || !result.commit.is_empty())
        {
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
    pub(super) fn apply_modifier_chord_result(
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
