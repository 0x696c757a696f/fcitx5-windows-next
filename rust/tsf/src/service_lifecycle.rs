#![deny(unsafe_op_in_unsafe_fn)]

//! Activation, focus and the input mode indicator.

use super::*;

impl Fcitx5TsfService {
    pub(super) fn activate_runtime(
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

    pub(super) fn stop_candidate_notification_watch(&self) {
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

    pub(super) fn deactivate_runtime(&self) -> Result<()> {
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

    pub(super) fn remove_input_mode_item(&self) {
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

    pub(super) fn focused_context_id(&self) -> Option<u64> {
        let thread_manager = self.runtime.borrow().thread_manager.clone()?;
        // SAFETY: the thread manager is live while the service is active and
        // this runs on its thread.
        let context = unsafe { thread_manager.GetFocus().ok()?.GetTop().ok()? };
        Some(Self::context_id(&context))
    }

    /// Updates the taskbar indicator for one context. With `activate` it
    /// first runs that status area action; with `announce` a change of mode
    /// also shows beside the caret.
    pub(super) fn update_input_mode(&self, context_id: u64, update: ModeUpdate) -> bool {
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
        if update != ModeUpdate::Query && !status.hint_off {
            if let Some(text) = previous.and_then(|previous| status.change_text(&previous)) {
                let icon = (!status.icon.is_empty()).then_some(status.icon.as_str());
                self.show_mode_hint(&text, icon, caret);
            }
        }
        true
    }

    pub(super) fn show_mode_hint(
        &self,
        text: &str,
        icon: Option<&str>,
        caret: Option<protocol::CaretRect>,
    ) {
        let Some(caret) = caret.or_else(mode_hint::gui_thread_caret) else {
            return;
        };
        let mut runtime = self.runtime.borrow_mut();
        if runtime.mode_hint.is_none() {
            runtime.mode_hint = mode_hint::ModeHint::new();
        }
        if let Some(hint) = &runtime.mode_hint {
            hint.show(text, icon, caret);
        }
    }

    pub(super) fn refresh_input_mode(&self, context_id: u64) {
        self.update_input_mode(context_id, ModeUpdate::Query);
    }

    /// After a key that may have switched the mode, such as Shift or
    /// Ctrl+Space.
    pub(super) fn announce_input_mode(&self, context_id: u64) {
        self.update_input_mode(context_id, ModeUpdate::Announce);
    }

    /// Shows in the taskbar that keys pass through while the engine is away,
    /// and the input method again once it answers.
    pub(super) fn note_engine_health(&self, context_id: u64, unavailable: bool) {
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

    pub(super) fn toggle_input_mode(&self) {
        if let Some(context_id) = self.focused_context_id() {
            self.update_input_mode(context_id, ModeUpdate::Toggle);
        }
    }

    /// The input method's own menu entries for the indicator's popup menu.
    pub(super) fn status_menu(&self) -> Vec<protocol::StatusAreaItem> {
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

    fn sibling_program(&self, file_name: &str) -> Option<PathBuf> {
        self.runtime
            .borrow()
            .engine_client
            .as_ref()
            .and_then(|client| client.sibling_program(file_name))
    }

    pub(super) fn open_settings(&self) {
        let Some(path) = self.sibling_program("fcitx5-config.exe") else {
            trace_event("open_settings_no_path");
            return;
        };
        if let Err(error) = Command::new(&path).spawn() {
            trace_format!("open_settings_failed error={error}");
        }
    }

    /// Asks the control tool to stop the engine and start it again. The tool
    /// is a console program, so it runs without a window; the key path's own
    /// back-off reconnects once the new engine is up.
    pub(super) fn restart_engine(&self) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let Some(path) = self.sibling_program("fcitx5-control.exe") else {
            trace_event("restart_engine_no_path");
            return;
        };
        match Command::new(&path)
            .arg("--restart-engine")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(_) => trace_event("restart_engine_requested"),
            Err(error) => trace_format!("restart_engine_failed error={error}"),
        }
    }
}
