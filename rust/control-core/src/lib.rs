#![deny(unsafe_op_in_unsafe_fn)]
// 084: per-site SAFETY documentation is enforced by clippy; keep it green.
#![warn(clippy::undocumented_unsafe_blocks)]
use std::ffi::{c_void, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::ptr::null_mut;

type Dword = u32;
type Lstatus = i32;
type Hkey = *mut c_void;

const ERROR_SUCCESS: Lstatus = 0;
const ERROR_FILE_NOT_FOUND: Lstatus = 2;
const KEY_QUERY_VALUE: Dword = 0x0001;
const KEY_SET_VALUE: Dword = 0x0002;
const REG_SZ: Dword = 1;
const HKEY_CURRENT_USER: Hkey = 0x8000_0001_usize as Hkey;
const RUN_KEY: &[u16] = &[
    b'S' as u16,
    b'o' as u16,
    b'f' as u16,
    b't' as u16,
    b'w' as u16,
    b'a' as u16,
    b'r' as u16,
    b'e' as u16,
    b'\\' as u16,
    b'M' as u16,
    b'i' as u16,
    b'c' as u16,
    b'r' as u16,
    b'o' as u16,
    b's' as u16,
    b'o' as u16,
    b'f' as u16,
    b't' as u16,
    b'\\' as u16,
    b'W' as u16,
    b'i' as u16,
    b'n' as u16,
    b'd' as u16,
    b'o' as u16,
    b'w' as u16,
    b's' as u16,
    b'\\' as u16,
    b'C' as u16,
    b'u' as u16,
    b'r' as u16,
    b'r' as u16,
    b'e' as u16,
    b'n' as u16,
    b't' as u16,
    b'V' as u16,
    b'e' as u16,
    b'r' as u16,
    b's' as u16,
    b'i' as u16,
    b'o' as u16,
    b'n' as u16,
    b'\\' as u16,
    b'R' as u16,
    b'u' as u16,
    b'n' as u16,
    0,
];
const CONTROL_SCHEMA_JSON: &str = concat!(
    r#"{"format_version":1,"commands":["#,
    r#""status","diagnostics_plan","restart_engine","shutdown","validate_config","apply_config","#,
    r#""reset_config","get_startup","set_startup","#,
    r#""get_input_methods","set_input_method","#,
    r#""themes_list","themes_detail","themes_export","themes_export_to","themes_import","#,
    r#""themes_duplicate","themes_delete","addons_list","packages_list","packages_detail","#,
    r#""packages_refresh","packages_install","packages_update","packages_state","#,
    r#""packages_remove","packages_repair","get_tsf_guard","reset_tsf_guard"],"#,
    r#""sensitive_input":false,"package_network_owner":"fcitx5-downloader.exe"}"#
);
const CONTROL_USAGE_TEXT: &str = concat!(
    "Usage: fcitx5-control [--data-root PATH] ",
    "--status|--diagnostics-plan|--restart-engine|--validate-config FILE|--apply-config FILE|",
    "--reset-config|--get-startup|--set-startup enabled|disabled|",
    "--get-input-methods|--set-input-method ID|--shutdown|--retire-generations|",
    "--themes-list|--themes-detail ID|",
    "--themes-import FILE|--themes-check FILE|--themes-convert FILE|",
    "--addons-list|",
    "--packages-list|--packages-detail ID|--packages-refresh [HTTPS_BASE]|",
    "--packages-install ID|--packages-update ID|",
    "--packages-state ID enabled|disabled|--packages-remove ID|",
    "--packages-repair|--app-update-status|--app-update-check|--app-update-install|",
    "--app-update-auto [--at-start]|--app-update-set automatic|prereleases on|off|",
    "--get-tsf-guard|--reset-tsf-guard|--schema|--version\n"
);
const CONTROL_FILE_READ_INVALID_FILE: i32 = 1;
const CONTROL_FILE_READ_IO_ERROR: i32 = 2;
const LANG_CHINESE: u16 = 0x04;
const LANG_JAPANESE: u16 = 0x11;
const LANG_KOREAN: u16 = 0x12;
const LANG_THAI: u16 = 0x1e;
const LANG_VIETNAMESE: u16 = 0x2a;
const LANG_SINHALA: u16 = 0x5b;
const SUBLANG_CHINESE_TRADITIONAL: u16 = 0x01;
const SUBLANG_CHINESE_SIMPLIFIED: u16 = 0x02;
const SUBLANG_CHINESE_HONG_KONG: u16 = 0x03;
const SUBLANG_CHINESE_SINGAPORE: u16 = 0x04;
const SUBLANG_CHINESE_MACAO: u16 = 0x05;

const fn ascii_wide<const N: usize>(value: &[u8; N]) -> [u16; N] {
    let mut result = [0; N];
    let mut index = 0;
    while index < N {
        result[index] = value[index] as u16;
        index += 1;
    }
    result
}

const CONFIG_LOCALE_EN_US_FILE: &[u16] = &ascii_wide(b"en-US.json");
const CONFIG_LOCALE_ZH_CN_FILE: &[u16] = &ascii_wide(b"zh-CN.json");
const CONFIG_LOCALE_ZH_TW_FILE: &[u16] = &ascii_wide(b"zh-TW.json");
const CONFIG_LOCALE_JA_JP_FILE: &[u16] = &ascii_wide(b"ja-JP.json");
const CONFIG_LOCALE_KO_KR_FILE: &[u16] = &ascii_wide(b"ko-KR.json");
const CONFIG_LOCALE_VI_VN_FILE: &[u16] = &ascii_wide(b"vi-VN.json");
const CONFIG_LOCALE_TH_TH_FILE: &[u16] = &ascii_wide(b"th-TH.json");
const CONFIG_LOCALE_SI_LK_FILE: &[u16] = &ascii_wide(b"si-LK.json");
const CONFIG_LOCALE_FILES: &[(&str, &[u16])] = &[
    (
        fcitx5_config_core::UI_LANGUAGE_EN_US,
        CONFIG_LOCALE_EN_US_FILE,
    ),
    (
        fcitx5_config_core::UI_LANGUAGE_ZH_CN,
        CONFIG_LOCALE_ZH_CN_FILE,
    ),
    (
        fcitx5_config_core::UI_LANGUAGE_ZH_TW,
        CONFIG_LOCALE_ZH_TW_FILE,
    ),
    (
        fcitx5_config_core::UI_LANGUAGE_JA_JP,
        CONFIG_LOCALE_JA_JP_FILE,
    ),
    (
        fcitx5_config_core::UI_LANGUAGE_KO_KR,
        CONFIG_LOCALE_KO_KR_FILE,
    ),
    (
        fcitx5_config_core::UI_LANGUAGE_VI_VN,
        CONFIG_LOCALE_VI_VN_FILE,
    ),
    (
        fcitx5_config_core::UI_LANGUAGE_TH_TH,
        CONFIG_LOCALE_TH_TH_FILE,
    ),
    (
        fcitx5_config_core::UI_LANGUAGE_SI_LK,
        CONFIG_LOCALE_SI_LK_FILE,
    ),
];
const CONTROL_THEME_OPERATION_INVALID: i32 = 1;
const CONTROL_THEME_OPERATION_NOT_FOUND: i32 = 2;
const CONTROL_THEME_OPERATION_IO_ERROR: i32 = 3;
const CONTROL_THEME_OPERATION_READ_ONLY: i32 = 4;
const CONTROL_THEME_OPERATION_UNSAFE_IMPORT: i32 = 5;
const CONTROL_THEME_OPERATION_ALREADY_EXISTS: i32 = 6;

pub fn control_schema_json() -> &'static str {
    CONTROL_SCHEMA_JSON
}

