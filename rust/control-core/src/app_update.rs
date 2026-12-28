#![forbid(unsafe_code)]

//! `fcitx5-control --app-update-*`: checks the project's releases, downloads
//! the installer the signed release manifest pins, and starts it silently.
//! Setup asks Windows for administrator rights once; the live update path
//! then swaps the runtime generation without closing the input method.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use fcitx5_package_core::app_update::{
    newest_update, parse_release_listing, release_file_url, release_listing_url,
    release_manifest_name, release_signature_name, verify_release_manifest, AppUpdateSettings,
    AppUpdateState, ReleaseVersion, MAX_LISTING_BYTES,
};
use fcitx5_package_core::{read_trusted_keyring, update, HexDigest32};

const SETTINGS_FILE: &str = "app-update.txt";
const STATE_FILE: &str = "app-update-state.txt";
const UPDATE_DIRECTORY: &str = "updates";
const LOCK_FILE: &str = ".lock";
const INSTALL_LOG: &str = "install.log";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ERROR_ELEVATION_REQUIRED: i32 = 740;

pub(crate) enum AppUpdateCommand {
    Status,
    Set(AppUpdateSwitch, bool),
    Check,
    Install,
    Auto,
}

#[derive(Clone, Copy)]
pub(crate) enum AppUpdateSwitch {
    Automatic,
    Prereleases,
}

impl AppUpdateSwitch {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "automatic" => Some(Self::Automatic),
            "prereleases" => Some(Self::Prereleases),
            _ => None,
        }
    }
}

struct Context {
    data_root: PathBuf,
    install_root: PathBuf,
    tools: PathBuf,
    current: Option<ReleaseVersion>,
    channel: &'static str,
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

impl Context {
    fn new(data_root: &Path) -> Result<Self, String> {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let tools = executable
            .parent()
            .ok_or("executable has no directory")?
            .to_owned();
        Ok(Self {
            data_root: data_root.to_owned(),
            install_root: crate::control_install_root()?,
            tools,
            current: ReleaseVersion::parse(crate::product_version()),
            channel: crate::release_channel(),
        })
    }

    fn update_directory(&self) -> PathBuf {
        self.data_root.join(UPDATE_DIRECTORY)
    }

    /// Why this installation cannot update itself, if it cannot.
    fn unsupported_reason(&self) -> Option<&'static str> {
        if self.current.is_none() {
            return Some("version");
        }
        // Preview builds (nightly, beta) have no published releases yet.
        if self.channel != "stable" {
            return Some("channel");
        }
        // Portable copies have no owner file; winget, Chocolatey and managed
        // installs are updated by their own tools.
        match update::read_update_owner(&self.install_root) {
            Ok(update::Fcitx5UpdateOwner::Builtin) => None,
            Ok(update::Fcitx5UpdateOwner::Manual) => Some("portable"),
            Ok(_) => Some("managed"),
            Err(_) => Some("managed"),
        }
    }

    /// Whether a newer installation replaced the generation this copy runs
    /// from. Its launcher may still be running; its version is out of date, so
    /// it would offer the version that is already installed.
    fn superseded(&self) -> bool {
        let Some(own) = fcitx5_windows_common_core::engine_client::process_runtime_generation()
        else {
            return false;
        };
        let installed = fcitx5_windows_common_core::engine_client::module_runtime_generation(
            &self.install_root.join("bin").join("fcitx5-control.exe"),
        );
        superseded_generation(&own, installed.as_deref())
    }

    fn settings(&self) -> AppUpdateSettings {
        fs::read_to_string(self.data_root.join(SETTINGS_FILE))
            .map(|text| AppUpdateSettings::parse(&text))
            .unwrap_or_default()
    }

    fn save_settings(&self, settings: &AppUpdateSettings) -> Result<(), String> {
        write_atomically(&self.data_root.join(SETTINGS_FILE), &settings.format())
    }

