#![forbid(unsafe_code)]

mod app_update;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fcitx5_config_core::{CommitFault, ConfigCore, ConfigEdit, FileStore};
use fcitx5_control_core::{
    control_addons_list_json, control_config_reset, control_diagnostics_plan_for_path,
    control_input_method_id_valid, control_install_root, control_package_detail_json,
    control_packages_list_json, control_repository_default_base_url,
    control_repository_metadata_url, control_schema_json, control_startup_json,
    control_startup_query, control_startup_set, control_status_json, control_theme_check,
    control_theme_convert, control_theme_detail_json, control_theme_import,
    control_themes_list_json, control_tsf_guard_json, control_tsf_guard_reset, control_usage_text,
    ControlLiveStatus,
};
use fcitx5_package_core::{
    DownloaderRepositoryTransport, PackageCoreFacade, PackageId, PackageInstallRequest,
    PackageLifecycleState, PackageRepairVerification, RepositoryRefreshRequest,
};
use fcitx5_process_execution_core::run_process_bounded;
use fcitx5_protocol_core::{
    decode_frame, decode_launcher_response, encode_launcher_request, LauncherCommand,
    LauncherRequest, LauncherResponse, Metadata, Status, MAX_CONTROL_FRAME_SIZE,
};
use fcitx5_windows_common_core::{
    broadcast_visual_config_changed, current_runtime_generation_for_current_process,
    default_fcitx5_data_root_for_current_process, next_launcher_request_id,
    CurrentUserRuntimeIdentity, NamedEvent, SingleInstance, VerifiedPipeClient,
};

enum Command {
    Version,
    Schema,
    Status,
    DiagnosticsPlan,
    GetStartup,
    SetStartup(bool),
    GetTsfGuard,
    ResetTsfGuard,
    PackagesList,
    PackagesDetail(String),
    ThemesList,
    ThemesDetail(String),
    AddonsList,
    Validate(PathBuf),
    Apply(PathBuf),
    ResetConfig,
    ThemesImport(PathBuf),
    ThemesCheck(PathBuf),
    ThemesConvert(PathBuf),
    GetInputMethods,
    SetInputMethod(String),
    RestartEngine,
    Shutdown,
    RetireGenerations,
    PackagesRefresh(Option<String>),
    PackagesInstall(String),
    PackagesUpdate(String),
    PackagesState(String, PackageLifecycleState),
    PackagesRemove(String),
    PackagesRepair,
    AppUpdate(app_update::AppUpdateCommand),
}

struct Failure {
    code: u8,
    message: String,
}

impl Failure {
    fn launcher(message: impl Into<String>) -> Self {
        Self {
            code: 4,
            message: message.into(),
        }
    }

    fn package(message: impl Into<String>) -> Self {
        Self {
            code: 6,
            message: message.into(),
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { code: 2, message }
    }
}

impl From<&'static str> for Failure {
    fn from(message: &'static str) -> Self {
        Self {
            code: 2,
            message: message.to_owned(),
        }
    }
}

fn text_argument(arguments: &[OsString], index: usize) -> Result<String, ()> {
    arguments
        .get(index)
        .and_then(|argument| argument.to_str())
        .filter(|argument| !argument.is_empty() && !argument.starts_with('-'))
        .map(str::to_owned)
        .ok_or(())
}

fn package_id_argument(arguments: &[OsString], index: usize) -> Result<String, ()> {
    let id = text_argument(arguments, index)?;
    PackageId::parse(&id).map_err(|_| ())?;
    Ok(id)
}