pub fn control_usage_text() -> &'static str {
    CONTROL_USAGE_TEXT
}

/// Resolves the installation root for the current Control executable.
///
/// # Errors
///
/// Returns an error when the current executable path cannot be resolved.
pub fn control_install_root() -> Result<PathBuf, &'static str> {
    let executable = std::env::current_exe().map_err(|_| "unable to resolve installation root")?;
    // A copy under `runtime\<generation>\bin` belongs to the installation two
    // levels further up: `security`, `current.json` and the package data live
    // only there, not in the generation.
    if let Some(root) =
        fcitx5_windows_common_core::engine_client::installation_root_for_module(&executable)
    {
        return Ok(root);
    }
    let directory = executable
        .parent()
        .ok_or("unable to resolve installation root")?;
    Ok(if directory.file_name().is_some_and(|name| name == "bin") {
        directory
            .parent()
            .ok_or("unable to resolve installation root")?
            .to_owned()
    } else {
        directory.to_owned()
    })
}

/// Returns whether `id` is a valid Control input-method identifier.
#[must_use]
pub fn control_input_method_id_valid(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, b'-' | b'_')
        })
}

/// Returns the release repository base URL selected for this Control binary.
#[must_use]
pub fn control_repository_default_base_url() -> String {
    String::from_utf16(&repository_default_base_url(b"").expect("static URL is valid UTF-16"))
        .expect("static URL is valid UTF-16")
}

/// Appends one fixed repository metadata file name to a repository base URL.
///
/// # Errors
///
/// Returns an error when either argument cannot form a safe metadata URL.
pub fn control_repository_metadata_url(
    base_url: &str,
    metadata_name: &str,
) -> Result<String, &'static str> {
    let base_url = base_url.encode_utf16().collect::<Vec<_>>();
    let url = repository_metadata_url(&base_url, metadata_name.as_bytes())
        .ok_or("repository metadata URL is invalid")?;
    String::from_utf16(&url).map_err(|_| "repository metadata URL is invalid")
}

pub fn control_startup_json(enabled: bool) -> String {
    String::from_utf8(startup_json(enabled)).expect("startup JSON is static UTF-8")
}

pub fn control_startup_query() -> Result<bool, &'static str> {
    let executable_directory = std::env::current_exe()
        .map_err(|_| "unable to resolve executable path")?
        .parent()
        .map(PathBuf::from)
        .ok_or("unable to resolve executable directory")?;
    query_startup(
        executable_directory.into_os_string(),
        OsString::from(release_registry_value()),
    )
    .map_err(|()| "unable to query startup")
}

pub fn control_startup_set(enabled: bool) -> Result<(), &'static str> {
    let executable_directory = std::env::current_exe()
        .map_err(|_| "unable to resolve executable path")?
        .parent()
        .map(PathBuf::from)
        .ok_or("unable to resolve executable directory")?;
    set_startup(
        executable_directory.into_os_string(),
        OsString::from(release_registry_value()),
        enabled,
    )
    .map_err(|()| "unable to set startup")
}

fn release_registry_value_for_channel(channel: &str) -> &'static str {
    match channel {
        "beta" => "Fcitx5-Beta",
        "nightly" => "Fcitx5-Nightly",
        _ => "Fcitx5-Stable",
    }
}

pub fn control_release_registry_value() -> &'static str {
    release_registry_value_for_channel(
        option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or("stable"),
    )
}

fn release_registry_value() -> &'static str {
    control_release_registry_value()
}

pub fn control_tsf_guard_json(data_root: &std::path::Path) -> Result<String, &'static str> {
    let (disabled, reason) = tsf_guard_state(data_root)?;
    let marker = data_root
        .join("recovery")
        .join("tsf-activation-disabled.v1");
    let marker = marker.to_string_lossy().into_owned();
    let status = Fcitx5ControlTsfGuard {
        disabled: u8::from(disabled),
        reason: Fcitx5ControlUtf8::new(&reason),
        marker_path: Fcitx5ControlUtf8::new(marker.as_bytes()),
    };
    String::from_utf8(tsf_guard_json(&status).ok_or("unable to format TSF guard")?)
        .map_err(|_| "unable to format TSF guard")
}

