#![forbid(unsafe_code)]

//! What the plugin page asks Control for and how it reads the answers.

use super::*;

pub(super) const CONTROL_TIMEOUT_MS: u32 = 120_000;
/// Install and update download the package first, which can take far longer than a local
/// operation on a slow connection; stopping them early only leaves work to roll back.
pub(super) const CONTROL_TRANSFER_TIMEOUT_MS: u32 = 30 * 60 * 1000;
pub(super) const CONTROL_MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct ControlPackage {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) summary: String,
    #[serde(rename = "type")]
    pub(super) package_type: String,
    pub(super) available_version: Option<String>,
    pub(super) installed_version: Option<String>,
    pub(super) state: Option<String>,
    pub(super) update_available: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct ControlPackageList {
    pub(super) format_version: u32,
    pub(super) repository_available: bool,
    pub(super) repository_error: Option<String>,
    pub(super) packages: Vec<ControlPackage>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct PluginManagerSnapshot {
    pub(super) loaded: bool,
    pub(super) repository_available: bool,
    pub(super) repository_error: Option<String>,
    pub(super) packages: Vec<ControlPackage>,
}

impl PluginManagerSnapshot {
    pub(super) fn package(&self, id: &str) -> Option<&ControlPackage> {
        self.packages.iter().find(|package| package.id == id)
    }
}

/// A row shown by the plugin manager. Control is authoritative for package
/// identity, availability and lifecycle state; Settings only names it in the
/// user's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PluginCatalogRow {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) summary: String,
    pub(super) category: String,
    pub(super) package: ControlPackage,
}

impl PluginCatalogRow {
    pub(super) fn installed(&self) -> bool {
        self.package.installed_version.is_some()
    }
}

pub(super) fn is_plugin_package(package: &ControlPackage) -> bool {
    matches!(package.package_type.as_str(), "addon" | "inputmethod-data")
        || (package.package_type == "unknown" && package.installed_version.is_some())
}

pub(super) fn plugin_package_type_label(locale: &LocaleCatalog, package_type: &str) -> String {
    let key = match package_type {
        "addon" => Some("packages.type.addon"),
        "inputmethod-data" => Some("packages.type.input_method_data"),
        "theme" => Some("packages.type.theme"),
        "translation" => Some("packages.type.translation"),
        "core" => Some("packages.type.core"),
        "component" => Some("packages.type.component"),
        _ => None,
    };
    key.map(|key| locale.text(key))
        .unwrap_or_else(|| package_type.to_owned())
}