fn parse() -> Result<(PathBuf, Command), ()> {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut data_root = default_fcitx5_data_root_for_current_process().ok_or(())?;
    let mut command = None;
    let mut index = 0;
    while index < arguments.len() {
        match arguments[index].to_str() {
            Some("--version") if command.is_none() => {
                command = Some(Command::Version);
                index += 1;
            }
            Some("--data-root") => {
                data_root = arguments.get(index + 1).map(PathBuf::from).ok_or(())?;
                index += 2;
            }
            Some("--schema") if command.is_none() => {
                command = Some(Command::Schema);
                index += 1;
            }
            Some("--status") if command.is_none() => {
                command = Some(Command::Status);
                index += 1;
            }
            Some("--diagnostics-plan") if command.is_none() => {
                command = Some(Command::DiagnosticsPlan);
                index += 1;
            }
            Some("--get-startup") if command.is_none() => {
                command = Some(Command::GetStartup);
                index += 1;
            }
            Some("--set-startup") if command.is_none() => {
                let enabled = match arguments
                    .get(index + 1)
                    .and_then(|argument| argument.to_str())
                {
                    Some("enabled") => true,
                    Some("disabled") => false,
                    _ => return Err(()),
                };
                command = Some(Command::SetStartup(enabled));
                index += 2;
            }
            Some("--get-tsf-guard") if command.is_none() => {
                command = Some(Command::GetTsfGuard);
                index += 1;
            }
            Some("--reset-tsf-guard") if command.is_none() => {
                command = Some(Command::ResetTsfGuard);
                index += 1;
            }
            Some("--packages-list") if command.is_none() => {
                command = Some(Command::PackagesList);
                index += 1;
            }
            Some("--packages-detail") if command.is_none() => {
                command = Some(Command::PackagesDetail(text_argument(
                    &arguments,
                    index + 1,
                )?));
                index += 2;
            }
            Some("--themes-list") if command.is_none() => {
                command = Some(Command::ThemesList);
                index += 1;
            }
            Some("--themes-detail") if command.is_none() => {
                command = Some(Command::ThemesDetail(text_argument(&arguments, index + 1)?));
                index += 2;
            }
            Some("--addons-list") if command.is_none() => {
                command = Some(Command::AddonsList);
                index += 1;
            }
            Some("--validate-config") if command.is_none() => {
                command = Some(Command::Validate(
                    arguments.get(index + 1).map(PathBuf::from).ok_or(())?,
                ));
                index += 2;
            }
            Some("--apply-config") if command.is_none() => {
                command = Some(Command::Apply(
                    arguments.get(index + 1).map(PathBuf::from).ok_or(())?,
                ));
                index += 2;
            }
            Some("--reset-config") if command.is_none() => {
                command = Some(Command::ResetConfig);
                index += 1;
            }
            Some("--themes-import") if command.is_none() => {
                command = Some(Command::ThemesImport(PathBuf::from(text_argument(
                    &arguments,
                    index + 1,
                )?)));
                index += 2;
            }
            Some("--themes-check") if command.is_none() => {
                command = Some(Command::ThemesCheck(PathBuf::from(text_argument(
                    &arguments,
                    index + 1,
                )?)));
                index += 2;
            }
            Some("--themes-convert") if command.is_none() => {
                command = Some(Command::ThemesConvert(PathBuf::from(text_argument(
                    &arguments,
                    index + 1,
                )?)));
                index += 2;
            }
            Some("--get-input-methods") if command.is_none() => {
                command = Some(Command::GetInputMethods);
                index += 1;
            }
            Some("--set-input-method") if command.is_none() => {
                let id = text_argument(&arguments, index + 1)?;
                if !control_input_method_id_valid(&id) {
                    return Err(());
                }
                command = Some(Command::SetInputMethod(id));
                index += 2;
            }
            Some("--restart-engine") if command.is_none() => {
                command = Some(Command::RestartEngine);
                index += 1;
            }
            Some("--shutdown") if command.is_none() => {
                command = Some(Command::Shutdown);
                index += 1;
            }
            Some("--retire-generations") if command.is_none() => {
                command = Some(Command::RetireGenerations);
                index += 1;
            }
            Some("--packages-refresh") if command.is_none() => {
                let base = arguments
                    .get(index + 1)
                    .filter(|argument| !argument.to_string_lossy().starts_with('-'))
                    .map(|argument| argument.to_string_lossy().into_owned());
                index += usize::from(base.is_some()) + 1;
                command = Some(Command::PackagesRefresh(base));
            }
            Some("--packages-install") if command.is_none() => {
                command = Some(Command::PackagesInstall(package_id_argument(
                    &arguments,
                    index + 1,
                )?));
                index += 2;
            }
            Some("--packages-update") if command.is_none() => {
                command = Some(Command::PackagesUpdate(package_id_argument(
                    &arguments,
                    index + 1,
                )?));
                index += 2;
            }
            Some("--packages-state") if command.is_none() => {
                let id = package_id_argument(&arguments, index + 1)?;
                let state = match text_argument(&arguments, index + 2)?.as_str() {
                    "enabled" => PackageLifecycleState::Enabled,
                    "disabled" => PackageLifecycleState::Disabled,
                    _ => return Err(()),
                };
                command = Some(Command::PackagesState(id, state));
                index += 3;
            }
            Some("--packages-remove") if command.is_none() => {
                command = Some(Command::PackagesRemove(package_id_argument(
                    &arguments,
                    index + 1,
                )?));
                index += 2;
            }
            Some("--packages-repair") if command.is_none() => {
                command = Some(Command::PackagesRepair);
                index += 1;
            }
            Some("--app-update-status") if command.is_none() => {
                command = Some(Command::AppUpdate(app_update::AppUpdateCommand::Status));
                index += 1;
            }
            Some("--app-update-check") if command.is_none() => {
                command = Some(Command::AppUpdate(app_update::AppUpdateCommand::Check));
                index += 1;
            }
            Some("--app-update-install") if command.is_none() => {
                command = Some(Command::AppUpdate(app_update::AppUpdateCommand::Install));
                index += 1;
            }
            Some("--app-update-auto") if command.is_none() => {
                command = Some(Command::AppUpdate(app_update::AppUpdateCommand::Auto));
                index += 1;
            }
            Some("--app-update-set") if command.is_none() => {
                let switch =
                    app_update::AppUpdateSwitch::parse(&text_argument(&arguments, index + 1)?)
                        .ok_or(())?;
                let value = match text_argument(&arguments, index + 2)?.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(()),
                };
                command = Some(Command::AppUpdate(app_update::AppUpdateCommand::Set(
                    switch, value,
                )));
                index += 3;
            }
            _ => return Err(()),
        }
    }
    Ok((data_root, command.ok_or(())?))
}