fn tsf_guard_state(data_root: &std::path::Path) -> Result<(bool, String), &'static str> {
    let marker = data_root
        .join("recovery")
        .join("tsf-activation-disabled.v1");
    if !marker.is_file() {
        return Ok((false, String::new()));
    }
    let bytes = std::fs::read(marker).map_err(|_| "unable to read TSF activation guard")?;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let reason = text
        .split_once("reason=")
        .and_then(|(_, value)| value.lines().next())
        .unwrap_or_default()
        .to_owned();
    Ok((true, reason))
}

pub fn control_tsf_guard_reset(data_root: &std::path::Path) -> Result<(), &'static str> {
    let recovery = data_root.join("recovery");
    let marker = recovery.join("tsf-activation-disabled.v1");
    if let Err(error) = std::fs::remove_file(marker) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err("unable to clear TSF activation guard");
        }
    }
    if let Ok(entries) = std::fs::read_dir(recovery) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if name.starts_with("tsf-activation-attempt.") && name.ends_with(".v1") {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    Ok(())
}

pub fn control_diagnostics_plan_for_path(
    data_root: &std::path::Path,
    config_valid: bool,
    live: Option<&ControlLiveStatus>,
) -> Option<String> {
    let (tsf_guard_disabled, tsf_guard_reason) = tsf_guard_state(data_root).ok()?;
    let data_root = data_root.to_string_lossy();
    let empty = Fcitx5ControlUtf8::default();
    let root = Fcitx5ControlUtf8::new(data_root.as_bytes());
    let status = Fcitx5ControlStatus {
        launcher_reachable: u8::from(live.is_some()),
        launcher_state: live.map_or(0, ControlLiveStatus::launcher_state),
        engine_state: live.map_or(0, ControlLiveStatus::engine_state),
        current_input_method_id: empty,
        current_input_method_name: empty,
        current_input_method_native_name: empty,
        current_input_method_short_label: empty,
        config_valid: u8::from(config_valid),
        tsf_guard_disabled: u8::from(tsf_guard_disabled),
        tsf_guard_reason: Fcitx5ControlUtf8::new(&tsf_guard_reason),
        data_root: root,
        update_owner: empty,
    };
    String::from_utf8(diagnostics_plan_json(&status)?).ok()
}

fn view(value: &str) -> Fcitx5ControlUtf8<'_> {
    Fcitx5ControlUtf8::new(value)
}

fn package_catalog_options<'a>(
    probes: &'a [fcitx5_package_core::BundledPackageProbe],
) -> fcitx5_package_core::PackageCatalogReadOptions<'a> {
    fcitx5_package_core::PackageCatalogReadOptions {
        expected_channel: option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or("stable"),
        architecture: native_package_architecture_str(),
        release_version: option_env!("FCITX_WINDOWS_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")),
        bundled: probes,
        repository: fcitx5_package_core::PackageCatalogRepositoryRead::Cached,
    }
}

fn native_package_architecture_str() -> &'static str {
    if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x64"
    }
}

fn package_probes() -> Vec<fcitx5_package_core::BundledPackageProbe> {
    BUNDLED_PACKAGES
        .iter()
        .filter_map(|package| {
            Some(fcitx5_package_core::BundledPackageProbe::new(
                fcitx5_package_core::PackageId::parse(package.id).ok()?,
                package.title.to_owned(),
                fcitx5_package_core::SafeRelativePackagePath::parse(package.probe_relative_path)
                    .ok()?,
            ))
        })
        .collect()
}

fn package_summary_row(
    package: &fcitx5_package_core::PackageCatalogEntry,
) -> (String, String, String, String, String, String, String, bool) {
    (
        package.id().to_owned(),
        package.title().to_owned(),
        package.summary().to_owned(),
        package.package_type().as_str().to_owned(),
        package.available_version().unwrap_or_default().to_owned(),
        package.installed_version().unwrap_or_default().to_owned(),
        package.state().unwrap_or_default().to_owned(),
        package.update_available(),
    )
}

fn catalog_summary_json(
    catalog: &fcitx5_package_core::PackageCatalog,
) -> Result<String, &'static str> {
    let rows = catalog
        .packages()
        .iter()
        .map(package_summary_row)
        .collect::<Vec<_>>();
    let views = rows
        .iter()
        .map(|row| Fcitx5ControlPackageSummary {
            id: view(&row.0),
            title: view(&row.1),
            summary: view(&row.2),
            package_type: view(&row.3),
            available_version: view(&row.4),
            installed_version: view(&row.5),
            state: view(&row.6),
            update_available: u8::from(row.7),
        })
        .collect::<Vec<_>>();
    let repository_error = catalog
        .repository_error()
        .map_or("", |error| error.as_str());
    let list = Fcitx5ControlPackagesList {
        repository_available: u8::from(catalog.repository_available()),
        repository_error: view(repository_error),
        packages: &views,
    };
    String::from_utf8(packages_list_json(&list).ok_or("unable to format packages")?)
        .map_err(|_| "unable to format packages")
}

pub fn control_packages_list_json(data_root: &std::path::Path) -> Result<String, &'static str> {
    let install_root = control_install_root()?;
    control_packages_list_json_for_paths(&install_root, data_root)
}

pub fn control_packages_list_json_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
) -> Result<String, &'static str> {
    let probes = package_probes();
    let catalog = fcitx5_package_core::read_package_catalog(
        install_root,
        data_root,
        package_catalog_options(&probes),
    )
    .map_err(|error| error.code())?;
    catalog_summary_json(&catalog)
}

