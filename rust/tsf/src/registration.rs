#![deny(unsafe_op_in_unsafe_fn)]

//! COM server and TSF profile registration.

use super::*;

pub(super) fn set_string_value(path: &[u16], name: PCWSTR, value: &[u16]) -> HRESULT {
    let mut key = HKEY::default();
    // SAFETY: All PCWSTR values are NUL-terminated for the duration of the call;
    // phkresult points to a local HKEY that is closed before returning.
    let create = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            None,
            None,
            REG_OPEN_CREATE_OPTIONS(0),
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if create.0 != 0 {
        return hresult_from_win32(create);
    }
    let value_z = wide_z(value);
    // SAFETY: key is returned by RegCreateKeyExW; name and data point to valid
    // memory for the duration of the call.
    let set = unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(utf16_bytes(&value_z))) };
    // SAFETY: key is a registry handle returned by RegCreateKeyExW.
    let _ = unsafe { RegCloseKey(key) };
    hresult_from_win32(set)
}

/// The DLL that hosts load. ARM64 Windows keeps one registration for native
/// and emulated x64 apps, so tsf\arm64 holds a DLL per architecture and
/// fcitx5-tsf.dll, which forwards each process to its own.
pub(super) fn registered_server_path(module_path: Vec<u16>) -> Vec<u16> {
    let Some(module) = module_path_buf(&module_path) else {
        return module_path;
    };
    match module.parent() {
        Some(directory)
            if directory
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("arm64")) =>
        {
            directory
                .join("fcitx5-tsf.dll")
                .to_string_lossy()
                .encode_utf16()
                .collect()
        }
        _ => module_path,
    }
}

pub(super) fn register_com_server() -> HRESULT {
    let module_path = match current_module_path() {
        Ok(path) => registered_server_path(path),
        Err(error) => return error.code(),
    };
    let class_path = wide_from_str(&format!(
        "Software\\Classes\\CLSID\\{}",
        guid_string(&FCITX5_TEXT_SERVICE_CLSID)
    ));
    let result = set_string_value(&class_path, PCWSTR::null(), FCITX5_SERVICE_DESCRIPTION_W);
    if result.is_err() {
        return result;
    }
    let server_path = wide_from_str(&format!(
        "Software\\Classes\\CLSID\\{}\\InprocServer32",
        guid_string(&FCITX5_TEXT_SERVICE_CLSID)
    ));
    let result = set_string_value(&server_path, PCWSTR::null(), &module_path);
    if result.is_err() {
        return result;
    }
    set_string_value(
        &server_path,
        w!("ThreadingModel"),
        &[
            b'A' as u16,
            b'p' as u16,
            b'a' as u16,
            b'r' as u16,
            b't' as u16,
            b'm' as u16,
            b'e' as u16,
            b'n' as u16,
            b't' as u16,
        ],
    )
}

pub(super) fn unregister_com_server() -> HRESULT {
    let class_path = wide_from_str(&format!(
        "Software\\Classes\\CLSID\\{}",
        guid_string(&FCITX5_TEXT_SERVICE_CLSID)
    ));
    // SAFETY: class_path is NUL-terminated and points to process-local memory.
    let result = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(class_path.as_ptr())) };
    if result.0 == 0 || result.0 == 2 {
        S_OK
    } else {
        hresult_from_win32(result)
    }
}

pub(super) fn unregister_profile_if_present(
    profiles: &ITfInputProcessorProfileMgr,
    language: u16,
    profile: &GUID,
) -> HRESULT {
    // SAFETY: profiles is a live COM interface and GUID pointers refer to
    // immutable process-local constants.
    match unsafe { profiles.UnregisterProfile(&FCITX5_TEXT_SERVICE_CLSID, language, profile, 0) } {
        Ok(()) => S_OK,
        Err(_) => S_OK,
    }
}

pub(super) fn register_profiles() -> Result<()> {
    let module_path = current_module_path()?;
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF profile manager interface.
    let profiles: ITfInputProcessorProfileMgr =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    for (language, profile) in [
        (LANG_EN_US, &FCITX5_OBSOLETE_EN_US_PROFILE_GUID),
        (LANG_ZH_CN, &FCITX5_OBSOLETE_RIME_PROFILE_GUID),
        (LANG_JA_JP, &FCITX5_OBSOLETE_JA_PROFILE_GUID),
    ] {
        let result = unregister_profile_if_present(&profiles, language, profile);
        if result.is_err() {
            return Err(result.into());
        }
    }
    // SAFETY: All slices are valid UTF-16 buffers for the call; HKL(0) matches
    // the former C++ registration's no-substitute keyboard layout behavior.
    unsafe {
        profiles.RegisterProfile(
            &FCITX5_TEXT_SERVICE_CLSID,
            LANG_ZH_CN,
            &FCITX5_LANGUAGE_PROFILE_GUID,
            FCITX5_PROFILE_DISPLAY_NAME_W,
            &module_path,
            0,
            HKL(std::ptr::null_mut()),
            0,
            true,
            0,
        )?;
    }
    // Windows Settings shows the profile's MUI display name, falling back to
    // the plain description above. The string table in tsf.rc holds the
    // English and Simplified Chinese names, so the language list follows the
    // user's display language. Older hosts without this interface keep the
    // plain description, so a failure here does not fail registration.
    if let Ok(profiles_ex) = profiles.cast::<ITfInputProcessorProfilesEx>() {
        // SAFETY: The interface is live, GUID pointers refer to immutable
        // constants and module_path is a valid UTF-16 buffer for the call.
        let _ = unsafe {
            profiles_ex.SetLanguageProfileDisplayName(
                &FCITX5_TEXT_SERVICE_CLSID,
                LANG_ZH_CN,
                &FCITX5_LANGUAGE_PROFILE_GUID,
                &module_path,
                IDS_FCITX5_PROFILE_DISPLAY_NAME,
            )
        };
    }
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF category manager interface.
    let categories: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
    for category in TEXT_SERVICE_CATEGORIES {
        // SAFETY: GUID pointers refer to immutable constants.
        unsafe {
            categories.RegisterCategory(
                &FCITX5_TEXT_SERVICE_CLSID,
                category,
                &FCITX5_TEXT_SERVICE_CLSID,
            )?;
        }
    }
    Ok(())
}