fn repository_now_seconds() -> Result<u64, Failure> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| Failure::package("repository clock is unavailable"))
}

/// The launcher executables this Control accepts as the pipe server, most likely first. The
/// runtime generation copy runs for installed builds, while the portable "Start Fcitx5" entry
/// starts the top-level `bin` copy even after the generation has been materialized.
fn launcher_paths() -> Result<Vec<PathBuf>, Failure> {
    let executable =
        std::env::current_exe().map_err(|_| Failure::launcher("launcher unavailable"))?;
    let directory = executable
        .parent()
        .ok_or_else(|| Failure::launcher("launcher unavailable"))?;
    let generation = current_runtime_generation_for_current_process();
    let install_root = control_install_root().map_err(Failure::launcher)?;
    let generation_launcher = install_root
        .join("runtime")
        .join(generation)
        .join("bin")
        .join("fcitx5-launcher.exe");
    let mut paths = Vec::with_capacity(3);
    for path in [
        generation_launcher,
        directory.join("fcitx5-launcher.exe"),
        install_root.join("bin").join("fcitx5-launcher.exe"),
    ] {
        if path.is_file() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        paths.push(directory.join("fcitx5-launcher.exe"));
    }
    Ok(paths)
}

/// The launcher's answer to a status request, or `None` when no launcher of this
/// generation answers.
fn launcher_live_status() -> Option<ControlLiveStatus> {
    let response = launcher_transact(LauncherCommand::Status).ok()?;
    Some(ControlLiveStatus {
        launcher_state: response.launcher_state,
        engine_state: response.engine_state,
        input_method_id: response.current_input_method_id,
        input_method_name: response.current_input_method_name,
        input_method_native_name: response.current_input_method_native_name,
        input_method_short_label: response.current_input_method_short_label,
    })
}

fn launcher_command(command: LauncherCommand) -> Result<(), Failure> {
    launcher_transact(command).map(|_| ())
}

/// The launcher's `LauncherState::UserStopped`: the user stopped the input service.
const LAUNCHER_STATE_USER_STOPPED: u32 = 1;

/// How long Control waits for the launcher to accept and answer one command. The launcher
/// serves its pipe from a single loop that stops the engine synchronously: a stop waits up to
/// two seconds for the engine to exit and one more second after killing it, and a status query
/// asks the engine itself. A real engine (Rime saving its user data, for example) routinely
/// needs more than one second to exit, so a shorter wait reports a busy launcher as missing.
/// A launcher that is not running at all still fails at once, because its pipe does not exist.
const LAUNCHER_TIMEOUT: Duration = Duration::from_secs(8);