fn catalog_detail_json(
    catalog: &fcitx5_package_core::PackageCatalog,
    package: &fcitx5_package_core::PackageCatalogEntry,
) -> Result<String, &'static str> {
    let dependency_views = package
        .dependencies()
        .iter()
        .map(|dependency| Fcitx5ControlPackageDependency {
            id: view(dependency.id()),
            version: view(dependency.version()),
        })
        .collect::<Vec<_>>();
    let dependencies = String::from_utf8(
        package_dependencies_json(&dependency_views).ok_or("unable to format dependencies")?,
    )
    .map_err(|_| "unable to format dependencies")?;
    let permission_views = package
        .permissions()
        .iter()
        .map(|permission| view(permission))
        .collect::<Vec<_>>();
    let permissions = String::from_utf8(
        string_array_json(&permission_views).ok_or("unable to format permissions")?,
    )
    .map_err(|_| "unable to format permissions")?;
    let surface_views = package
        .config_surfaces()
        .iter()
        .map(|surface| view(surface.kind()))
        .collect::<Vec<_>>();
    let config_surface = String::from_utf8(
        config_surfaces_json(view(package.id()), &surface_views)
            .ok_or("unable to format config surfaces")?,
    )
    .map_err(|_| "unable to format config surfaces")?;
    let detail = Fcitx5ControlPackageDetail {
        repository_available: u8::from(catalog.repository_available()),
        repository_error: view(
            catalog
                .repository_error()
                .map_or("", |error| error.as_str()),
        ),
        id: view(package.id()),
        title: view(package.detail_title()),
        summary: view(package.detail_summary()),
        package_type: view(package.detail_package_type().as_str()),
        available_version: view(package.available_version().unwrap_or_default()),
        installed_version: view(package.installed_version().unwrap_or_default()),
        state: view(package.state().unwrap_or_default()),
        bundled: u8::from(package.bundled()),
        update_available: u8::from(package.update_available()),
        manifest_sha256: view(package.manifest_sha256().unwrap_or_default()),
        source_commit: view(package.source_commit().unwrap_or_default()),
        dependencies_json: view(&dependencies),
        permissions_json: view(&permissions),
        config_surface_json: view(&config_surface),
    };
    String::from_utf8(package_detail_json(&detail).ok_or("unable to format package")?)
        .map_err(|_| "unable to format package")
}

type ThemeRecordOwned = (String, String, String, String, String, String, bool, bool);

pub fn control_package_detail_json(
    data_root: &std::path::Path,
    requested_id: &str,
) -> Result<String, &'static str> {
    let install_root = control_install_root()?;
    control_package_detail_json_for_paths(&install_root, data_root, requested_id)
}

pub fn control_package_detail_json_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
    requested_id: &str,
) -> Result<String, &'static str> {
    if fcitx5_package_core::PackageId::parse(requested_id).is_err() {
        return Err("invalid_package");
    }
    let probes = package_probes();
    let catalog = fcitx5_package_core::read_package_catalog(
        install_root,
        data_root,
        package_catalog_options(&probes),
    )
    .map_err(|error| error.code())?;
    let package = catalog.package(requested_id).ok_or("package_not_found")?;
    catalog_detail_json(&catalog, package)
}

fn theme_records_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
) -> Vec<ThemeRecordOwned> {
    discover_themes(install_root, data_root)
        .into_iter()
        .filter_map(|entry| {
            let text = read_file_bounded(entry.path, 512 * 1024).ok()?;
            let summary = parse_theme_summary(&text)?;
            (summary.id == entry.id || entry.source == "builtin").then_some((
                entry.id,
                entry.source.to_owned(),
                summary.name,
                summary.version,
                summary.license,
                summary.description,
                summary.has_light_branch,
                summary.has_dark_branch,
            ))
        })
        .collect()
}

fn theme_records(data_root: &std::path::Path) -> Vec<ThemeRecordOwned> {
    control_install_root()
        .map(|install_root| theme_records_for_paths(&install_root, data_root))
        .unwrap_or_default()
}

pub fn control_themes_list_json(data_root: &std::path::Path) -> Result<String, &'static str> {
    let records = theme_records(data_root);
    let views: Vec<_> = records
        .iter()
        .map(|record| Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        })
        .collect();
    let json = themes_json(&views).ok_or("unable to format themes")?;
    String::from_utf8(json).map_err(|_| "unable to format themes")
}

pub fn control_themes_list_json_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
) -> Result<String, &'static str> {
    let records = theme_records_for_paths(install_root, data_root);
    let views: Vec<_> = records
        .iter()
        .map(|record| Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        })
        .collect();
    String::from_utf8(themes_json(&views).ok_or("unable to format themes")?)
        .map_err(|_| "unable to format themes")
}

pub fn control_theme_detail_json(
    data_root: &std::path::Path,
    requested_id: &str,
) -> Result<String, &'static str> {
    let record = theme_records(data_root)
        .into_iter()
        .find(|record| record.0 == requested_id)
        .ok_or("theme is unknown")?;
    let detail = Fcitx5ControlThemeDetail {
        theme: Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        },
        has_light_branch: u8::from(record.6),
        has_dark_branch: u8::from(record.7),
    };
    String::from_utf8(theme_detail_json(&detail).ok_or("unable to format theme")?)
        .map_err(|_| "unable to format theme")
}

pub fn control_theme_detail_json_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
    requested_id: &str,
) -> Result<String, &'static str> {
    let record = theme_records_for_paths(install_root, data_root)
        .into_iter()
        .find(|record| record.0 == requested_id)
        .ok_or("theme is unknown")?;
    let detail = Fcitx5ControlThemeDetail {
        theme: Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        },
        has_light_branch: u8::from(record.6),
        has_dark_branch: u8::from(record.7),
    };
    String::from_utf8(theme_detail_json(&detail).ok_or("unable to format theme")?)
        .map_err(|_| "unable to format theme")
}

pub fn control_addons_list_json() -> Result<String, &'static str> {
    let install_root = control_install_root()?;
    control_addons_list_json_for_path(&install_root)
}