/// The plugin packages, installed ones first, then input methods before
/// table data, each by name.
pub(super) fn plugin_catalog_rows(
    snapshot: &PluginManagerSnapshot,
    locale: &LocaleCatalog,
) -> Vec<PluginCatalogRow> {
    let mut rows: Vec<PluginCatalogRow> = snapshot
        .packages
        .iter()
        .filter(|package| is_plugin_package(package))
        .map(|package| PluginCatalogRow {
            id: package.id.clone(),
            title: plugin_names::plugin_title(locale.tag(), &package.id, &package.title),
            summary: plugin_names::plugin_summary(locale.tag(), &package.id, &package.summary),
            category: plugin_package_type_label(
                locale,
                if package.package_type == "unknown" {
                    "addon"
                } else {
                    &package.package_type
                },
            ),
            package: package.clone(),
        })
        .collect();
    rows.sort_by(|left, right| {
        (
            !left.installed(),
            left.package.package_type == "inputmethod-data",
            &left.title,
        )
            .cmp(&(
                !right.installed(),
                right.package.package_type == "inputmethod-data",
                &right.title,
            ))
    });
    rows
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PluginOperation {
    List,
    /// The first list on page open. When no verified catalog has been
    /// downloaded yet, the page follows it with a Refresh.
    InitialLoad,
    Refresh,
    Install(String),
    Update(String),
    SetState {
        id: String,
        enabled: bool,
    },
    Remove(String),
    Repair,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PluginAction {
    Install,
    Update,
    Toggle,
    Remove,
}

impl PluginOperation {
    pub(super) fn label(&self, locale: &LocaleCatalog) -> String {
        match self {
            Self::List | Self::InitialLoad => locale.text("settings.plugins.operation.list"),
            Self::Refresh => locale.text("settings.plugins.operation.refresh"),
            Self::Install(_) => locale.text("settings.plugins.operation.install"),
            Self::Update(_) => locale.text("settings.plugins.operation.update"),
            Self::SetState { enabled: true, .. } => {
                locale.text("settings.plugins.operation.enable")
            }
            Self::SetState { enabled: false, .. } => {
                locale.text("settings.plugins.operation.disable")
            }
            Self::Remove(_) => locale.text("settings.plugins.operation.remove"),
            Self::Repair => locale.text("settings.plugins.operation.repair"),
        }
    }
}

#[derive(Debug)]
pub(super) struct PluginResponse {
    pub(super) operation: PluginOperation,
    pub(super) result: Result<PluginManagerSnapshot, String>,
}

pub(super) fn valid_package_id(id: &str) -> bool {
    PackageId::parse(id).is_ok()
}

pub(super) fn plugin_control_arguments(
    operation: &PluginOperation,
) -> Result<Vec<OsString>, String> {
    let package_id = |id: &str| {
        valid_package_id(id)
            .then(|| OsString::from(id))
            .ok_or_else(|| format!("插件包 ID 无效：{id}"))
    };
    Ok(match operation {
        PluginOperation::List | PluginOperation::InitialLoad => {
            vec![OsString::from("--packages-list")]
        }
        PluginOperation::Refresh => vec![OsString::from("--packages-refresh")],
        PluginOperation::Install(id) => {
            vec![OsString::from("--packages-install"), package_id(id)?]
        }
        PluginOperation::Update(id) => {
            vec![OsString::from("--packages-update"), package_id(id)?]
        }
        PluginOperation::SetState { id, enabled } => vec![
            OsString::from("--packages-state"),
            package_id(id)?,
            OsString::from(if *enabled { "enabled" } else { "disabled" }),
        ],
        PluginOperation::Remove(id) => {
            vec![OsString::from("--packages-remove"), package_id(id)?]
        }
        PluginOperation::Repair => vec![OsString::from("--packages-repair")],
    })
}

pub(super) fn plugin_operation_for(
    snapshot: &PluginManagerSnapshot,
    id: &str,
    action: PluginAction,
) -> Option<PluginOperation> {
    let package = snapshot.package(id)?;
    if !is_plugin_package(package) {
        return None;
    }
    match action {
        PluginAction::Install => (snapshot.repository_available
            && package.available_version.is_some()
            && package.installed_version.is_none()
            && !matches!(
                package.state.as_deref(),
                Some("trust-failed" | "incompatible" | "pending-restart")
            ))
        .then(|| PluginOperation::Install(id.to_owned())),
        PluginAction::Update => (package.update_available
            && package_allows_installed_action(package))
        .then(|| PluginOperation::Update(id.to_owned())),
        PluginAction::Toggle => {
            package_allows_installed_action(package).then(|| PluginOperation::SetState {
                id: id.to_owned(),
                enabled: package.state.as_deref() == Some("disabled"),
            })
        }
        PluginAction::Remove => {
            package_allows_installed_action(package).then(|| PluginOperation::Remove(id.to_owned()))
        }
    }
}

pub(super) fn parse_control_package_list(output: &str) -> Result<PluginManagerSnapshot, String> {
    if output.len() > CONTROL_MAX_OUTPUT_BYTES {
        return Err("Control 返回的插件目录超过大小限制".to_owned());
    }
    let parsed: ControlPackageList = serde_json::from_str(output)
        .map_err(|error| format!("Control 插件目录 JSON 无效：{error}"))?;
    if parsed.format_version != 1 || parsed.packages.len() > 4096 {
        return Err("Control 插件目录版本或条目数无效".to_owned());
    }
    if parsed
        .repository_error
        .as_ref()
        .is_some_and(|error| error.len() > 64)
        || parsed.packages.iter().any(|package| {
            PackageId::parse(&package.id).is_err()
                || package.title.is_empty()
                || package.title.len() > 256
                || package.summary.len() > 4096
                || package.package_type.is_empty()
                || package.package_type.len() > 64
                || package
                    .available_version
                    .as_ref()
                    .is_some_and(|version| version.is_empty() || version.len() > 128)
                || package
                    .installed_version
                    .as_ref()
                    .is_some_and(|version| version.is_empty() || version.len() > 128)
                || package.state.as_deref().is_some_and(|state| {
                    !matches!(
                        state,
                        "installed"
                            | "enabled"
                            | "disabled"
                            | "pending_update"
                            | "pending_remove"
                            | "broken"
                            | "quarantined"
                            | "bundled"
                            | "trust-failed"
                            | "incompatible"
                            | "pending-restart"
                    )
                })
        })
    {
        return Err("Control 插件目录字段无效".to_owned());
    }
    Ok(PluginManagerSnapshot {
        loaded: true,
        repository_available: parsed.repository_available,
        repository_error: parsed.repository_error,
        packages: parsed.packages,
    })
}

pub(super) fn localized_plugin_error(locale: &LocaleCatalog, error: &str) -> String {
    if let Some(id) = error.strip_prefix("插件包 ID 无效：") {
        return locale.format("settings.plugins.error.invalid_id", &[("id", id)]);
    }
    if let Some(output) = error.strip_prefix("fcitx5-control.exe 返回失败：") {
        // Control prints "<code>: <message>" last; earlier lines may be warnings.
        let detail = output
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .unwrap_or(output);
        let code = detail.split_once(':').map_or("", |(code, _)| code);
        let key = match code {
            "invalid_repository" => Some("settings.plugins.error.repository_invalid"),
            "network_error" => Some("settings.plugins.error.network"),
            "privilege_boundary" => Some("settings.plugins.error.elevated"),
            "hash_mismatch"
            | "invalid_download"
            | "redirect_http_downgrade"
            | "redirect_limit_exceeded"
            | "redirect_location_invalid"
            | "redirect_location_missing" => Some("settings.plugins.error.download_rejected"),
            _ => None,
        };
        if let Some(key) = key {
            return locale.text(key);
        }
        return locale.format(
            "settings.plugins.error.control_failed",
            &[("detail", detail)],
        );
    }
    let key = match error {
        "Control 返回的插件目录超过大小限制" => {
            "settings.plugins.error.catalog_too_large"
        }
        "Control 插件目录版本或条目数无效" => {
            "settings.plugins.error.catalog_version_invalid"
        }
        "Control 插件目录字段无效" => "settings.plugins.error.catalog_fields_invalid",
        "配置程序路径没有父目录" => "settings.plugins.error.control_unavailable",
        _ if error.starts_with("Control 插件目录 JSON 无效：")
            || error.starts_with("无法定位配置程序：")
            || error.starts_with("运行 fcitx5-control.exe 失败：")
            || error.starts_with("fcitx5-control.exe 返回失败") =>
        {
            "settings.plugins.error.control_unavailable"
        }
        _ => return error.to_owned(),
    };
    locale.text(key)
}

pub(super) fn control_executable() -> Result<PathBuf, String> {
    let executable = env::current_exe().map_err(|error| format!("无法定位配置程序：{error}"))?;
    let directory = executable
        .parent()
        .ok_or_else(|| "配置程序路径没有父目录".to_owned())?;
    Ok(directory.join("fcitx5-control.exe"))
}

pub(super) fn run_control(arguments: &[OsString]) -> Result<String, String> {
    run_control_within(arguments, CONTROL_TIMEOUT_MS)
}

pub(super) fn run_control_within(
    arguments: &[OsString],
    timeout_ms: u32,
) -> Result<String, String> {
    let executable = control_executable()?;
    let result = run_process_bounded(&executable, arguments, timeout_ms, CONTROL_MAX_OUTPUT_BYTES)
        .map_err(|error| format!("运行 fcitx5-control.exe 失败：{error}"))?;
    if result.success {
        Ok(result.output)
    } else {
        let detail = result.output.trim();
        Err(if detail.is_empty() {
            "fcitx5-control.exe 返回失败".to_owned()
        } else {
            format!("fcitx5-control.exe 返回失败：{detail}")
        })
    }
}
