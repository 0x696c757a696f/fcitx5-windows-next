#![deny(unsafe_op_in_unsafe_fn)]

//! Edit sessions that read the surrounding text and apply composition edits.

use super::*;

#[derive(Clone)]
pub(super) enum TextEditAction {
    ApplyEngineResult(EngineKeyResult),
    ClearComposition,
    /// Ends the composition and leaves its text in the document.
    CommitComposition,
}

#[derive(Clone, Debug, Default)]
pub(super) struct SurroundingSnapshot {
    pub(super) valid: bool,
    pub(super) text: String,
    pub(super) cursor: u32,
    pub(super) anchor: u32,
    pub(super) caret: protocol::CaretRect,
    pub(super) caret_source: &'static str,
}

#[implement(ITfEditSession)]
pub(super) struct Fcitx5ReadSurroundingSession {
    pub(super) context: ITfContext,
    pub(super) snapshot: Rc<RefCell<SurroundingSnapshot>>,
}

impl Fcitx5ReadSurroundingSession {
    pub(super) fn new(context: ITfContext, snapshot: Rc<RefCell<SurroundingSnapshot>>) -> Self {
        Self { context, snapshot }
    }

    pub(super) fn selection_range(&self, edit_cookie: u32) -> Result<ITfRange> {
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

    pub(super) fn rect_to_caret(rect: RECT, dpi: u32) -> Option<protocol::CaretRect> {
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

    pub(super) fn gui_thread_caret_rect(&self) -> Option<protocol::CaretRect> {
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

    pub(super) fn caret_rect(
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
pub(super) struct Fcitx5TextEditSession {
    pub(super) context: ITfContext,
    pub(super) action: TextEditAction,
    pub(super) composition_sink: ITfCompositionSink,
    pub(super) current_composition: Option<ITfComposition>,
    pub(super) resulting_composition: Rc<RefCell<Option<ITfComposition>>>,
    pub(super) applied: Rc<RefCell<bool>>,
}

impl Fcitx5TextEditSession {
    pub(super) fn new(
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

    pub(super) fn selection_range(&self, edit_cookie: u32) -> Result<ITfRange> {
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

    pub(super) fn set_range_text(range: &ITfRange, edit_cookie: u32, text: &str) -> Result<()> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: The ITfRange is valid during the edit session; utf16 points to
        // initialized memory for the duration of the call.
        unsafe { range.SetText(edit_cookie, 0, &utf16) }
    }

    /// Puts the caret after committed text. Most hosts move it there by
    /// themselves; WPF leaves it in front, so the next word would land
    /// before this one. A host that refuses keeps its own caret.
    pub(super) fn place_caret_after(&self, edit_cookie: u32, range: &ITfRange) {
        // SAFETY: The range is valid during this edit session; the clone is
        // released by the wrapper.
        let Ok(end) = (unsafe { range.Clone() }) else {
            return;
        };
        // SAFETY: Collapsing a live range needs no other state.
        if unsafe { end.Collapse(edit_cookie, TF_ANCHOR_END) }.is_err() {
            return;
        }
        let mut selection = [TF_SELECTION {
            range: std::mem::ManuallyDrop::new(Some(end)),
            style: TF_SELECTIONSTYLE {
                ase: TF_AE_NONE,
                fInterimChar: BOOL(0),
            },
        }];
        // SAFETY: The array lives through this synchronous call, and TSF keeps
        // its own reference to the range.
        if unsafe { self.context.SetSelection(edit_cookie, &selection) }.is_err() {
            trace_event("caret_after_commit_refused");
        }
        // SAFETY: The range slot was filled above and is taken exactly once.
        drop(unsafe { std::mem::ManuallyDrop::take(&mut selection[0].range) });
    }

    pub(super) fn start_or_get_composition(
        &self,
        edit_cookie: u32,
        range: &ITfRange,
    ) -> Result<ITfComposition> {
        if let Some(composition) = &self.current_composition {
            return Ok(composition.clone());
        }
        self.start_composition(edit_cookie, range)
    }

    pub(super) fn start_composition(
        &self,
        edit_cookie: u32,
        range: &ITfRange,
    ) -> Result<ITfComposition> {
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
                            self.place_caret_after(edit_cookie, &composition_range);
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
                            self.place_caret_after(edit_cookie, &selection_range);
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
                        // SAFETY: The composition belongs to this active edit session.
                        let composition_range = unsafe { composition.GetRange()? };
                        self.place_caret_after(edit_cookie, &composition_range);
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