pub fn control_addons_list_json_for_path(
    install_root: &std::path::Path,
) -> Result<String, &'static str> {
    let addon_root = install_root.join("share/fcitx5/addon");
    let library_root = install_root.join("lib/fcitx5");
    let mut records = Vec::new();
    let entries = match std::fs::read_dir(addon_root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let json = addons_json(&[]).ok_or("unable to format addons")?;
            return String::from_utf8(json).map_err(|_| "unable to format addons");
        }
        Err(_) => return Err("unable to read addon directory"),
    };
    for entry in entries.flatten() {
        if entry.path().extension().and_then(|ext| ext.to_str()) != Some("conf") {
            continue;
        }
        let Ok(text) = read_file_bounded(entry.path(), 64 * 1024) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&text) else {
            continue;
        };
        let mut in_addon = false;
        let mut values = [
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ];
        let mut configurable = false;
        let mut on_demand = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') && line.ends_with(']') {
                in_addon = line == "[Addon]";
                continue;
            }
            if !in_addon {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().to_owned();
            match key.trim() {
                "Name" => values[0] = value,
                "Category" => values[1] = value,
                "Library" => values[2] = value,
                "Type" => values[3] = value,
                "Version" => values[4] = value,
                "Configurable" => configurable = addon_metadata_bool(value.as_bytes()),
                "OnDemand" => on_demand = addon_metadata_bool(value.as_bytes()),
                _ => {}
            }
        }
        let id = entry
            .path()
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_owned();
        if !theme_id_valid(&id) || values[0].is_empty() {
            continue;
        }
        let library_present =
            !values[2].is_empty() && library_root.join(format!("{}.dll", values[2])).is_file();
        records.push((id, values, configurable, on_demand, library_present));
    }
    records.sort_by(|left, right| left.0.cmp(&right.0));
    let views: Vec<_> = records
        .iter()
        .map(
            |(id, values, configurable, on_demand, present)| Fcitx5ControlAddonDescriptor {
                id: view(id),
                name: view(&values[0]),
                category: view(&values[1]),
                library: view(&values[2]),
                addon_type: view(&values[3]),
                version: view(&values[4]),
                configurable: u8::from(*configurable),
                on_demand: u8::from(*on_demand),
                library_present: u8::from(*present),
            },
        )
        .collect();
    String::from_utf8(addons_json(&views).ok_or("unable to format addons")?)
        .map_err(|_| "unable to format addons")
}

pub fn control_config_reset(data_root: &std::path::Path) -> Result<(), &'static str> {
    let store = fcitx5_config_core::FileStore::new();
    let path = data_root.join("config.toml");
    let mut core = fcitx5_config_core::ConfigCore::compiled_defaults();
    core.reset(fcitx5_config_core::ConfigField::All);
    core.apply(&store, &path, fcitx5_config_core::CommitFault::None)
        .map_err(|_| "unable to reset config")
}

fn theme_operation_error(status: i32) -> &'static str {
    match status {
        CONTROL_THEME_OPERATION_INVALID => "invalid_theme",
        CONTROL_THEME_OPERATION_NOT_FOUND => "theme_not_found",
        CONTROL_THEME_OPERATION_ALREADY_EXISTS => "theme_already_exists",
        CONTROL_THEME_OPERATION_UNSAFE_IMPORT => "unsafe_theme",
        CONTROL_THEME_OPERATION_READ_ONLY => "theme_read_only",
        _ => "theme_operation_failed",
    }
}

/// Checks a theme file the way the candidate window loads it and returns a line-per-finding
/// report with whether the theme is usable.
///
/// # Errors
///
/// Returns an error when the file cannot be read as a theme-sized UTF-8 text.
pub fn control_theme_check(source: &std::path::Path) -> Result<(String, bool), &'static str> {
    const MAX_THEME_BYTES: u64 = 512 * 1024;
    let metadata = std::fs::metadata(source).map_err(|_| "theme file was not found")?;
    if !metadata.is_file() || metadata.len() > MAX_THEME_BYTES {
        return Err("theme file must be a regular file of at most 512 KiB");
    }
    let text = std::fs::read_to_string(source).map_err(|_| "theme file is not UTF-8 text")?;
    let check = fcitx5_config_core::check_theme_text(&text, None);
    let mut report = String::new();
    for error in &check.errors {
        report.push_str("error: ");
        report.push_str(error);
        report.push('\n');
    }
    for warning in &check.warnings {
        report.push_str("warning: ");
        report.push_str(warning);
        report.push('\n');
    }
    if check.errors.is_empty() && check.warnings.is_empty() {
        report.push_str("ok: the theme loads and every color is readable\n");
    }
    Ok((report, check.is_usable()))
}

/// Converts the color schemes in a Rime/Weasel file or a Fcitx5 classic UI `theme.conf` and
/// installs each as a user theme. Returns one line per scheme.
///
/// # Errors
///
/// Returns an error when the file cannot be read or holds no color scheme.
pub fn control_theme_convert(
    data_root: &std::path::Path,
    source: &std::path::Path,
) -> Result<String, &'static str> {
    let bytes = read_file_bounded(
        source.to_path_buf(),
        fcitx5_config_core::MAX_THEME_IMPORT_BYTES as u64,
    )
    .map_err(|_| "color scheme file must be a readable file of at most 1 MiB")?;
    let text = String::from_utf8(bytes).map_err(|_| "color scheme file is not UTF-8 text")?;
    let themes = match fcitx5_config_core::convert_color_schemes(&text) {
        Ok(themes) => themes,
        Err(reason) => return Ok(format!("error: {reason}\n")),
    };
    let mut report = String::new();
    for theme in themes {
        let outcome = match user_theme_file(data_root, &theme.id) {
            None => "skipped (invalid id)",
            Some(destination) if destination.exists() => "skipped (already installed)",
            Some(destination) => {
                if validate_theme_import_text(theme.toml.as_bytes()).is_err() {
                    "skipped (rejected by the theme check)"
                } else if atomic_write_utf8_file(destination, theme.toml.as_bytes()).is_err() {
                    "failed (could not write)"
                } else {
                    "installed"
                }
            }
        };
        report.push_str(&format!(
            "{outcome}: {} ({}), {} readability warning(s)\n",
            theme.id,
            theme.name,
            theme.warnings.len()
        ));
    }
    Ok(report)
}

pub fn control_theme_import(
    data_root: &std::path::Path,
    source: &std::path::Path,
) -> Result<String, &'static str> {
    control_theme_import_for_paths(data_root, source)
}