    fn state(&self) -> AppUpdateState {
        let mut state = fs::read_to_string(self.data_root.join(STATE_FILE))
            .map(|text| AppUpdateState::parse(&text))
            .unwrap_or_default();
        // Once that version (or a newer one) is installed, the download is done with.
        let installed = |version: &String| {
            ReleaseVersion::parse(version)
                .zip(self.current.as_ref())
                .is_none_or(|(available, current)| &available <= current)
        };
        if state.available.as_ref().is_some_and(installed) {
            state.available = None;
            state.ready_file = None;
            state.ready_sha256 = None;
        }
        state
    }

    fn save_state(&self, state: &AppUpdateState) -> Result<(), String> {
        write_atomically(&self.data_root.join(STATE_FILE), &state.format())
    }

    fn ready_installer(&self, state: &AppUpdateState) -> Option<(PathBuf, String)> {
        let name = state.ready_file.as_ref()?;
        let sha256 = state.ready_sha256.as_ref()?;
        let path = self.update_directory().join(name);
        path.is_file().then(|| (path, sha256.clone()))
    }

    fn downloader(&self) -> PathBuf {
        self.tools.join("fcitx5-downloader.exe")
    }

    fn run_downloader(&self, arguments: &[&std::ffi::OsStr]) -> Result<(), String> {
        let output = hidden(Command::new(self.downloader()))
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|error| format!("network_error: downloader could not start: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            Err(if detail.is_empty() {
                "network_error: download failed".to_owned()
            } else {
                detail
            })
        }
    }

    /// Downloads small metadata into memory.
    fn fetch_metadata(&self, url: &str) -> Result<Vec<u8>, String> {
        let directory = self.update_directory();
        let destination = directory.join(format!("metadata-{}.download", std::process::id()));
        let _ = fs::remove_file(&destination);
        self.run_downloader(&[
            "--download-signed-metadata".as_ref(),
            url.as_ref(),
            destination.as_os_str(),
        ])?;
        let result = read_bounded(&destination, MAX_LISTING_BYTES as u64);
        let _ = fs::remove_file(&destination);
        result
    }

    /// Checks for a newer release and, when there is one, downloads its
    /// installer. Leaves the result in the state file.
    fn check_and_download(&self, state: &mut AppUpdateState) -> Result<(), String> {
        let current = self.current.as_ref().ok_or("version: unknown version")?;
        let settings = self.settings();
        let listing = self.fetch_metadata(&release_listing_url())?;
        let listing = std::str::from_utf8(&listing)
            .map_err(|_| "invalid_listing: release listing is not UTF-8".to_owned())?;
        let listed = parse_release_listing(listing).map_err(|error| error.to_string())?;
        state.last_check = now_seconds();
        let Some(release) = newest_update(current, &listed, settings.include_prereleases) else {
            state.available = None;
            state.ready_file = None;
            state.ready_sha256 = None;
            self.remove_downloads(None);
            return Ok(());
        };
        let version = release.version.clone();
        let manifest = self.fetch_metadata(&release_file_url(
            &version,
            &release_manifest_name(&version, self.channel),
        ))?;
        let signature = self.fetch_metadata(&release_file_url(
            &version,
            &release_signature_name(&version, self.channel),
        ))?;
        let signature = std::str::from_utf8(&signature)
            .map_err(|_| "invalid_signature: signature is not UTF-8".to_owned())?;
        let keys = read_trusted_keyring(self.install_root.join("security/trusted-keys.json"))
            .map_err(|error| format!("{}: {error}", error.code()))?;
        let manifest =
            verify_release_manifest(&manifest, signature, &keys).map_err(|e| e.to_string())?;
        if manifest.version != version || manifest.channel != self.channel {
            return Err("invalid_release_manifest: manifest is for another release".to_owned());
        }
        let installer = manifest
            .installer()
            .ok_or("invalid_release_manifest: release has no installer")?;
        state.available = Some(version.as_str().to_owned());
        let destination = self.update_directory().join(&installer.name);
        let already = state.ready_file.as_deref() == Some(installer.name.as_str())
            && state.ready_sha256.as_deref() == Some(installer.sha256.as_str())
            && file_matches(&destination, &installer.sha256);
        if !already {
            state.ready_file = None;
            state.ready_sha256 = None;
            self.remove_downloads(None);
            self.run_downloader(&[
                "--download".as_ref(),
                release_file_url(&version, &installer.name).as_ref(),
                installer.sha256.as_str().as_ref(),
                destination.as_os_str(),
            ])?;
            if !file_matches(&destination, &installer.sha256) {
                let _ = fs::remove_file(&destination);
                return Err("invalid_download: installer differs from the release".to_owned());
            }
        }
        state.ready_file = Some(installer.name.clone());
        state.ready_sha256 = Some(installer.sha256.as_str().to_owned());
        self.remove_downloads(Some(&installer.name));
        Ok(())
    }

    /// Removes old installers, keeping `keep`.
    fn remove_downloads(&self, keep: Option<&str>) {
        let Ok(entries) = fs::read_dir(self.update_directory()) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.ends_with(".exe") && Some(name.as_ref()) != keep {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// Starts the verified installer silently. Setup elevates itself, so
    /// Windows asks once for administrator rights.
    fn start_installer(&self, state: &mut AppUpdateState) -> Result<(), String> {
        let (path, sha256) = self
            .ready_installer(state)
            .ok_or("not_ready: no update is downloaded")?;
        let sha256 = HexDigest32::parse(&sha256).map_err(|_| "not_ready: bad hash".to_owned())?;
        // Checked again right before it runs.
        if !file_matches(&path, &sha256) {
            let _ = fs::remove_file(&path);
            state.ready_file = None;
            state.ready_sha256 = None;
            return Err("invalid_download: installer changed after download".to_owned());
        }
        let log = self.update_directory().join(INSTALL_LOG);
        let arguments = [
            "/VERYSILENT".to_owned(),
            "/SUPPRESSMSGBOXES".to_owned(),
            "/NORESTART".to_owned(),
            "/UPDATEOWNER=builtin".to_owned(),
            format!("/LOG={}", log.display()),
        ];
        state.last_install_attempt = now_seconds();
        match hidden(Command::new(&path))
            .args(&arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => Ok(()),
            // A manifest that requires elevation: let the shell ask for it.
            Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
                hidden(Command::new("cmd.exe"))
                    .arg("/d")
                    .arg("/c")
                    .arg("start")
                    .arg("")
                    .arg(&path)
                    .args(&arguments)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map(|_| ())
                    .map_err(|error| format!("install_failed: {error}"))
            }
            Err(error) => Err(format!("install_failed: {error}")),
        }
    }

    /// Settings shows the notification and installs the update when the user
    /// clicks it.
    fn show_reminder(&self, state: &AppUpdateState) -> std::io::Result<()> {
        let version = state.available.as_deref().unwrap_or_default();
        hidden(Command::new(self.tools.join("fcitx5-config.exe")))
            .args(["--update-reminder", version])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
    }

    fn lock(&self) -> Result<fs::File, String> {
        fs::create_dir_all(self.update_directory()).map_err(|error| error.to_string())?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.update_directory().join(LOCK_FILE))
            .map_err(|error| error.to_string())?;
        file.try_lock()
            .map_err(|_| "busy: another update check is running".to_owned())?;
        Ok(file)
    }

    fn status_json(&self) -> String {
        let settings = self.settings();
        let state = self.state();
        let reason = self.unsupported_reason();
        format!(
            "{{\"format_version\":1,\"supported\":{},\"reason\":{},\"current\":{},\"automatic\":{},\"include_prereleases\":{},\"last_check\":{},\"available\":{},\"ready\":{},\"last_error\":{}}}",
            reason.is_none(),
            json_option(reason),
            json_option(self.current.as_ref().map(ReleaseVersion::as_str)),
            settings.automatic,
            settings.include_prereleases,
            state.last_check,
            json_option(state.available.as_deref()),
            self.ready_installer(&state).is_some(),
            json_option(state.last_error.as_deref()),
        )
    }
}

