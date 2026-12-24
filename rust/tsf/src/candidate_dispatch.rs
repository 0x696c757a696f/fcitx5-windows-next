#![deny(unsafe_op_in_unsafe_fn)]

//! The hidden window and the watch thread that bring candidate clicks to the TSF thread.

use super::*;

#[repr(C)]
pub(super) struct CandidateDispatchWndClass {
    pub(super) style: u32,
    pub(super) window_proc: Option<CandidateDispatchWndProc>,
    pub(super) class_extra: i32,
    pub(super) window_extra: i32,
    pub(super) instance: *mut c_void,
    pub(super) icon: *mut c_void,
    pub(super) cursor: *mut c_void,
    pub(super) background: *mut c_void,
    pub(super) menu_name: *const u16,
    pub(super) class_name: *const u16,
}

#[repr(C)]
pub(super) struct CandidateDispatchCreateStruct {
    pub(super) create_params: *mut c_void,
    pub(super) instance: *mut c_void,
    pub(super) menu: *mut c_void,
    pub(super) parent: *mut c_void,
    pub(super) height: i32,
    pub(super) width: i32,
    pub(super) y: i32,
    pub(super) x: i32,
    pub(super) style: i32,
    pub(super) name: *const u16,
    pub(super) class: *const u16,
    pub(super) extended_style: u32,
}

pub(super) type CandidateDispatchWndProc =
    unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize;

#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn CreateWindowExW(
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
    pub(super) fn DefWindowProcW(
        window: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize;
    pub(super) fn DestroyWindow(window: *mut c_void) -> i32;
    #[cfg(target_pointer_width = "64")]
    pub(super) fn GetWindowLongPtrW(window: *mut c_void, index: i32) -> isize;
    pub(super) fn PostMessageW(
        window: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> i32;
    pub(super) fn RegisterClassW(class: *const CandidateDispatchWndClass) -> u16;
    pub(super) fn UnregisterClassW(class_name: *const u16, instance: *mut c_void) -> i32;
    #[cfg(target_pointer_width = "64")]
    pub(super) fn SetWindowLongPtrW(window: *mut c_void, index: i32, value: isize) -> isize;
}

#[cfg(target_pointer_width = "32")]
#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn GetWindowLongW(window: *mut c_void, index: i32) -> i32;
    pub(super) fn SetWindowLongW(window: *mut c_void, index: i32, value: i32) -> i32;
}

#[cfg(target_pointer_width = "64")]
pub(super) unsafe fn candidate_dispatch_user_data(window: *mut c_void) -> isize {
    // SAFETY: `window` is the live message-only HWND created by this module.
    unsafe { GetWindowLongPtrW(window, GWL_USERDATA) }
}

#[cfg(target_pointer_width = "32")]
pub(super) unsafe fn candidate_dispatch_user_data(window: *mut c_void) -> isize {
    // SAFETY: x86 uses the documented GetWindowLongW macro target.
    unsafe { GetWindowLongW(window, GWL_USERDATA) as isize }
}

#[cfg(target_pointer_width = "64")]
pub(super) unsafe fn set_candidate_dispatch_user_data(window: *mut c_void, value: isize) {
    // SAFETY: `window` is the live message-only HWND and `value` is pointer-sized.
    unsafe { SetWindowLongPtrW(window, GWL_USERDATA, value) };
}

#[cfg(target_pointer_width = "32")]
pub(super) unsafe fn set_candidate_dispatch_user_data(window: *mut c_void, value: isize) {
    // SAFETY: x86 pointer-sized values fit the documented Win32 storage slot.
    unsafe { SetWindowLongW(window, GWL_USERDATA, value as i32) };
}

pub(super) unsafe extern "system" fn candidate_dispatch_window_procedure(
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

    let task_timer = message == WM_TIMER && wparam == status_task::STATUS_TASK_TIMER;
    if task_timer
        || matches!(
            message,
            CANDIDATE_NOTIFICATION_MESSAGE | CANDIDATE_FINALIZE_MESSAGE | CANDIDATE_ABORT_MESSAGE
        )
    {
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
                let service = unsafe { &*service };
                match message {
                    WM_TIMER => service.poll_status_task(),
                    CANDIDATE_FINALIZE_MESSAGE => service.finalize_candidate(wparam, lparam),
                    CANDIDATE_ABORT_MESSAGE => service.abort_candidates(lparam),
                    _ => service.handle_candidate_notification(),
                }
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
pub(super) fn candidate_dispatch_instance() -> *mut c_void {
    current_module_handle().map_or(null_mut(), |module| module.0)
}

pub(super) fn create_candidate_dispatch_window(
    service: *const Fcitx5TsfService_Impl,
) -> *mut c_void {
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
pub(super) fn destroy_candidate_dispatch_window(window: *mut c_void) {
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
pub(super) fn start_candidate_notification_watch(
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