pub fn control_theme_import_for_paths(
    data_root: &std::path::Path,
    source: &std::path::Path,
) -> Result<String, &'static str> {
    let bytes = import_theme(data_root, source).map_err(theme_operation_error)?;
    String::from_utf8(bytes).map_err(|_| "unable to format theme operation")
}

/// Borrowed UTF-8 field of a Control report; `None` marks a value that is absent.
#[derive(Clone, Copy, Default)]
pub struct Fcitx5ControlUtf8<'a> {
    bytes: Option<&'a [u8]>,
}

impl<'a> Fcitx5ControlUtf8<'a> {
    fn new(value: &'a (impl AsRef<[u8]> + ?Sized)) -> Self {
        Self {
            bytes: Some(value.as_ref()),
        }
    }
}

pub struct Fcitx5ControlStatus<'a> {
    launcher_reachable: u8,
    launcher_state: i32,
    engine_state: i32,
    current_input_method_id: Fcitx5ControlUtf8<'a>,
    current_input_method_name: Fcitx5ControlUtf8<'a>,
    current_input_method_native_name: Fcitx5ControlUtf8<'a>,
    current_input_method_short_label: Fcitx5ControlUtf8<'a>,
    config_valid: u8,
    tsf_guard_disabled: u8,
    tsf_guard_reason: Fcitx5ControlUtf8<'a>,
    data_root: Fcitx5ControlUtf8<'a>,
    update_owner: Fcitx5ControlUtf8<'a>,
}

pub struct Fcitx5ControlTsfGuard<'a> {
    disabled: u8,
    reason: Fcitx5ControlUtf8<'a>,
    marker_path: Fcitx5ControlUtf8<'a>,
}

pub struct Fcitx5ControlAddonDescriptor<'a> {
    id: Fcitx5ControlUtf8<'a>,
    name: Fcitx5ControlUtf8<'a>,
    category: Fcitx5ControlUtf8<'a>,
    library: Fcitx5ControlUtf8<'a>,
    addon_type: Fcitx5ControlUtf8<'a>,
    version: Fcitx5ControlUtf8<'a>,
    configurable: u8,
    on_demand: u8,
    library_present: u8,
}

#[derive(Clone, Copy)]
pub struct Fcitx5ControlThemeRecord<'a> {
    id: Fcitx5ControlUtf8<'a>,
    source: Fcitx5ControlUtf8<'a>,
    name: Fcitx5ControlUtf8<'a>,
    version: Fcitx5ControlUtf8<'a>,
    license: Fcitx5ControlUtf8<'a>,
    description: Fcitx5ControlUtf8<'a>,
}

pub struct Fcitx5ControlThemeDetail<'a> {
    theme: Fcitx5ControlThemeRecord<'a>,
    has_light_branch: u8,
    has_dark_branch: u8,
}

pub struct Fcitx5ControlPackageSummary<'a> {
    id: Fcitx5ControlUtf8<'a>,
    title: Fcitx5ControlUtf8<'a>,
    summary: Fcitx5ControlUtf8<'a>,
    package_type: Fcitx5ControlUtf8<'a>,
    available_version: Fcitx5ControlUtf8<'a>,
    installed_version: Fcitx5ControlUtf8<'a>,
    state: Fcitx5ControlUtf8<'a>,
    update_available: u8,
}

pub struct Fcitx5ControlPackagesList<'a> {
    repository_available: u8,
    repository_error: Fcitx5ControlUtf8<'a>,
    packages: &'a [Fcitx5ControlPackageSummary<'a>],
}

pub struct Fcitx5ControlPackageDependency<'a> {
    id: Fcitx5ControlUtf8<'a>,
    version: Fcitx5ControlUtf8<'a>,
}

pub struct Fcitx5ControlPackageDetail<'a> {
    repository_available: u8,
    repository_error: Fcitx5ControlUtf8<'a>,
    id: Fcitx5ControlUtf8<'a>,
    title: Fcitx5ControlUtf8<'a>,
    summary: Fcitx5ControlUtf8<'a>,
    package_type: Fcitx5ControlUtf8<'a>,
    available_version: Fcitx5ControlUtf8<'a>,
    installed_version: Fcitx5ControlUtf8<'a>,
    state: Fcitx5ControlUtf8<'a>,
    bundled: u8,
    update_available: u8,
    manifest_sha256: Fcitx5ControlUtf8<'a>,
    source_commit: Fcitx5ControlUtf8<'a>,
    dependencies_json: Fcitx5ControlUtf8<'a>,
    permissions_json: Fcitx5ControlUtf8<'a>,
    config_surface_json: Fcitx5ControlUtf8<'a>,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        h_key: Hkey,
        sub_key: *const u16,
        options: Dword,
        sam_desired: Dword,
        result: *mut Hkey,
    ) -> Lstatus;
    fn RegCreateKeyExW(
        h_key: Hkey,
        sub_key: *const u16,
        reserved: Dword,
        class: *mut u16,
        options: Dword,
        sam_desired: Dword,
        security_attributes: *mut c_void,
        result: *mut Hkey,
        disposition: *mut Dword,
    ) -> Lstatus;
    fn RegQueryValueExW(
        h_key: Hkey,
        value_name: *const u16,
        reserved: *mut Dword,
        value_type: *mut Dword,
        data: *mut u8,
        data_size: *mut Dword,
    ) -> Lstatus;
    fn RegSetValueExW(
        h_key: Hkey,
        value_name: *const u16,
        reserved: Dword,
        value_type: Dword,
        data: *const u8,
        data_size: Dword,
    ) -> Lstatus;
    fn RegDeleteValueW(h_key: Hkey, value_name: *const u16) -> Lstatus;
    fn RegCloseKey(h_key: Hkey) -> Lstatus;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

struct RegistryKey(Hkey);

impl RegistryKey {
    fn get(&self) -> Hkey {
        self.0
    }
}