/// Whether the engine is running or may be started on demand, as opposed to unreachable or
/// stopped by the user. Package and configuration changes restart only an engine in this state,
/// so they never start an input service the user stopped.
fn engine_active() -> bool {
    launcher_transact(LauncherCommand::Status)
        .is_ok_and(|response| response.launcher_state != LAUNCHER_STATE_USER_STOPPED)
}

fn launcher_transact(command: LauncherCommand) -> Result<LauncherResponse, Failure> {
    let identity = CurrentUserRuntimeIdentity::current()
        .ok_or_else(|| Failure::launcher("launcher unavailable"))?;
    let generation = current_runtime_generation_for_current_process();
    let endpoint = identity
        .local_endpoint_name(&generation, "launcher")
        .ok_or_else(|| Failure::launcher("launcher unavailable"))?;
    let mut client = launcher_paths()?
        .iter()
        .find_map(|expected_server| {
            VerifiedPipeClient::connect_exact(
                endpoint.as_os_str(),
                expected_server,
                LAUNCHER_TIMEOUT,
            )
        })
        .ok_or_else(|| Failure::launcher("launcher unavailable"))?;
    let request_id = next_launcher_request_id();
    let request = LauncherRequest {
        metadata: Metadata {
            request_id,
            session_id: identity.session_id(),
            ..Metadata::default()
        },
        command,
    };
    let request = encode_launcher_request(&request)
        .ok_or_else(|| Failure::launcher("launcher request rejected"))?;
    let mut response = vec![0_u8; MAX_CONTROL_FRAME_SIZE];
    let response_len = client
        .transact(&request, &mut response, LAUNCHER_TIMEOUT)
        .ok_or_else(|| Failure::launcher("launcher did not respond"))?;
    let frame = decode_frame(&response[..response_len])
        .ok_or_else(|| Failure::launcher("launcher returned an invalid response"))?;
    let response = decode_launcher_response(&frame)
        .ok_or_else(|| Failure::launcher("launcher returned an invalid response"))?;
    if response.metadata.response_to != request_id
        || response.metadata.session_id != identity.session_id()
        || response.status != Status::Ok
    {
        return Err(Failure::launcher("launcher rejected the command"));
    }
    Ok(response)
}

/// How long `--retire-generations` waits for the launchers it stopped. A launcher gives its
/// engine two seconds to save user data and one more after killing it.
const RETIRE_TIMEOUT: Duration = Duration::from_secs(8);

/// Whether a launcher of `generation` runs in this session. Probing creates the singleton
/// mutex when none exists, and the probe closes it again at once.
fn launcher_running(
    identity: &CurrentUserRuntimeIdentity,
    security: &fcitx5_windows_common_core::CurrentUserSecurityAttributes,
    generation: &str,
) -> bool {
    identity
        .local_object_name(generation, "launcher")
        .and_then(|name| SingleInstance::acquire(&name, security).ok())
        .is_some_and(|instance| !instance.is_primary())
}

/// Generation directory names under `runtime`, other than `current`.
fn other_generations(runtime: &std::path::Path, current: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(runtime) else {
        return Vec::new();
    };
    let mut generations = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().to_str().map(ToOwned::to_owned))
        .filter(|name| {
            name != current
                && !name.is_empty()
                && name.len() <= 32
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        })
        .collect::<Vec<_>>();
    generations.sort();
    generations
}

/// Whether Setup moved a running copy of `generation` aside: it renames the launcher and the
/// engine it cannot overwrite to `pending-delete\<time>\runtime\<generation>\bin`. That
/// copy keeps running from there, and Settings and the TSF DLL accept only the engine at
/// `runtime\<generation>\bin`, so they no longer reach it.
fn generation_moved_aside(root: &std::path::Path, generation: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(root.join("pending-delete")) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let bin = entry.path().join("runtime").join(generation).join("bin");
        bin.join("fcitx5-launcher.exe").is_file() || bin.join("fcitx5-engine.exe").is_file()
    })
}

/// The generations whose launchers an update stops: every one except the current, and the
/// current one too when Setup reinstalled it under a running copy.
fn generations_to_retire(root: &std::path::Path, current: &str) -> Vec<String> {
    let mut generations = other_generations(&root.join("runtime"), current);
    if !current.is_empty() && generation_moved_aside(root, current) {
        generations.push(current.to_owned());
    }
    generations
}