/// `own` is out of date when the installation names another generation as
/// current. A copy outside any generation (`current`) is never out of date.
fn superseded_generation(own: &str, installed: Option<&str>) -> bool {
    own != "current" && installed.is_some_and(|installed| installed != own)
}

fn hidden(mut command: Command) -> Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn read_bounded(path: &Path, maximum: u64) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > maximum {
        return Err("invalid_listing: metadata is too large".to_owned());
    }
    Ok(bytes)
}

fn file_matches(path: &Path, sha256: &HexDigest32) -> bool {
    fs::read(path)
        .map(|bytes| fcitx5_package_core::sha256_digest(&bytes).as_str() == sha256.as_str())
        .unwrap_or(false)
}

fn write_atomically(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text).map_err(|error| error.to_string())?;
    fs::rename(&temporary, path).map_err(|error| error.to_string())
}

fn json_option(value: Option<&str>) -> String {
    match value {
        None => "null".to_owned(),
        Some(value) => {
            let mut text = String::from("\"");
            for character in value.chars() {
                match character {
                    '"' => text.push_str("\\\""),
                    '\\' => text.push_str("\\\\"),
                    character if character.is_control() => {
                        text.push_str(&format!("\\u{:04x}", u32::from(character)))
                    }
                    character => text.push(character),
                }
            }
            text.push('"');
            text
        }
    }
}

