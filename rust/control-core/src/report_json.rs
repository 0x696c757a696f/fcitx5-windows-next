#![forbid(unsafe_code)]

//! JSON text of Control's reports: status, diagnostics, themes, packages.

use super::*;

pub(super) fn quote(value: &std::ffi::OsStr) -> OsString {
    let wide: Vec<u16> = value.encode_wide().collect();
    let mut result = Vec::with_capacity(wide.len() + 2);
    result.push(b'"' as u16);
    let mut backslashes = 0_usize;
    for character in wide {
        if character == b'\\' as u16 {
            backslashes += 1;
        } else if character == b'"' as u16 {
            result.extend(std::iter::repeat_n(b'\\' as u16, backslashes + 1));
            backslashes = 0;
            result.push(character);
        } else {
            result.extend(std::iter::repeat_n(b'\\' as u16, backslashes));
            backslashes = 0;
            result.push(character);
        }
    }
    result.extend(std::iter::repeat_n(b'\\' as u16, backslashes * 2));
    result.push(b'"' as u16);
    OsString::from_wide(&result)
}

pub(super) fn json_string(value: &[u8]) -> Option<Vec<u8>> {
    let mut result = Vec::with_capacity(value.len() + 2);
    result.push(b'"');
    for byte in value {
        match *byte {
            b'\\' => result.extend_from_slice(b"\\\\"),
            b'"' => result.extend_from_slice(br#"\""#),
            b'\x08' => result.extend_from_slice(br#"\b"#),
            b'\x0c' => result.extend_from_slice(br#"\f"#),
            b'\n' => result.extend_from_slice(br#"\n"#),
            b'\r' => result.extend_from_slice(br#"\r"#),
            b'\t' => result.extend_from_slice(br#"\t"#),
            0x00..=0x1f => return None,
            other => result.push(other),
        }
    }
    result.push(b'"');
    Some(result)
}

pub(super) fn utf8_slice(value: Fcitx5ControlUtf8<'_>) -> Option<&[u8]> {
    value.bytes
}

pub(super) fn push_json_string_field(
    output: &mut Vec<u8>,
    name: &[u8],
    value: &[u8],
) -> Option<()> {
    output.extend_from_slice(name);
    output.push(b':');
    output.extend_from_slice(&json_string(value)?);
    Some(())
}

pub(super) fn push_json_optional_reachable_string_field(
    output: &mut Vec<u8>,
    name: &[u8],
    reachable: bool,
    value: Fcitx5ControlUtf8<'_>,
) -> Option<()> {
    output.extend_from_slice(name);
    output.push(b':');
    if reachable {
        output.extend_from_slice(&json_string(utf8_slice(value)?)?);
    } else {
        output.extend_from_slice(b"null");
    }
    Some(())
}

pub(super) fn status_json(status: &Fcitx5ControlStatus) -> Option<Vec<u8>> {
    let reachable = status.launcher_reachable != 0;
    let mut output = Vec::new();
    output.extend_from_slice(br#"{"format_version":1,"launcher_reachable":"#);
    output.extend_from_slice(if reachable { b"true" } else { b"false" });
    output.extend_from_slice(b",\"launcher_state\":");
    if reachable {
        output.extend_from_slice(status.launcher_state.to_string().as_bytes());
    } else {
        output.extend_from_slice(b"null");
    }
    output.extend_from_slice(b",\"engine_state\":");
    if reachable {
        output.extend_from_slice(status.engine_state.to_string().as_bytes());
    } else {
        output.extend_from_slice(b"null");
    }
    output.push(b',');
    push_json_optional_reachable_string_field(
        &mut output,
        b"\"current_input_method_id\"",
        reachable,
        status.current_input_method_id,
    )?;
    output.push(b',');
    push_json_optional_reachable_string_field(
        &mut output,
        b"\"current_input_method_name\"",
        reachable,
        status.current_input_method_name,
    )?;
    output.push(b',');
    push_json_optional_reachable_string_field(
        &mut output,
        b"\"current_input_method_native_name\"",
        reachable,
        status.current_input_method_native_name,
    )?;
    output.push(b',');
    push_json_optional_reachable_string_field(
        &mut output,
        b"\"current_input_method_short_label\"",
        reachable,
        status.current_input_method_short_label,
    )?;
    output.extend_from_slice(b",\"config_valid\":");
    output.extend_from_slice(if status.config_valid != 0 {
        b"true"
    } else {
        b"false"
    });
    output.extend_from_slice(b",\"tsf_guard_disabled\":");
    output.extend_from_slice(if status.tsf_guard_disabled != 0 {
        b"true"
    } else {
        b"false"
    });
    output.push(b',');
    push_json_string_field(
        &mut output,
        b"\"tsf_guard_reason\"",
        utf8_slice(status.tsf_guard_reason)?,
    )?;
    output.push(b',');
    push_json_string_field(&mut output, b"\"data_root\"", utf8_slice(status.data_root)?)?;
    output.push(b',');
    push_json_string_field(
        &mut output,
        b"\"update_owner\"",
        utf8_slice(status.update_owner)?,
    )?;
    output.push(b'}');
    Some(output)
}

#[must_use]
/// What the running launcher answered to a status request: its own state, the engine's,
/// and the engine's current input method.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ControlLiveStatus {
    pub launcher_state: u32,
    pub engine_state: u32,
    pub input_method_id: Vec<u8>,
    pub input_method_name: Vec<u8>,
    pub input_method_native_name: Vec<u8>,
    pub input_method_short_label: Vec<u8>,
}

impl ControlLiveStatus {
    pub(super) fn launcher_state(&self) -> i32 {
        i32::try_from(self.launcher_state).unwrap_or(i32::MAX)
    }

    pub(super) fn engine_state(&self) -> i32 {
        i32::try_from(self.engine_state).unwrap_or(i32::MAX)
    }
}

/// `--status`: the launcher's live answer when it is reachable, otherwise only what Control
/// can read from disk.
pub fn control_status_json(
    data_root: &str,
    config_valid: bool,
    live: Option<&ControlLiveStatus>,
) -> Option<String> {
    fn view(bytes: &[u8]) -> Fcitx5ControlUtf8<'_> {
        Fcitx5ControlUtf8::new(bytes)
    }

    let empty = view(&[]);
    let field =
        |select: fn(&ControlLiveStatus) -> &[u8]| live.map_or(empty, |live| view(select(live)));
    let status = Fcitx5ControlStatus {
        launcher_reachable: u8::from(live.is_some()),
        launcher_state: live.map_or(0, ControlLiveStatus::launcher_state),
        engine_state: live.map_or(0, ControlLiveStatus::engine_state),
        current_input_method_id: field(|live| &live.input_method_id),
        current_input_method_name: field(|live| &live.input_method_name),
        current_input_method_native_name: field(|live| &live.input_method_native_name),
        current_input_method_short_label: field(|live| &live.input_method_short_label),
        config_valid: u8::from(config_valid),
        tsf_guard_disabled: 0,
        tsf_guard_reason: empty,
        data_root: view(data_root.as_bytes()),
        update_owner: empty,
    };
    String::from_utf8(status_json(&status)?).ok()
}

pub fn control_unreachable_status_json(data_root: &str, config_valid: bool) -> Option<String> {
    control_status_json(data_root, config_valid, None)
}

pub(super) fn push_diagnostics_check(
    output: &mut Vec<u8>,
    first: &mut bool,
    id: &[u8],
    state: &[u8],
    detail: &[u8],
    repair_action: Option<&[u8]>,
) -> Option<()> {
    if !*first {
        output.push(b',');
    }
    *first = false;
    output.push(b'{');
    push_json_string_field(output, b"\"id\"", id)?;
    output.push(b',');
    push_json_string_field(output, b"\"state\"", state)?;
    output.push(b',');
    push_json_string_field(output, b"\"detail\"", detail)?;
    output.extend_from_slice(b",\"repair_action\":");
    if let Some(repair_action) = repair_action {
        output.extend_from_slice(&json_string(repair_action)?);
    } else {
        output.extend_from_slice(b"null");
    }
    output.push(b'}');
    Some(())
}

pub(super) fn push_diagnostics_action(
    output: &mut Vec<u8>,
    first: &mut bool,
    id: &[u8],
    command: &[u8],
) -> Option<()> {
    if !*first {
        output.push(b',');
    }
    *first = false;
    output.push(b'{');
    push_json_string_field(output, b"\"id\"", id)?;
    output.extend_from_slice(b",\"kind\":\"control\",");
    push_json_string_field(output, b"\"command\"", command)?;
    output.extend_from_slice(b",\"destructive\":false}");
    Some(())
}

pub(super) fn diagnostics_plan_json(status: &Fcitx5ControlStatus) -> Option<Vec<u8>> {
    let reachable = status.launcher_reachable != 0;
    let config_valid = status.config_valid != 0;
    let tsf_guard_disabled = status.tsf_guard_disabled != 0;
    let overall = if !reachable || !config_valid {
        b"error".as_slice()
    } else if tsf_guard_disabled {
        b"warning".as_slice()
    } else {
        b"ok".as_slice()
    };
    let mut output = Vec::new();
    output.extend_from_slice(
        br#"{"format_version":1,"surface":"diagnostics","sensitive_input":false,"overall":""#,
    );
    output.extend_from_slice(overall);
    output.extend_from_slice(br#"","checks":["#);
    let mut first_check = true;
    push_diagnostics_check(
        &mut output,
        &mut first_check,
        b"launcher",
        if reachable { b"ok" } else { b"error" },
        if reachable {
            b"reachable"
        } else {
            b"unreachable"
        },
        (!reachable).then_some(b"restart_engine".as_slice()),
    )?;
    push_diagnostics_check(
        &mut output,
        &mut first_check,
        b"config",
        if config_valid { b"ok" } else { b"error" },
        if config_valid {
            b"valid"
        } else {
            b"invalid_config"
        },
        (!config_valid).then_some(b"validate_config".as_slice()),
    )?;
    push_diagnostics_check(
        &mut output,
        &mut first_check,
        b"tsf_guard",
        if tsf_guard_disabled {
            b"warning"
        } else {
            b"ok"
        },
        if tsf_guard_disabled {
            utf8_slice(status.tsf_guard_reason)?
        } else {
            b"enabled"
        },
        tsf_guard_disabled.then_some(b"reset_tsf_guard".as_slice()),
    )?;
    output.extend_from_slice(br#"],"repair":{"mode":"dry_run","result":"not_run","actions":["#);
    let mut first_action = true;
    if !reachable {
        push_diagnostics_action(
            &mut output,
            &mut first_action,
            b"restart_engine",
            b"--restart-engine",
        )?;
    }
    if !config_valid {
        push_diagnostics_action(
            &mut output,
            &mut first_action,
            b"validate_config",
            b"--validate-config",
        )?;
    }
    if tsf_guard_disabled {
        push_diagnostics_action(
            &mut output,
            &mut first_action,
            b"reset_tsf_guard",
            b"--reset-tsf-guard",
        )?;
    }
    output.extend_from_slice(b"]}}");
    Some(output)
}

pub(super) fn tsf_guard_json(status: &Fcitx5ControlTsfGuard) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    output.extend_from_slice(br#"{"format_version":1,"disabled":"#);
    output.extend_from_slice(if status.disabled != 0 {
        b"true"
    } else {
        b"false"
    });
    output.push(b',');
    push_json_string_field(&mut output, b"\"reason\"", utf8_slice(status.reason)?)?;
    output.push(b',');
    push_json_string_field(
        &mut output,
        b"\"marker_path\"",
        utf8_slice(status.marker_path)?,
    )?;
    output.push(b'}');
    Some(output)
}

pub(super) fn startup_json(enabled: bool) -> Vec<u8> {
    let mut output = Vec::new();
    output.extend_from_slice(br#"{"format_version":1,"enabled":"#);
    output.extend_from_slice(if enabled { b"true" } else { b"false" });
    output.push(b'}');
    output
}

pub(super) fn addons_json(addons: &[Fcitx5ControlAddonDescriptor]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    output.extend_from_slice(
        br#"{"format_version":1,"surface":"descriptor-inventory","typed_config":"not_available","addons":["#,
    );
    for (index, addon) in addons.iter().enumerate() {
        if index != 0 {
            output.push(b',');
        }
        output.push(b'{');
        push_json_string_field(&mut output, b"\"id\"", utf8_slice(addon.id)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"name\"", utf8_slice(addon.name)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"category\"", utf8_slice(addon.category)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"library\"", utf8_slice(addon.library)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"type\"", utf8_slice(addon.addon_type)?)?;
        output.extend_from_slice(b",\"version\":");
        let version = utf8_slice(addon.version)?;
        if version.is_empty() {
            output.extend_from_slice(b"null");
        } else {
            output.extend_from_slice(&json_string(version)?);
        }
        output.extend_from_slice(b",\"configurable\":");
        output.extend_from_slice(if addon.configurable != 0 {
            b"true"
        } else {
            b"false"
        });
        output.extend_from_slice(b",\"on_demand\":");
        output.extend_from_slice(if addon.on_demand != 0 {
            b"true"
        } else {
            b"false"
        });
        output.extend_from_slice(b",\"library_present\":");
        output.extend_from_slice(if addon.library_present != 0 {
            b"true"
        } else {
            b"false"
        });
        output.push(b'}');
    }
    output.extend_from_slice(b"]}");
    Some(output)
}

pub(super) fn push_theme_record(
    output: &mut Vec<u8>,
    theme: &Fcitx5ControlThemeRecord,
) -> Option<()> {
    output.push(b'{');
    push_json_string_field(output, b"\"id\"", utf8_slice(theme.id)?)?;
    output.push(b',');
    push_json_string_field(output, b"\"source\"", utf8_slice(theme.source)?)?;
    output.push(b',');
    push_json_string_field(output, b"\"name\"", utf8_slice(theme.name)?)?;
    output.push(b',');
    push_json_string_field(output, b"\"version\"", utf8_slice(theme.version)?)?;
    output.push(b',');
    push_json_string_field(output, b"\"license\"", utf8_slice(theme.license)?)?;
    output.push(b',');
    push_json_string_field(output, b"\"description\"", utf8_slice(theme.description)?)?;
    output.push(b'}');
    Some(())
}

pub(super) fn themes_json(themes: &[Fcitx5ControlThemeRecord]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    output.extend_from_slice(br#"{"format_version":1,"themes":["#);
    for (index, theme) in themes.iter().enumerate() {
        if index != 0 {
            output.push(b',');
        }
        push_theme_record(&mut output, theme)?;
    }
    output.extend_from_slice(b"]}");
    Some(output)
}

pub(super) fn theme_editable_fields_json(output: &mut Vec<u8>) {
    const FIELDS: &[&[u8]] = &[
        b"appearance.mode",
        b"candidate.orientation",
        b"candidate.page_size",
        b"candidate.scroll_mode",
        b"candidate.max_width_dip",
        b"candidate.scroll_cell_width_dip",
        b"candidate.opacity",
        b"candidate.preedit_mode",
        b"candidate.geometry.padding_x_dip",
        b"candidate.geometry.padding_y_dip",
        b"candidate.geometry.item_padding_x_dip",
        b"candidate.geometry.item_padding_y_dip",
        b"candidate.geometry.row_gap_dip",
        b"candidate.geometry.column_gap_dip",
        b"candidate.geometry.border_width_dip",
        b"candidate.geometry.corner_radius_dip",
        b"candidate.geometry.shadow",
        b"candidate.label.visible",
        b"candidate.label.style",
        b"candidate.label.font_scale",
        b"candidate.label.gap_dip",
        b"fonts.candidate.families",
        b"fonts.candidate.size_dip",
        b"fonts.candidate.weight",
        b"fonts.annotation.scale",
        b"candidate.colors.background",
        b"candidate.colors.border",
        b"candidate.colors.candidate_text",
        b"candidate.colors.label_text",
        b"candidate.colors.comment_text",
        b"candidate.colors.selected_background",
        b"candidate.colors.selected_candidate_text",
        b"candidate.colors.selected_label_text",
        b"candidate.colors.selected_comment_text",
    ];
    output.push(b'[');
    for (index, field) in FIELDS.iter().enumerate() {
        if index != 0 {
            output.push(b',');
        }
        output.extend_from_slice(&json_string(field).expect("static editable field is JSON-safe"));
    }
    output.push(b']');
}

pub(super) fn theme_detail_json(detail: &Fcitx5ControlThemeDetail) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    output.extend_from_slice(br#"{"format_version":1,"theme":"#);
    push_theme_record(&mut output, &detail.theme)?;
    output.extend_from_slice(b",\"has_light_branch\":");
    output.extend_from_slice(if detail.has_light_branch != 0 {
        b"true"
    } else {
        b"false"
    });
    output.extend_from_slice(b",\"has_dark_branch\":");
    output.extend_from_slice(if detail.has_dark_branch != 0 {
        b"true"
    } else {
        b"false"
    });
    output.extend_from_slice(b",\"editable_fields\":");
    theme_editable_fields_json(&mut output);
    output.extend_from_slice(
        br#","security":{"script_allowed":false,"network_allowed":false,"unknown_fields":"reject","path_scope":"theme-directory"}}"#,
    );
    Some(output)
}

pub(super) fn packages_list_json(list: &Fcitx5ControlPackagesList) -> Option<Vec<u8>> {
    let packages = list.packages;
    let mut output = Vec::new();
    output.extend_from_slice(br#"{"format_version":1,"repository_available":"#);
    output.extend_from_slice(if list.repository_available != 0 {
        b"true"
    } else {
        b"false"
    });
    output.extend_from_slice(b",\"repository_error\":");
    let repository_error = utf8_slice(list.repository_error)?;
    if repository_error.is_empty() {
        output.extend_from_slice(b"null");
    } else {
        output.extend_from_slice(&json_string(repository_error)?);
    }
    output.extend_from_slice(b",\"packages\":[");
    for (index, package) in packages.iter().enumerate() {
        if index != 0 {
            output.push(b',');
        }
        output.push(b'{');
        push_json_string_field(&mut output, b"\"id\"", utf8_slice(package.id)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"title\"", utf8_slice(package.title)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"summary\"", utf8_slice(package.summary)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"type\"", utf8_slice(package.package_type)?)?;
        output.extend_from_slice(b",\"available_version\":");
        let available = utf8_slice(package.available_version)?;
        if available.is_empty() {
            output.extend_from_slice(b"null");
        } else {
            output.extend_from_slice(&json_string(available)?);
        }
        output.extend_from_slice(b",\"installed_version\":");
        let installed = utf8_slice(package.installed_version)?;
        if installed.is_empty() {
            output.extend_from_slice(b"null");
        } else {
            output.extend_from_slice(&json_string(installed)?);
        }
        output.extend_from_slice(b",\"state\":");
        let state = utf8_slice(package.state)?;
        if state.is_empty() {
            output.extend_from_slice(b"null");
        } else {
            output.extend_from_slice(&json_string(state)?);
        }
        output.extend_from_slice(b",\"update_available\":");
        output.extend_from_slice(if package.update_available != 0 {
            b"true"
        } else {
            b"false"
        });
        output.push(b'}');
    }
    output.extend_from_slice(b"]}");
    Some(output)
}

pub(super) fn push_json_nullable_string(
    output: &mut Vec<u8>,
    name: &[u8],
    value: Fcitx5ControlUtf8<'_>,
) -> Option<()> {
    output.extend_from_slice(name);
    output.push(b':');
    let value = utf8_slice(value)?;
    if value.is_empty() {
        output.extend_from_slice(b"null");
    } else {
        output.extend_from_slice(&json_string(value)?);
    }
    Some(())
}

pub(super) fn push_json_raw_field(
    output: &mut Vec<u8>,
    name: &[u8],
    value: Fcitx5ControlUtf8,
) -> Option<()> {
    output.extend_from_slice(name);
    output.push(b':');
    let value = utf8_slice(value)?;
    if value.is_empty() {
        return None;
    }
    output.extend_from_slice(value);
    Some(())
}

pub(super) fn string_array_json(values: &[Fcitx5ControlUtf8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    output.push(b'[');
    for (index, value) in values.iter().enumerate() {
        if index != 0 {
            output.push(b',');
        }
        output.extend_from_slice(&json_string(utf8_slice(*value)?)?);
    }
    output.push(b']');
    Some(output)
}

pub(super) fn package_dependencies_json(
    dependencies: &[Fcitx5ControlPackageDependency],
) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    output.push(b'[');
    for (index, dependency) in dependencies.iter().enumerate() {
        if index != 0 {
            output.push(b',');
        }
        output.extend_from_slice(b"{");
        push_json_string_field(&mut output, b"\"id\"", utf8_slice(dependency.id)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"version\"", utf8_slice(dependency.version)?)?;
        output.push(b'}');
    }
    output.push(b']');
    Some(output)
}

pub(super) fn config_surfaces_json(
    owner: Fcitx5ControlUtf8,
    kinds: &[Fcitx5ControlUtf8],
) -> Option<Vec<u8>> {
    let owner = utf8_slice(owner)?;
    let mut output = Vec::new();
    output.push(b'[');
    for (index, kind) in kinds.iter().enumerate() {
        if index != 0 {
            output.push(b',');
        }
        output.extend_from_slice(b"{");
        push_json_string_field(&mut output, b"\"kind\"", utf8_slice(*kind)?)?;
        output.push(b',');
        push_json_string_field(&mut output, b"\"owner\"", owner)?;
        output.extend_from_slice(br#","schema":"generic-fcitx-config-v1"}"#);
    }
    output.push(b']');
    Some(output)
}
