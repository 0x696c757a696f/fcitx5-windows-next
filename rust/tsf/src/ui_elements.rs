#![deny(unsafe_op_in_unsafe_fn)]

//! The composition sink and the candidate list for hosts that draw their own.

use super::*;

// while TSF can still call into them.
pub(super) fn composition_identity(composition: &ITfComposition) -> usize {
    composition
        .cast::<IUnknown>()
        .map(|unknown| unknown.as_raw() as usize)
        .unwrap_or_default()
}

#[implement(ITfCompositionSink)]
pub(super) struct Fcitx5CompositionSink {
    // The raw pointer of the composition the host ended last, 0 for none.
    // The service picks it up before it next touches its composition.
    pub(super) terminated: Rc<Cell<usize>>,
}

impl Fcitx5CompositionSink {
    pub(super) fn new(terminated: Rc<Cell<usize>>) -> Self {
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

/// Where a host's choice in its own candidate list goes: the service's
/// message window. The host may call from inside a TSF callback, so the choice
/// is acted on after that callback has returned.
#[derive(Clone, Copy)]
pub(super) struct CandidateChoiceTarget {
    pub(super) window: *mut c_void,
    pub(super) serial: isize,
}

impl CandidateChoiceTarget {
    pub(super) fn post(self, message: u32, index: u32) -> Result<()> {
        if self.window.is_null() {
            return Err(E_UNEXPECTED.into());
        }
        // SAFETY: Windows validates the window handle; posting to one that is
        // gone fails without touching memory.
        if unsafe { PostMessageW(self.window, message, index as usize, self.serial) } == 0 {
            return Err(E_UNEXPECTED.into());
        }
        Ok(())
    }
}

/// The page of candidates on display, for hosts that draw it themselves (many
/// full-screen games) and let the user pick from it.
#[implement(
    ITfUIElement,
    ITfCandidateListUIElement,
    ITfCandidateListUIElementBehavior
)]
pub(super) struct Fcitx5CandidateListUiElement {
    pub(super) shown: RefCell<BOOL>,
    pub(super) candidates: Vec<CandidateUiRecord>,
    pub(super) selection: Cell<u32>,
    pub(super) document: Option<ITfDocumentMgr>,
    pub(super) target: CandidateChoiceTarget,
}

impl Fcitx5CandidateListUiElement {
    pub(super) fn new(
        candidates: Vec<CandidateUiRecord>,
        selection: u32,
        document: Option<ITfDocumentMgr>,
        target: CandidateChoiceTarget,
    ) -> Self {
        module_add_ref();
        Self {
            shown: RefCell::new(BOOL(0)),
            candidates,
            selection: Cell::new(selection),
            document,
            target,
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
        // Each answer of the engine is a new element, so all of it is new:
        // document, count, selection, strings, page index and current page.
        Ok(0x3F)
    }

    fn GetDocumentMgr(&self) -> Result<ITfDocumentMgr> {
        self.document.clone().ok_or_else(|| E_NOTIMPL.into())
    }

    fn GetCount(&self) -> Result<u32> {
        Ok(self.candidates.len() as u32)
    }

    fn GetSelection(&self) -> Result<u32> {
        Ok(self.selection.get())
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
            // `size` elements by COM contract; the element holds one
            // page, which starts at its first candidate.
            unsafe { page_index.write(0) };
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

impl ITfCandidateListUIElementBehavior_Impl for Fcitx5CandidateListUiElement_Impl {
    fn SetSelection(&self, index: u32) -> Result<()> {
        if index as usize >= self.candidates.len() {
            return Err(E_INVALIDARG.into());
        }
        self.selection.set(index);
        Ok(())
    }

    fn Finalize(&self) -> Result<()> {
        let index = self.selection.get();
        if index as usize >= self.candidates.len() {
            return Err(E_UNEXPECTED.into());
        }
        self.target.post(CANDIDATE_FINALIZE_MESSAGE, index)
    }

    fn Abort(&self) -> Result<()> {
        self.target.post(CANDIDATE_ABORT_MESSAGE, 0)
    }
}
