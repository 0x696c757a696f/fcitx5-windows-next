#![forbid(unsafe_code)]

//! The command-line surface of the Settings program.

use super::*;

#[derive(Debug)]
pub(super) enum RunMode {
    Interactive,
    WindUiScreenshot,
    UpdateReminder(String),
    TaskNotice(String),
    ConfigCoreCli(ConfigCoreCli),
}

#[derive(Debug)]
pub(super) struct ConfigCoreCli {
    pub(super) path: PathBuf,
    pub(super) action: ConfigCoreCliAction,
}

#[derive(Debug)]
pub(super) enum ConfigCoreCliAction {
    Get,
    Set(ConfigEdit),
    Validate,
    Diff(ConfigEdit),
    Reset(ConfigField),
    Import(PathBuf),
    Export(PathBuf),
    Doctor,
}

pub(crate) fn main() {
    let mut args = env::args_os().skip(1);
    let mut mode: Option<RunMode> = None;
    let mut report: Option<PathBuf> = None;
    let mut locale_preview: Option<String> = None;

    while let Some(arg) = args.next() {
        if arg == "--config" {
            let cli = parse_config_core_cli(&mut args).unwrap_or_else(|error| {
                eprintln!("{error}");
                std::process::exit(2);
            });
            set_run_mode(&mut mode, RunMode::ConfigCoreCli(cli));
        } else if arg == "--screenshot" {
            let Some(_path) = args.next() else {
                eprintln!("--screenshot requires a path");
                std::process::exit(2);
            };
            set_run_mode(&mut mode, RunMode::WindUiScreenshot);
        } else if arg == "--update-reminder" {
            let Some(version) = args.next().and_then(|value| value.into_string().ok()) else {
                eprintln!("--update-reminder requires a version");
                std::process::exit(2);
            };
            set_run_mode(&mut mode, RunMode::UpdateReminder(version));
        } else if arg == "--notice" {
            let Some(id) = args.next().and_then(|value| value.into_string().ok()) else {
                eprintln!("--notice requires a notice id");
                std::process::exit(2);
            };
            set_run_mode(&mut mode, RunMode::TaskNotice(id));
        } else if arg == "--locale-preview" {
            let Some(locale) = args.next().and_then(|value| value.into_string().ok()) else {
                eprintln!("--locale-preview requires a supported locale tag");
                std::process::exit(2);
            };
            if !is_supported_locale(&locale) {
                eprintln!("unsupported Settings locale preview: {locale}");
                std::process::exit(2);
            }
            locale_preview = Some(locale);
        } else if arg == "--scale" {
            let Some(_scale) = args.next() else {
                eprintln!("--scale requires a value");
                std::process::exit(2);
            };
        } else if arg == "--size" {
            let (Some(_width), Some(_height)) = (args.next(), args.next()) else {
                eprintln!("--size requires width and height");
                std::process::exit(2);
            };
        } else if arg == "--renderer" {
            let Some(_renderer) = args.next() else {
                eprintln!("--renderer requires auto, software, or gpu");
                std::process::exit(2);
            };
        } else if arg == "--click" || arg == "--rclick" || arg == "--hover" {
            let (Some(_x), Some(_y)) = (args.next(), args.next()) else {
                eprintln!("{} requires x and y", arg.to_string_lossy());
                std::process::exit(2);
            };
        } else if arg == "--drag" {
            let (Some(_x0), Some(_y0), Some(_x1), Some(_y1)) =
                (args.next(), args.next(), args.next(), args.next())
            else {
                eprintln!("--drag requires x0 y0 x1 y1");
                std::process::exit(2);
            };
        } else if arg == "--type" || arg == "--key" {
            let Some(_value) = args.next() else {
                eprintln!("{} requires a value", arg.to_string_lossy());
                std::process::exit(2);
            };
        } else if arg == "--report" {
            let Some(path) = args.next() else {
                eprintln!("--report requires a path");
                std::process::exit(2);
            };
            report = Some(PathBuf::from(path));
        } else {
            eprintln!("unknown argument: {}", arg.to_string_lossy());
            std::process::exit(2);
        }
    }

    let mode = if let Some(mode) = mode {
        mode
    } else if report.is_none() {
        RunMode::Interactive
    } else {
        eprintln!(
            "usage: fcitx5-config [--screenshot PATH | --config CONFIG_PATH COMMAND] [--report PATH]"
        );
        std::process::exit(2);
    };

    if locale_preview.is_some() && !matches!(&mode, RunMode::WindUiScreenshot) {
        eprintln!("--locale-preview is only valid with --screenshot");
        std::process::exit(2);
    }

    let result = match mode {
        RunMode::Interactive => run_default_interactive_window(),
        RunMode::WindUiScreenshot => run_windui_settings_window(true, locale_preview.as_deref()),
        RunMode::UpdateReminder(version) => run_update_reminder(&version),
        RunMode::TaskNotice(id) => run_task_notice(&id),
        RunMode::ConfigCoreCli(cli) => run_config_core_cli(cli),
    };

    match result {
        Ok(output) => {
            if let Some(path) = report {
                write_report(&path, &output);
                println!("config-report={} result=PASS", path.display());
            } else {
                println!("{output}");
            }
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

pub(super) fn parse_config_core_cli(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<ConfigCoreCli, String> {
    let path = PathBuf::from(
        args.next()
            .ok_or("--config requires CONFIG_PATH and COMMAND")?,
    );
    let command = config_core_cli_next(args, "command")?;
    let action = match command.as_str() {
        "get" => ConfigCoreCliAction::Get,
        "validate" => ConfigCoreCliAction::Validate,
        "doctor" => ConfigCoreCliAction::Doctor,
        "set" | "diff" => {
            let field = config_core_cli_next(args, &command)?;
            let value = config_core_cli_next(args, &command)?;
            let edit = ConfigEdit::from_cli(&field, &value).map_err(|error| error.to_string())?;
            if command == "set" {
                ConfigCoreCliAction::Set(edit)
            } else {
                ConfigCoreCliAction::Diff(edit)
            }
        }
        "reset" => {
            let field = config_core_cli_next(args, &command)?;
            ConfigCoreCliAction::Reset(
                ConfigField::from_cli(&field).map_err(|error| error.to_string())?,
            )
        }
        "import" => {
            ConfigCoreCliAction::Import(PathBuf::from(config_core_cli_next(args, &command)?))
        }
        "export" => {
            ConfigCoreCliAction::Export(PathBuf::from(config_core_cli_next(args, &command)?))
        }
        _ => return Err(format!("unsupported --config command {command}")),
    };
    if args.next().is_some() {
        return Err("--config received too many arguments".to_owned());
    }
    Ok(ConfigCoreCli { path, action })
}

pub(super) fn config_core_cli_next(
    args: &mut impl Iterator<Item = OsString>,
    command: &str,
) -> Result<String, String> {
    args.next()
        .and_then(|value| value.into_string().ok())
        .ok_or_else(|| format!("--config {command} requires an argument"))
}

pub(super) fn run_config_core_cli(cli: ConfigCoreCli) -> Result<String, String> {
    let store = FileStore::new();
    match cli.action {
        ConfigCoreCliAction::Get => {
            let mut core = recovered_config_core(&store, &cli.path)?;
            match core
                .execute(ConfigCommand::Get, &store, &cli.path)
                .map_err(|error| error.to_string())?
            {
                fcitx5_config_core::CommandOutput::Snapshot(snapshot) => {
                    serde_json::to_string_pretty(&snapshot).map_err(|error| error.to_string())
                }
                _ => Err("Config Core get returned an unexpected result".to_owned()),
            }
        }
        ConfigCoreCliAction::Set(edit) => {
            let mut core = recovered_config_core(&store, &cli.path)?;
            core.execute(ConfigCommand::Set(edit), &store, &cli.path)
                .map_err(|error| error.to_string())?;
            core.apply(&store, &cli.path, fcitx5_config_core::CommitFault::None)
                .map_err(|error| error.to_string())?;
            Ok("config-core set result=PASS".to_owned())
        }
        ConfigCoreCliAction::Validate => {
            let recovery =
                ConfigCore::recover(&store, &cli.path).map_err(|error| error.to_string())?;
            if recovery.source != RecoverySource::Current {
                return Err(format!(
                    "config-core validate recovery={}",
                    recovery_source_name(recovery.source)
                ));
            }
            let mut core = recovery.core;
            core.execute(ConfigCommand::Validate, &store, &cli.path)
                .map_err(|error| error.to_string())?;
            Ok("config-core validate result=PASS".to_owned())
        }
        ConfigCoreCliAction::Diff(edit) => {
            let mut core = recovered_config_core(&store, &cli.path)?;
            core.execute(ConfigCommand::Set(edit), &store, &cli.path)
                .map_err(|error| error.to_string())?;
            match core
                .execute(ConfigCommand::Diff, &store, &cli.path)
                .map_err(|error| error.to_string())?
            {
                fcitx5_config_core::CommandOutput::Diff(differences) => {
                    Ok(format!("config-core diff fields={}", differences.len()))
                }
                _ => Err("Config Core diff returned an unexpected result".to_owned()),
            }
        }
        ConfigCoreCliAction::Reset(field) => {
            let mut core = recovered_config_core(&store, &cli.path)?;
            core.execute(ConfigCommand::Reset(field), &store, &cli.path)
                .map_err(|error| error.to_string())?;
            core.apply(&store, &cli.path, fcitx5_config_core::CommitFault::None)
                .map_err(|error| error.to_string())?;
            Ok("config-core reset result=PASS".to_owned())
        }
        ConfigCoreCliAction::Import(import_path) => {
            let mut core = recovered_config_core(&store, &cli.path)?;
            core.import_from_path(&store, &import_path)
                .map_err(|error| error.to_string())?;
            core.apply(&store, &cli.path, fcitx5_config_core::CommitFault::None)
                .map_err(|error| error.to_string())?;
            Ok("config-core import result=PASS".to_owned())
        }
        ConfigCoreCliAction::Export(export_path) => {
            let core = recovered_config_core(&store, &cli.path)?;
            core.export_to(&store, &export_path)
                .map_err(|error| error.to_string())?;
            Ok("config-core export result=PASS".to_owned())
        }
        ConfigCoreCliAction::Doctor => {
            let recovery =
                ConfigCore::recover(&store, &cli.path).map_err(|error| error.to_string())?;
            Ok(format!(
                "config-core doctor recovery={}",
                recovery_source_name(recovery.source)
            ))
        }
    }
}

pub(super) fn recovered_config_core(store: &FileStore, path: &Path) -> Result<ConfigCore, String> {
    ConfigCore::recover(store, path)
        .map(|recovery| recovery.core)
        .map_err(|error| error.to_string())
}

pub(super) fn recovery_source_name(source: RecoverySource) -> &'static str {
    match source {
        RecoverySource::Current => "current",
        RecoverySource::LastKnownGood => "last-known-good",
        RecoverySource::SafeDefaults => "compiled-safe-defaults",
    }
}

pub(super) fn set_run_mode(mode: &mut Option<RunMode>, next: RunMode) {
    if mode.replace(next).is_some() {
        eprintln!("expected exactly one Config test mode");
        std::process::exit(2);
    }
}

pub(super) fn current_component_name() -> &'static str {
    let Some(stem) = env::current_exe()
        .ok()
        .and_then(|path| path.file_stem().map(|stem| stem.to_owned()))
    else {
        return CONFIG_DEV_COMPONENT;
    };
    let stem = stem.to_string_lossy();
    if stem.eq_ignore_ascii_case(CONFIG_SHIPPING_COMPONENT) {
        CONFIG_SHIPPING_COMPONENT
    } else {
        CONFIG_DEV_COMPONENT
    }
}

pub(super) fn write_report(path: &Path, output: &str) {
    if let Some(parent) = path.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            eprintln!("failed to create report directory: {error}");
            std::process::exit(1);
        }
    }
    if let Err(error) = fs::write(path, output.as_bytes()) {
        eprintln!("failed to write report: {error}");
        std::process::exit(1);
    }
}