/// Stops the launchers of every runtime generation except the current one, after an update
/// has published a new generation. Each launcher stops its engine the normal way, so user
/// data is saved, and hosts that still have the old TSF DLL loaded reconnect to the current
/// generation on their next key. Waits until they are gone so the old generation can be
/// removed afterwards. Reinstalling the version that runs moves its running files aside;
/// that launcher is stopped as well, so the one Setup starts next runs the installed files.
fn retire_generations() -> Result<(), Failure> {
    let identity = CurrentUserRuntimeIdentity::current()
        .ok_or_else(|| Failure::launcher("launcher unavailable"))?;
    let security = identity
        .security_attributes()
        .ok_or_else(|| Failure::launcher("launcher unavailable"))?;
    let current = current_runtime_generation_for_current_process();
    let root = control_install_root().map_err(Failure::launcher)?;
    let mut stopping = Vec::new();
    for generation in generations_to_retire(&root, &current) {
        if !launcher_running(&identity, &security, &generation) {
            continue;
        }
        let Some(name) = identity.local_object_name(&generation, "launcher-stop") else {
            continue;
        };
        if let Ok(stop) = NamedEvent::create(&name, &security) {
            if stop.signal().is_ok() {
                stopping.push((generation, stop));
            }
        }
    }
    let deadline = std::time::Instant::now() + RETIRE_TIMEOUT;
    while stopping
        .iter()
        .any(|(generation, _)| launcher_running(&identity, &security, generation))
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    let still_running = stopping
        .iter()
        .filter(|(generation, _)| launcher_running(&identity, &security, generation))
        .map(|(generation, _)| format!("\"{generation}\""))
        .collect::<Vec<_>>();
    let retired = stopping
        .iter()
        .map(|(generation, _)| format!("\"{generation}\""))
        .collect::<Vec<_>>();
    println!(
        "{{\"current\":\"{current}\",\"retired\":[{}],\"still_running\":[{}]}}",
        retired.join(","),
        still_running.join(",")
    );
    if still_running.is_empty() {
        Ok(())
    } else {
        Err(Failure::launcher("an old launcher did not stop"))
    }
}

/// Stops the engine and starts it again. The launcher records the stop before it answers, so
/// a stop that fails on the way back may still have taken effect: the engine is resumed and
/// started regardless, and the first failure is reported only afterwards, so a failed restart
/// never leaves the input service stopped.
fn restart_engine() -> Result<(), Failure> {
    restart_with(launcher_command)
}

fn restart_with(
    mut send: impl FnMut(LauncherCommand) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let stopped = send(LauncherCommand::UserStop);
    let resumed = resume_with(send);
    stopped.and(resumed)
}

/// Resumes and starts an engine stopped with `UserStop`. Both commands are sent even when
/// the first fails; the first failure is returned.
fn resume_with(
    mut send: impl FnMut(LauncherCommand) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let resumed = send(LauncherCommand::Resume);
    let started = send(LauncherCommand::StartDemand);
    resumed.and(started)
}

fn request_engine_reload() {
    if engine_active() && restart_engine().is_err() {
        eprintln!("warning: package change is saved; restart the input service to activate it");
    }
}

/// Runs a package change that deletes files the engine may have loaded. Windows
/// cannot delete a DLL that a running process has mapped, so the engine is stopped first and
/// started again afterwards whether or not the change succeeded.
fn with_engine_stopped(change: impl FnOnce() -> Result<(), Failure>) -> Result<(), Failure> {
    let running = engine_active();
    if running {
        if let Err(error) = launcher_command(LauncherCommand::UserStop) {
            // The stop may have been applied before the answer was lost.
            let _ = resume_with(launcher_command);
            return Err(error);
        }
    }
    let result = change();
    if running && resume_with(launcher_command).is_err() {
        eprintln!("warning: restart the input service to finish the package change");
    }
    result
}

fn restart_engine_if_running() -> Result<(), Failure> {
    if !engine_active() {
        return Ok(());
    }
    restart_engine()
}

