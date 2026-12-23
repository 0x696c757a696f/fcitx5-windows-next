#![forbid(unsafe_code)]

//! Lists installed and bundled packages.

use super::*;

pub(super) fn view(value: &str) -> Fcitx5ControlUtf8<'_> {
    Fcitx5ControlUtf8::new(value)
}

pub(super) fn package_catalog_options<'a>(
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

pub(super) fn native_package_architecture_str() -> &'static str {
    if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x64"
    }
}

pub(super) fn package_probes() -> Vec<fcitx5_package_core::BundledPackageProbe> {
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

pub(super) fn package_summary_row(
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

pub(super) fn catalog_summary_json(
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

pub(super) fn catalog_detail_json(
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

pub(super) type ThemeRecordOwned = (String, String, String, String, String, String, bool, bool);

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