impl Drop for RegistryKey {
    fn drop(&mut self) {
        // SAFETY: RegistryKey exclusively owns this successfully opened HKEY and closes it once.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide_z(value: &std::ffi::OsStr) -> Vec<u16> {
    let mut wide: Vec<u16> = value.encode_wide().collect();
    wide.push(0);
    wide
}

fn primary_lang_id(language: u16) -> u16 {
    language & 0x03ff
}

fn sub_lang_id(language: u16) -> u16 {
    language >> 10
}

fn config_locale_file_for_system_language(language: u16) -> &'static [u16] {
    match primary_lang_id(language) {
        LANG_CHINESE => match sub_lang_id(language) {
            SUBLANG_CHINESE_SIMPLIFIED | SUBLANG_CHINESE_SINGAPORE => CONFIG_LOCALE_ZH_CN_FILE,
            SUBLANG_CHINESE_TRADITIONAL | SUBLANG_CHINESE_HONG_KONG | SUBLANG_CHINESE_MACAO => {
                CONFIG_LOCALE_ZH_TW_FILE
            }
            _ => CONFIG_LOCALE_EN_US_FILE,
        },
        LANG_JAPANESE => CONFIG_LOCALE_JA_JP_FILE,
        LANG_KOREAN => CONFIG_LOCALE_KO_KR_FILE,
        LANG_VIETNAMESE => CONFIG_LOCALE_VI_VN_FILE,
        LANG_THAI => CONFIG_LOCALE_TH_TH_FILE,
        LANG_SINHALA => CONFIG_LOCALE_SI_LK_FILE,
        _ => CONFIG_LOCALE_EN_US_FILE,
    }
}

fn user_default_ui_language_locale_file() -> &'static [u16] {
    // SAFETY: GetUserDefaultUILanguage has no pointer, ownership, or lifetime preconditions.
    config_locale_file_for_system_language(unsafe { GetUserDefaultUILanguage() })
}

/// Returns the canonical supported Settings locale for the Windows display language.
#[must_use]
pub fn current_settings_ui_locale() -> &'static str {
    let file = user_default_ui_language_locale_file();
    CONFIG_LOCALE_FILES
        .iter()
        .find_map(|(locale, candidate)| (*candidate == file).then_some(*locale))
        .unwrap_or(fcitx5_config_core::UI_LANGUAGE_EN_US)
}

fn temporary_path_for_atomic_write(destination: &std::path::Path) -> PathBuf {
    static NEXT_TEMPORARY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut temporary = destination.as_os_str().to_owned();
    temporary.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        NEXT_TEMPORARY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    PathBuf::from(temporary)
}

fn atomic_write_utf8_file(destination: PathBuf, text: &[u8]) -> Result<(), ()> {
    use std::io::Write;

    if destination.as_os_str().is_empty() {
        return Err(());
    }
    let parent = destination.parent().ok_or(())?;
    std::fs::create_dir_all(parent).map_err(|_| ())?;
    let temporary = temporary_path_for_atomic_write(&destination);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(text)?;
        file.sync_all()
    })();
    if written
        .and_then(|()| std::fs::rename(&temporary, &destination))
        .is_err()
    {
        let _ = std::fs::remove_file(&temporary);
        return Err(());
    }
    Ok(())
}

fn read_file_bounded(path: PathBuf, maximum: u64) -> Result<Vec<u8>, i32> {
    if path.as_os_str().is_empty() {
        return Err(CONTROL_FILE_READ_INVALID_FILE);
    }
    let metadata = std::fs::metadata(&path).map_err(|_| CONTROL_FILE_READ_INVALID_FILE)?;
    if !metadata.is_file() || metadata.len() > maximum {
        return Err(CONTROL_FILE_READ_INVALID_FILE);
    }
    let bytes = std::fs::read(&path).map_err(|_| CONTROL_FILE_READ_IO_ERROR)?;
    if bytes.len() as u64 > maximum {
        return Err(CONTROL_FILE_READ_INVALID_FILE);
    }
    Ok(bytes)
}

fn addon_metadata_bool(value: &[u8]) -> bool {
    matches!(value, b"True" | b"true" | b"1")
}

fn repository_metadata_url(base_url: &[u16], metadata_name: &[u8]) -> Option<Vec<u16>> {
    if metadata_name.is_empty()
        || metadata_name
            .iter()
            .any(|byte| !byte.is_ascii() || *byte == b'/' || *byte == b'\\' || *byte == 0)
    {
        return None;
    }
    let mut trimmed = base_url;
    while trimmed.last().copied() == Some(b'/' as u16) {
        trimmed = &trimmed[..trimmed.len() - 1];
    }
    let mut result = Vec::with_capacity(trimmed.len() + 1 + metadata_name.len());
    result.extend_from_slice(trimmed);
    result.push(b'/' as u16);
    result.extend(metadata_name.iter().map(|byte| *byte as u16));
    Some(result)
}

fn repository_default_base_url(channel: &[u8]) -> Option<Vec<u16>> {
    if channel
        .iter()
        .any(|byte| !byte.is_ascii() || *byte == b'/' || *byte == b'\\' || *byte == 0)
    {
        return None;
    }
    let mut result =
        b"https://github.com/0x696c757a696f/fcitx5-windows-next/releases/download/v".to_vec();
    result.extend_from_slice(
        option_env!("FCITX_WINDOWS_VERSION")
            .unwrap_or(env!("CARGO_PKG_VERSION"))
            .as_bytes(),
    );
    Some(result.into_iter().map(u16::from).collect())
}

struct BundledPackage {
    id: &'static str,
    title: &'static str,
    probe_relative_path: &'static str,
}

const BUNDLED_PACKAGES: &[BundledPackage] = &[
    BundledPackage {
        id: "fcitx5-chinese-addons",
        title: "Fcitx5 Chinese Addons",
        probe_relative_path: "lib/fcitx5/libpinyin.dll",
    },
    BundledPackage {
        id: "fcitx5-rime",
        title: "Rime",
        probe_relative_path: "lib/fcitx5/librime.dll",
    },
    BundledPackage {
        id: "fcitx5-lua",
        title: "Fcitx5 Lua",
        probe_relative_path: "lib/fcitx5/libluaaddonloader.dll",
    },
    BundledPackage {
        id: "fcitx5-chttrans",
        title: "Simplified / Traditional Conversion",
        probe_relative_path: "lib/fcitx5/libchttrans.dll",
    },
    BundledPackage {
        id: "librime-lua",
        title: "Rime Lua",
        probe_relative_path: "bin/lua54.dll",
    },
];