/// Runs one `--app-update-*` command and returns what to print.
pub(crate) fn run(data_root: &Path, command: AppUpdateCommand) -> Result<String, String> {
    let context = Context::new(data_root)?;
    match command {
        AppUpdateCommand::Status => Ok(context.status_json()),
        AppUpdateCommand::Set(switch, value) => {
            let mut settings = context.settings();
            match switch {
                AppUpdateSwitch::Automatic => settings.automatic = value,
                AppUpdateSwitch::Prereleases => settings.include_prereleases = value,
            }
            context.save_settings(&settings)?;
            Ok(context.status_json())
        }
        AppUpdateCommand::Check | AppUpdateCommand::Install => {
            if let Some(reason) = context.unsupported_reason() {
                return Err(format!("unsupported: {reason}"));
            }
            let _lock = context.lock()?;
            let mut state = context.state();
            let install = matches!(command, AppUpdateCommand::Install);
            let result = if install && context.ready_installer(&state).is_some() {
                Ok(())
            } else {
                context.check_and_download(&mut state)
            };
            let result = result.and_then(|()| {
                if install {
                    context.start_installer(&mut state)
                } else {
                    Ok(())
                }
            });
            state.last_error = result.as_ref().err().cloned();
            context.save_state(&state)?;
            result.map(|()| context.status_json())
        }
        AppUpdateCommand::Auto => {
            if context.unsupported_reason().is_some()
                || !context.settings().automatic
                || context.superseded()
            {
                return Ok(String::new());
            }
            let Ok(_lock) = context.lock() else {
                return Ok(String::new());
            };
            let mut state = context.state();
            // The installer of the version that is running now has done its work.
            if state.available.is_none() {
                context.remove_downloads(None);
            }
            let now = now_seconds();
            let result = if state.check_due(now) {
                context.check_and_download(&mut state)
            } else {
                Ok(())
            };
            // Setup needs administrator rights. Windows would ask for them out
            // of nowhere, so a notification offers the update instead.
            if state.reminder_due(now)
                && context.ready_installer(&state).is_some()
                && context.show_reminder(&state).is_ok()
            {
                state.last_reminder = now;
            }
            state.last_error = result.err();
            context.save_state(&state)?;
            Ok(String::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::superseded_generation;

    #[test]
    fn only_a_replaced_generation_is_superseded() {
        assert!(superseded_generation("46b5ad9eb2ae", Some("6b4854112c84")));
        assert!(!superseded_generation("6b4854112c84", Some("6b4854112c84")));
        assert!(!superseded_generation("6b4854112c84", None));
        assert!(!superseded_generation("current", Some("6b4854112c84")));
    }
}