fn run_engine_management(arguments: &[OsString]) -> Result<String, Failure> {
    let launcher_reachable = launcher_command(LauncherCommand::Status).is_ok();
    if launcher_reachable {
        if let Err(error) = launcher_command(LauncherCommand::UserStop) {
            let _ = resume_with(launcher_command);
            return Err(error);
        }
    }
    let executable = std::env::current_exe()
        .map_err(|_| Failure::launcher("engine unavailable"))?
        .parent()
        .ok_or_else(|| Failure::launcher("engine unavailable"))?
        .join("fcitx5-engine.exe");
    let result = run_process_bounded(&executable, arguments, 120_000, 2 * 1024 * 1024)
        .map_err(|_| Failure::launcher("engine management failed"));
    let restored = !launcher_reachable
        || (launcher_command(LauncherCommand::Resume).is_ok()
            && launcher_command(LauncherCommand::StartDemand).is_ok());
    let result = result?;
    if !result.success || !restored {
        return Err(Failure::launcher("engine management failed"));
    }
    Ok(result.output)
}

fn package_facade(data_root: &std::path::Path) -> Result<PackageCoreFacade, Failure> {
    let install_root = control_install_root().map_err(Failure::package)?;
    let architecture = if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x64"
    };
    Ok(PackageCoreFacade::new(
        install_root,
        data_root.to_owned(),
        architecture,
    ))
}

fn package_transport(
    data_root: &std::path::Path,
) -> Result<DownloaderRepositoryTransport, Failure> {
    let downloader = std::env::current_exe()
        .map_err(|_| Failure::package("downloader unavailable"))?
        .parent()
        .map(|directory| directory.join("fcitx5-downloader.exe"))
        .ok_or_else(|| Failure::package("downloader unavailable"))?;
    Ok(DownloaderRepositoryTransport::new(
        downloader,
        data_root.join("packages").join("control-downloads"),
    ))
}

fn refresh_packages(data_root: &std::path::Path, base_url: Option<String>) -> Result<(), Failure> {
    let base_url = base_url.unwrap_or_else(control_repository_default_base_url);
    let index_url =
        control_repository_metadata_url(&base_url, "index.json").map_err(Failure::package)?;
    let signature_url =
        control_repository_metadata_url(&base_url, "index.sig.json").map_err(Failure::package)?;
    let facade = package_facade(data_root)?;
    let mut transport = package_transport(data_root)?;
    facade
        .refresh_repository(
            RepositoryRefreshRequest {
                index_url: &index_url,
                signature_url: &signature_url,
                repository_id: "fcitx5-windows-next",
                channel: option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or("stable"),
                mirror_id: "official",
                now_seconds: repository_now_seconds()?,
            },
            &mut transport,
        )
        .map_err(|error| Failure::package(format!("{}: {error}", error.code())))?;
    println!(
        "{}",
        control_packages_list_json(data_root).map_err(Failure::package)?
    );
    Ok(())
}

fn install_or_update_package(data_root: &std::path::Path, id: &str) -> Result<(), Failure> {
    let facade = package_facade(data_root)?;
    let mut transport = package_transport(data_root)?;
    let result = facade
        .install_or_update(
            "fcitx5-windows-next",
            option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or("stable"),
            "official",
            repository_now_seconds()?,
            PackageInstallRequest {
                requested_ids: &[id],
                transaction_id: id,
            },
            &mut transport,
        )
        .map_err(|error| Failure::package(format!("{}: {error}", error.code())))?;
    // The engine may still have the replaced versions loaded; restarting it around the
    // cleanup also loads the new ones. If it cannot be stopped, the old versions stay until
    // the next update.
    if with_engine_stopped(|| {
        facade.prune_replaced_versions(&result);
        Ok(())
    })
    .is_err()
    {
        eprintln!("warning: package change is saved; restart the input service to activate it");
    }
    println!(
        "{}",
        control_packages_list_json(data_root).map_err(Failure::package)?
    );
    Ok(())
}

/// The product version this build was released as.
fn product_version() -> &'static str {
    option_env!("FCITX_WINDOWS_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn release_channel() -> &'static str {
    option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or("stable")
}