fn package_detail_json(detail: &Fcitx5ControlPackageDetail) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    output.extend_from_slice(br#"{"format_version":1,"repository_available":"#);
    output.extend_from_slice(if detail.repository_available != 0 {
        b"true"
    } else {
        b"false"
    });
    output.push(b',');
    push_json_nullable_string(
        &mut output,
        b"\"repository_error\"",
        detail.repository_error,
    )?;
    output.push(b',');
    push_json_string_field(&mut output, b"\"id\"", utf8_slice(detail.id)?)?;
    output.push(b',');
    push_json_string_field(&mut output, b"\"title\"", utf8_slice(detail.title)?)?;
    output.push(b',');
    push_json_string_field(&mut output, b"\"summary\"", utf8_slice(detail.summary)?)?;
    output.push(b',');
    push_json_string_field(&mut output, b"\"type\"", utf8_slice(detail.package_type)?)?;
    output.push(b',');
    push_json_nullable_string(
        &mut output,
        b"\"available_version\"",
        detail.available_version,
    )?;
    output.push(b',');
    push_json_nullable_string(
        &mut output,
        b"\"installed_version\"",
        detail.installed_version,
    )?;
    output.push(b',');
    push_json_nullable_string(&mut output, b"\"state\"", detail.state)?;
    output.extend_from_slice(b",\"bundled\":");
    output.extend_from_slice(if detail.bundled != 0 {
        b"true"
    } else {
        b"false"
    });
    output.extend_from_slice(b",\"update_available\":");
    output.extend_from_slice(if detail.update_available != 0 {
        b"true"
    } else {
        b"false"
    });
    output.push(b',');
    push_json_nullable_string(&mut output, b"\"manifest_sha256\"", detail.manifest_sha256)?;
    output.push(b',');
    push_json_nullable_string(&mut output, b"\"source_commit\"", detail.source_commit)?;
    output.push(b',');
    push_json_raw_field(&mut output, b"\"dependencies\"", detail.dependencies_json)?;
    output.push(b',');
    push_json_raw_field(&mut output, b"\"permissions\"", detail.permissions_json)?;
    output.push(b',');
    push_json_raw_field(
        &mut output,
        b"\"config_surface\"",
        detail.config_surface_json,
    )?;
    output.push(b'}');
    Some(output)
}

fn startup_command(executable_directory: OsString) -> Vec<u16> {
    let launcher = PathBuf::from(executable_directory).join("fcitx5-launcher.exe");
    let mut command = quote(launcher.as_os_str());
    command.push(" --background");
    wide_z(&command)
}

fn query_startup(executable_directory: OsString, registry_value: OsString) -> Result<bool, ()> {
    let expected = startup_command(executable_directory);
    let value_name = wide_z(&registry_value);
    let mut raw_key = null_mut();
    // SAFETY: static key path is NUL-terminated and `raw_key` is writable output storage.
    let open_result = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut raw_key,
        )
    };
    if open_result != ERROR_SUCCESS {
        return Ok(false);
    }
    let key = RegistryKey(raw_key);
    let mut value_type = 0_u32;
    let mut bytes = 0_u32;
    // SAFETY: `key` owns a live HKEY and the type/size outputs are writable.
    let size_result = unsafe {
        RegQueryValueExW(
            key.get(),
            value_name.as_ptr(),
            null_mut(),
            &mut value_type,
            null_mut(),
            &mut bytes,
        )
    };
    if size_result == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    if size_result != ERROR_SUCCESS || value_type != REG_SZ || !(2..=64 * 1024).contains(&bytes) {
        return Err(());
    }
    let mut value = vec![0_u16; (bytes as usize).div_ceil(2)];
    // SAFETY: `value` is writable for the queried byte count and all output pointers are valid.
    let read_result = unsafe {
        RegQueryValueExW(
            key.get(),
            value_name.as_ptr(),
            null_mut(),
            &mut value_type,
            value.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    while value.last().copied() == Some(0) {
        value.pop();
    }
    let mut expected_trimmed = expected;
    while expected_trimmed.last().copied() == Some(0) {
        expected_trimmed.pop();
    }
    if read_result != ERROR_SUCCESS {
        return Err(());
    }
    Ok(value == expected_trimmed)
}

fn set_startup(
    executable_directory: OsString,
    registry_value: OsString,
    enabled: bool,
) -> Result<(), ()> {
    let value_name = wide_z(&registry_value);
    let mut raw_key = null_mut();
    // SAFETY: static key path is NUL-terminated and all C-layout output pointers are writable.
    let create_result = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY.as_ptr(),
            0,
            null_mut(),
            0,
            KEY_SET_VALUE,
            null_mut(),
            &mut raw_key,
            null_mut(),
        )
    };
    if create_result != ERROR_SUCCESS {
        return Err(());
    }
    let key = RegistryKey(raw_key);
    let result = if enabled {
        let command = startup_command(executable_directory);
        // SAFETY: `key` owns a live HKEY; both UTF-16 buffers are NUL-terminated and live for the call.
        unsafe {
            RegSetValueExW(
                key.get(),
                value_name.as_ptr(),
                0,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as Dword,
            )
        }
    } else {
        // SAFETY: `key` owns a live HKEY and `value_name` is a live NUL-terminated UTF-16 string.
        let delete_result = unsafe { RegDeleteValueW(key.get(), value_name.as_ptr()) };
        if delete_result == ERROR_FILE_NOT_FOUND {
            ERROR_SUCCESS
        } else {
            delete_result
        }
    };
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(())
    }
}

mod report_json;
mod theme_files;
pub use report_json::*;
use theme_files::*;

#[cfg(test)]
mod tests;
