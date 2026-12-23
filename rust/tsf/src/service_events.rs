#![deny(unsafe_op_in_unsafe_fn)]

//! The TSF callbacks of the text service.

use super::*;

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
                self.hold_modifier(wparam.0 as u16);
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
            if is_modifier_key(wparam.0 as u16) {
                // Chromium skips the test calls, so this is all it sends.
                self.hold_modifier(wparam.0 as u16);
                return Ok(BOOL(0));
            }
            self.runtime.borrow_mut().modifier_chord = None;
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
                    // OnTestKeyUp took the chord if the host called it. If
                    // not, as in Chromium, the chord is still held here.
                    let kept = kept.or_else(|| {
                        is_modifier_key(virtual_key)
                            .then(|| self.take_modifier_chord_result(context))
                            .flatten()
                    });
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