fn run(data_root: PathBuf, command: Command) -> Result<(), Failure> {
    match command {
        Command::Version => println!("{}", product_version()),
        Command::AppUpdate(command) => {
            let output = app_update::run(&data_root, command).map_err(Failure::package)?;
            if !output.is_empty() {
                println!("{output}");
            }
        }
        Command::Schema => println!("{}", control_schema_json()),
        Command::Status => {
            let store = FileStore::new();
            let config_path = data_root.join("config.toml");
            let config_valid = ConfigCore::load_or_defaults(&store, &config_path)
                .and_then(|core| core.validate())
                .is_ok();
            let root = data_root.to_string_lossy();
            let live = launcher_live_status();
            let status = control_status_json(&root, config_valid, live.as_ref())
                .ok_or_else(|| "cannot format control status".to_owned())?;
            println!("{status}");
        }
        Command::DiagnosticsPlan => {
            let store = FileStore::new();
            let config_path = data_root.join("config.toml");
            let config_valid = ConfigCore::load_or_defaults(&store, &config_path)
                .and_then(|core| core.validate())
                .is_ok();
            let live = launcher_live_status();
            let plan = control_diagnostics_plan_for_path(&data_root, config_valid, live.as_ref())
                .ok_or_else(|| "cannot format diagnostics plan".to_owned())?;
            println!("{plan}");
        }
        Command::GetStartup => println!("{}", control_startup_json(control_startup_query()?)),
        Command::SetStartup(enabled) => control_startup_set(enabled)?,
        Command::GetTsfGuard => println!("{}", control_tsf_guard_json(&data_root)?),
        Command::ResetTsfGuard => {
            control_tsf_guard_reset(&data_root)?;
            println!("{{\"format_version\":1,\"tsf_guard\":\"enabled\"}}");
        }
        Command::PackagesList => println!("{}", control_packages_list_json(&data_root)?),
        Command::PackagesDetail(id) => {
            println!("{}", control_package_detail_json(&data_root, &id)?)
        }
        Command::ThemesList => println!("{}", control_themes_list_json(&data_root)?),
        Command::ThemesDetail(id) => println!("{}", control_theme_detail_json(&data_root, &id)?),
        Command::AddonsList => println!("{}", control_addons_list_json()?),
        Command::ResetConfig => {
            control_config_reset(&data_root)?;
            broadcast_visual_config_changed();
        }
        Command::ThemesImport(path) => println!("{}", control_theme_import(&data_root, &path)?),
        Command::ThemesConvert(path) => print!("{}", control_theme_convert(&data_root, &path)?),
        Command::ThemesCheck(path) => {
            let (report, usable) = control_theme_check(&path)?;
            print!("{report}");
            if !usable {
                return Err("theme is not usable".into());
            }
        }
        Command::Validate(source) => {
            let store = FileStore::new();
            let mut core = ConfigCore::compiled_defaults();
            core.import_from_path(&store, &source)
                .and_then(|()| core.validate())
                .map_err(|error| error.to_string())?;
        }
        Command::Apply(source) => {
            let store = FileStore::new();
            let config_path = data_root.join("config.toml");
            let mut core = ConfigCore::load_or_defaults(&store, &config_path)
                .map_err(|error| error.to_string())?;
            core.import_from_path(&store, &source)
                .and_then(|()| core.apply(&store, &config_path, CommitFault::None))
                .map_err(|error| error.to_string())?;
            broadcast_visual_config_changed();
        }
        Command::GetInputMethods => print!(
            "{}",
            run_engine_management(&[OsString::from("--list-input-methods")])?
        ),
        Command::SetInputMethod(id) => {
            // config.toml owns the enabled list and the default; the engine
            // rebuilds its input method group from it when it restarts.
            let store = FileStore::new();
            let config_path = data_root.join("config.toml");
            let mut core = ConfigCore::load_or_defaults(&store, &config_path)
                .map_err(|error| error.to_string())?;
            let mut enabled = core.preview().input_methods().enabled().to_vec();
            if !enabled.contains(&id) {
                enabled.push(id.clone());
            }
            core.set(ConfigEdit::InputMethods {
                enabled,
                default: id,
            });
            core.apply(&store, &config_path, CommitFault::None)
                .map_err(|error| error.to_string())?;
            restart_engine_if_running()?;
        }
        Command::RestartEngine => restart_engine()?,
        Command::Shutdown => launcher_command(LauncherCommand::Shutdown)?,
        Command::RetireGenerations => retire_generations()?,
        Command::PackagesRefresh(base_url) => refresh_packages(&data_root, base_url)?,
        Command::PackagesInstall(id) | Command::PackagesUpdate(id) => {
            install_or_update_package(&data_root, &id)?
        }
        Command::PackagesState(id, state) => {
            package_facade(&data_root)?
                .set_package_state(&id, state)
                .map_err(|error| Failure::package(format!("{}: {error}", error.code())))?;
            request_engine_reload();
        }
        Command::PackagesRemove(id) => {
            let facade = package_facade(&data_root)?;
            with_engine_stopped(|| {
                facade
                    .remove_package(&id)
                    .map_err(|error| Failure::package(format!("{}: {error}", error.code())))
            })?;
            println!(
                "{}",
                control_packages_list_json(&data_root).map_err(Failure::package)?
            );
        }
        Command::PackagesRepair => {
            let facade = package_facade(&data_root)?;
            let repository_sequence_state = facade
                .repair_repository_sequence(
                    option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or("stable"),
                )
                .map_err(|error| Failure::package(format!("{}: {error}", error.code())))?;
            let report = facade
                .repair()
                .map_err(|error| Failure::package(format!("{}: {error}", error.code())))?;
            if !matches!(report.verification(), PackageRepairVerification::Verified) {
                return Err(Failure::package(
                    "repair_failed: installed package verification failed",
                ));
            }
            println!(
                "{{\"format_version\":1,\"repair\":\"verified\",\"repository_sequence_state\":\"{repository_sequence_state}\"}}"
            );
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let Ok((data_root, command)) = parse() else {
        eprint!("{}", control_usage_text());
        return ExitCode::from(2);
    };
    match run(data_root, command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", error.message);
            ExitCode::from(error.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(
        failing: LauncherCommand,
        log: &mut Vec<LauncherCommand>,
    ) -> impl FnMut(LauncherCommand) -> Result<(), Failure> + '_ {
        move |command| {
            log.push(command);
            if command == failing {
                Err(Failure::launcher(format!("{command:?} failed")))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn restart_sends_stop_resume_and_start() {
        let mut log = Vec::new();
        assert!(restart_with(record(LauncherCommand::Shutdown, &mut log)).is_ok());
        assert_eq!(
            log,
            [
                LauncherCommand::UserStop,
                LauncherCommand::Resume,
                LauncherCommand::StartDemand
            ]
        );
    }

    #[test]
    fn restart_resumes_even_when_the_stop_answer_is_lost() {
        let mut log = Vec::new();
        let error = restart_with(record(LauncherCommand::UserStop, &mut log))
            .expect_err("a failed stop is still reported");
        assert_eq!(error.message, "UserStop failed");
        assert_eq!(
            log,
            [
                LauncherCommand::UserStop,
                LauncherCommand::Resume,
                LauncherCommand::StartDemand
            ]
        );
    }

    #[test]
    fn resume_still_starts_when_resume_fails() {
        let mut log = Vec::new();
        let error = resume_with(record(LauncherCommand::Resume, &mut log))
            .expect_err("a failed resume is reported");
        assert_eq!(error.message, "Resume failed");
        assert_eq!(log, [LauncherCommand::Resume, LauncherCommand::StartDemand]);
    }

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "fcitx5-control-retire-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("runtime").join("aaa")).unwrap();
        std::fs::create_dir_all(root.join("runtime").join("bbb")).unwrap();
        root
    }

    #[test]
    fn an_update_retires_only_older_generations() {
        let root = scratch("update");
        assert_eq!(generations_to_retire(&root, "bbb"), ["aaa"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_reinstall_also_retires_the_running_copy_that_was_moved_aside() {
        let root = scratch("reinstall");
        let moved = root
            .join("pending-delete")
            .join("20261228102235")
            .join("runtime")
            .join("bbb")
            .join("bin");
        std::fs::create_dir_all(&moved).unwrap();
        // Only libraries moved: no launcher or engine of this generation runs from there.
        std::fs::write(moved.join("libFcitx5Core.dll"), b"").unwrap();
        assert_eq!(generations_to_retire(&root, "bbb"), ["aaa"]);
        std::fs::write(moved.join("fcitx5-engine.exe"), b"").unwrap();
        assert_eq!(generations_to_retire(&root, "bbb"), ["aaa", "bbb"]);
        // Another generation moved aside says nothing about the current one.
        assert_eq!(generations_to_retire(&root, "aaa"), ["bbb"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn launcher_wait_outlasts_a_synchronous_engine_stop() {
        // The launcher waits 2 s for the engine to exit and 1 s more after killing it.
        assert!(LAUNCHER_TIMEOUT > Duration::from_secs(3));
    }
}
