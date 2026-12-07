#![windows_subsystem = "windows"]
#![forbid(unsafe_code)]

use std::process::ExitCode;

use fcitx5_launcher_core::{
    generation_launcher_for, parse_launcher_arguments, run_launcher, LauncherInvocation,
};

fn run() -> Result<(), String> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let invocation =
        parse_launcher_arguments(arguments.clone()).map_err(|error| error.to_string())?;
    match invocation {
        LauncherInvocation::Version => {
            println!(
                "fcitx5-launcher {} protocol {}",
                env!("CARGO_PKG_VERSION"),
                fcitx5_protocol_core::VERSION
            );
            Ok(())
        }
        LauncherInvocation::Supervise(options) => {
            let directory = std::env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(std::path::Path::to_path_buf));
            if let Some(launcher) = directory
                .as_deref()
                .and_then(|directory| generation_launcher_for(&options, directory))
            {
                // Hand over to the generation copy. If it cannot start, supervise from here
                // so the input method still works.
                if std::process::Command::new(&launcher)
                    .args(&arguments)
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
            }
            run_launcher(*options).map_err(|error| error.to_string())
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