/// Keyboard TIP, plus the capabilities Windows checks before offering the
/// text service in packaged (immersive) apps, the system tray and other
/// UI-less hosts.
pub(super) const TEXT_SERVICE_CATEGORIES: [&GUID; 4] = [
    &GUID_TFCAT_TIP_KEYBOARD,
    &GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
    &GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
    &GUID_TFCAT_TIPCAP_UIELEMENTENABLED,
];

pub(super) fn unregister_profiles() -> HRESULT {
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF category manager interface.
    if let Ok(categories) = unsafe {
        CoCreateInstance::<_, ITfCategoryMgr>(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)
    } {
        for category in TEXT_SERVICE_CATEGORIES {
            // SAFETY: GUID pointers refer to immutable constants. Best-effort
            // cleanup should continue even if a category is already absent.
            let _ = unsafe {
                categories.UnregisterCategory(
                    &FCITX5_TEXT_SERVICE_CLSID,
                    category,
                    &FCITX5_TEXT_SERVICE_CLSID,
                )
            };
        }
    }
    // SAFETY: CoCreateInstance is called after COM initialization and requested
    // for the system TSF profile manager interface.
    let profiles = match unsafe {
        CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        )
    } {
        Ok(profiles) => profiles,
        Err(error) => return error.code(),
    };
    let mut result = S_OK;
    for (language, profile) in [
        (LANG_ZH_CN, &FCITX5_LANGUAGE_PROFILE_GUID),
        (LANG_EN_US, &FCITX5_OBSOLETE_EN_US_PROFILE_GUID),
        (LANG_ZH_CN, &FCITX5_OBSOLETE_RIME_PROFILE_GUID),
        (LANG_JA_JP, &FCITX5_OBSOLETE_JA_PROFILE_GUID),
    ] {
        let profile_result = unregister_profile_if_present(&profiles, language, profile);
        if profile_result.is_err() && result.is_ok() {
            result = profile_result;
        }
    }
    result
}

pub(super) fn with_com_initialized(operation: impl FnOnce() -> HRESULT) -> HRESULT {
    // SAFETY: Initializes COM for the current thread; paired with CoUninitialize
    // only when this call initialized it.
    let initialize = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninitialize = initialize.is_ok();
    if initialize.is_err() && initialize != RPC_E_CHANGED_MODE_HRESULT {
        return initialize;
    }
    let result = operation();
    if should_uninitialize {
        // SAFETY: This thread was initialized by the successful CoInitializeEx
        // call above.
        unsafe { CoUninitialize() };
    }
    result
}

pub(super) fn current_user_profile_status_impl() -> HRESULT {
    with_com_initialized(|| {
        // SAFETY: CoCreateInstance is called after COM initialization and
        // requests the system TSF profile manager interface.
        let profiles = match unsafe {
            CoCreateInstance::<_, ITfInputProcessorProfiles>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            )
        } {
            Ok(profiles) => profiles,
            Err(error) => return error.code(),
        };
        // SAFETY: The interface is live and the identity pointers refer to
        // immutable process-local constants. This call only reads the current
        // user's enabled state; it does not change profile or language-list
        // state.
        match unsafe {
            profiles.IsEnabledLanguageProfile(
                &FCITX5_TEXT_SERVICE_CLSID,
                LANG_ZH_CN,
                &FCITX5_LANGUAGE_PROFILE_GUID,
            )
        } {
            Ok(enabled) if enabled.as_bool() => S_OK,
            Ok(_) => S_FALSE,
            Err(error) => error.code(),
        }
    })
}

pub(super) fn register_text_service_impl() -> HRESULT {
    with_com_initialized(|| {
        let result = register_com_server();
        if result.is_err() {
            return result;
        }
        match register_profiles() {
            Ok(()) => S_OK,
            Err(error) => {
                let _ = unregister_profiles();
                let _ = unregister_com_server();
                error.code()
            }
        }
    })
}

pub(super) fn unregister_text_service_impl() -> HRESULT {
    with_com_initialized(|| {
        let profile_result = unregister_profiles();
        let com_result = unregister_com_server();
        if profile_result.is_err() {
            profile_result
        } else {
            com_result
        }
    })
}
