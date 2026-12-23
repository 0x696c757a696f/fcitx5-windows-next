#![deny(unsafe_op_in_unsafe_fn)]

//! The DLL entry points.

use super::*;

pub(super) fn dll_can_unload_now_impl() -> HRESULT {
    if module_reference_count() == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

pub(super) fn module_add_ref() {
    MODULE_REFERENCES.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn module_release() {
    MODULE_REFERENCES.fetch_sub(1, Ordering::Release);
}

pub(super) fn module_reference_count() -> i32 {
    MODULE_REFERENCES.load(Ordering::Acquire)
}

// SAFETY: COM calls this only with ABI pointers governed by the checks below:
// `object` must be writable when non-null, and non-null GUID pointers must name
// initialized GUID values for the duration of this call.
pub(super) unsafe fn dll_get_class_object_impl(
    class_id: *const GUID,
    interface_id: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if object.is_null() {
        return E_POINTER;
    }
    // SAFETY: The non-null `object` out pointer is caller-owned writable storage
    // for one interface pointer; clearing it establishes the COM failure value.
    unsafe {
        *object = null_mut();
    }
    if class_id.is_null() {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    // SAFETY: The non-null `class_id` ABI pointer names an initialized GUID that
    // remains valid for this synchronous COM call.
    let requested_class = unsafe { *class_id };
    if requested_class != FCITX5_TEXT_SERVICE_CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let requested_interface = if interface_id.is_null() {
        IUnknown::IID
    } else {
        // SAFETY: The non-null `interface_id` ABI pointer names an initialized
        // GUID that remains valid for this synchronous COM call.
        unsafe { *interface_id }
    };
    let factory = ComObject::new(Fcitx5TsfClassFactory::new());
    write_interface_for_iid::<Fcitx5TsfClassFactory>(
        &factory,
        &requested_interface,
        object,
        &[IUnknown::IID, IClassFactory::IID],
        |factory| factory.to_interface::<IClassFactory>().into_raw(),
    )
}

pub(super) fn create_tsf_service_instance(
    outer: Ref<IUnknown>,
    interface_id: *const GUID,
    object: *mut *mut c_void,
) -> Result<()> {
    if !outer.is_null() {
        return Err(CLASS_E_NOAGGREGATION.into());
    }
    if object.is_null() || interface_id.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: `object` is a non-null caller-owned writable out pointer for one
    // interface pointer; clearing it establishes the COM failure value.
    unsafe {
        *object = null_mut();
    }
    // SAFETY: The non-null `interface_id` ABI pointer names an initialized GUID
    // that remains valid for this synchronous COM call.
    let requested_interface = unsafe { *interface_id };
    let service = ComObject::new(Fcitx5TsfService::new());
    let result = write_interface_for_iid::<Fcitx5TsfService>(
        &service,
        &requested_interface,
        object,
        &[
            IUnknown::IID,
            ITfTextInputProcessor::IID,
            ITfTextInputProcessorEx::IID,
            ITfThreadMgrEventSink::IID,
            ITfThreadFocusSink::IID,
            ITfKeyEventSink::IID,
        ],
        |service| {
            if requested_interface == ITfThreadMgrEventSink::IID {
                service.to_interface::<ITfThreadMgrEventSink>().into_raw()
            } else if requested_interface == ITfThreadFocusSink::IID {
                service.to_interface::<ITfThreadFocusSink>().into_raw()
            } else if requested_interface == ITfKeyEventSink::IID {
                service.to_interface::<ITfKeyEventSink>().into_raw()
            } else {
                service.to_interface::<ITfTextInputProcessorEx>().into_raw()
            }
        },
    );
    if result.is_ok() {
        Ok(())
    } else {
        Err(result.into())
    }
}

pub(super) fn write_interface_for_iid<T>(
    object_impl: &ComObject<T>,
    requested_interface: &GUID,
    output: *mut *mut c_void,
    supported_interfaces: &[GUID],
    raw_interface: impl FnOnce(&ComObject<T>) -> *mut c_void,
) -> HRESULT
where
    T: windows_core::ComObjectInner,
{
    if !supported_interfaces
        .iter()
        .any(|supported| supported == requested_interface)
    {
        return E_NOINTERFACE;
    }
    // SAFETY: Callers validate `output` is non-null writable storage; the raw
    // interface pointer transfers its COM reference to that output slot.
    unsafe {
        *output = raw_interface(object_impl);
    }
    S_OK
}

#[no_mangle]
/// # Safety
///
/// Exported for the Windows COM loader. It does not dereference caller-owned
/// pointers and must never unwind across the DLL boundary.
// SAFETY: This loader export accepts no raw pointers; its sole ABI invariant is
// that no Rust panic may cross the Windows system-call boundary.
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    trace_event("dll_can_unload_now_enter");
    panic_to_hresult(dll_can_unload_now_impl)
}

#[no_mangle]
/// # Safety
///
/// `class_id`, `interface_id`, and `object` are raw COM ABI pointers supplied
/// by the host. This only writes a null object pointer after validating that
/// `object` is non-null, returns `HRESULT` on every failure, and must never
/// unwind across the DLL boundary.
// SAFETY: The COM loader owns the raw GUID and out-pointer arguments and keeps
// valid non-null pointers alive for this synchronous call.
pub unsafe extern "system" fn DllGetClassObject(
    class_id: *const GUID,
    interface_id: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    trace_event("dll_get_class_object_enter");
    // SAFETY: The COM loader supplied these ABI pointers under DllGetClassObject's
    // documented contract; the helper validates nullable and writable cases.
    panic_to_hresult(|| unsafe { dll_get_class_object_impl(class_id, interface_id, object) })
}

#[no_mangle]
/// # Safety
///
/// Exported for the elevated register helper. Registration is contained behind
/// COM initialization and all failures are returned as `HRESULT`; this function
/// must never unwind across the DLL boundary.
// SAFETY: This export accepts no raw pointers; registration must contain all
// failures and panics within the Windows system-call boundary.
pub unsafe extern "system" fn DllRegisterServer() -> HRESULT {
    trace_event("dll_register_server_enter");
    panic_to_hresult(register_text_service_impl)
}

#[no_mangle]
/// # Safety
///
/// Exported for the elevated register helper. Unregistration is best-effort and
/// returns `HRESULT`; this function must never unwind across the DLL boundary.
// SAFETY: This export accepts no raw pointers; unregistration must contain all
// failures and panics within the Windows system-call boundary.
pub unsafe extern "system" fn DllUnregisterServer() -> HRESULT {
    trace_event("dll_unregister_server_enter");
    panic_to_hresult(unregister_text_service_impl)
}

#[no_mangle]
/// # Safety
///
/// Exported for the non-elevated register helper. This export accepts no raw
/// pointers, only reads the current user's TSF profile state, and must never
/// unwind across the DLL boundary.
// SAFETY: This export accepts no raw pointers; the read-only query contains
// failures and panics within the Windows system-call boundary.
pub unsafe extern "system" fn Fcitx5TsfCurrentUserProfileStatus() -> HRESULT {
    trace_event("current_user_profile_status_enter");
    panic_to_hresult(current_user_profile_status_impl)
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfBehaviorReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = BEHAVIOR_REPORT.get_or_init(tsf_behavior_differential_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfProfileIdentityReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = PROFILE_IDENTITY_REPORT.get_or_init(tsf_profile_identity_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfIpcBoundaryReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = IPC_BOUNDARY_REPORT.get_or_init(tsf_ipc_boundary_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfCompositionTranscriptReport(
    length: *mut usize,
) -> *const u8 {
    match catch_unwind(|| {
        let report = COMPOSITION_TRANSCRIPT_REPORT.get_or_init(tsf_composition_transcript_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// `length` is optional. When non-null it must point to writable process-local
/// memory. The returned pointer is owned by this module and remains valid until
/// the DLL is unloaded.
// SAFETY: A non-null `length` must be writable for one `usize` until return;
// the returned bytes are module-owned and not mutable through this API.
pub unsafe extern "system" fn Fcitx5TsfDifferentialSummaryReport(length: *mut usize) -> *const u8 {
    match catch_unwind(|| {
        let report = DIFFERENTIAL_SUMMARY_REPORT.get_or_init(tsf_differential_summary_report);
        if !length.is_null() {
            // SAFETY: The caller supplied a non-null writable `usize` out pointer
            // that remains valid for this synchronous export call.
            unsafe {
                *length = report.len();
            }
        }
        report.as_ptr()
    }) {
        Ok(pointer) => pointer,
        Err(_) => {
            if !length.is_null() {
                // SAFETY: The caller supplied a non-null writable `usize` out
                // pointer that remains valid while this failure result is stored.
                unsafe {
                    *length = 0;
                }
            }
            std::ptr::null()
        }
    }
}

#[no_mangle]
/// # Safety
///
/// Test-only export used by the artifact smoke to prove that a forced
/// internal panic is converted to `HRESULT` across the DLL ABI.
// SAFETY: This test export accepts no raw pointers; the forced panic remains
// inside `panic_to_hresult` and cannot cross the Windows system-call boundary.
pub unsafe extern "system" fn Fcitx5TsfForcedFailureForTest() -> HRESULT {
    panic_to_hresult(|| panic!("forced Rust TSF ABI panic regression"))
}
