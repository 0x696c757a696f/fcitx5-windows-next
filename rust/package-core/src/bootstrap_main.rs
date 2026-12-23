#![windows_subsystem = "windows"]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn version() -> &'static str {
    option_env!("FCITX_WINDOWS_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn main() {
    std::process::exit(run(std::env::args_os().collect()));
}

fn run(args: Vec<OsString>) -> i32 {
    let Some(executable) = win32::module_path() else {
        return 2;
    };
    let Some(root) = executable.parent().map(Path::to_path_buf) else {
        return 2;
    };

    if args.len() == 2 && args[1] == "--version" {
        win32::message_box_a(
            version(),
            "Fcitx5 for Windows Next",
            win32::MB_ICONINFORMATION,
        );
        return 0;
    }
    if args.len() == 2 && args[1] == "--self-test" {
        return if root.join("bin").join("fcitx5-launcher.exe").is_file()
            && root.join("bin").join("fcitx5-config.exe").is_file()
            && root
                .join("tsf")
                .join("x64")
                .join("fcitx5-tsf.dll")
                .is_file()
            && root
                .join("tsf")
                .join("x86")
                .join("fcitx5-tsf.dll")
                .is_file()
        {
            0
        } else {
            3
        };
    }
    if args.len() == 2 && args[1] == "--elevated-register" {
        if !clear_user_registration_shadows(&root) {
            return 13;
        }
        return run_registration(&root, false);
    }
    if args.len() == 2 && args[1] == "--elevated-unregister" {
        if !clear_user_registration_shadows(&root) {
            return 13;
        }
        return run_registration(&root, true);
    }
    if args.len() == 2 && args[1] == "--repair-only" {
        if !clear_user_registration_shadows(&root) {
            error_box("The stale current-user TSF registration could not be removed.");
            return 13;
        }
        let result = elevate_registration(&executable, false);
        if result != 0 {
            error_box("Administrator approval is required to repair both TSF architectures.");
            return result;
        }
        materialize_portable_runtime(&root);
        if !win32::launch_detached(
            &root.join("bin").join("fcitx5-launcher.exe"),
            "--background",
        ) {
            error_box("Registration was repaired, but the input method service could not start.");
            return 5;
        }
        win32::message_box_w(
            "Fcitx5 registration and background service were repaired successfully.",
            "Fcitx5 for Windows Next",
            win32::MB_ICONINFORMATION,
        );
        return 0;
    }

    let mut action = inferred_action(&executable);
    if args.len() == 2 && args[1] == "--settings" {
        action = Action::Settings;
    } else if args.len() == 2 && args[1] == "--unregister" {
        action = Action::Unregister;
    } else if args.len() > 1 && !(args.len() == 2 && args[1] == "--start") {
        return 2;
    }

    match action {
        Action::Settings => {
            if !win32::launch_detached(&root.join("bin").join("fcitx5-config.exe"), "") {
                error_box("The settings program is missing or could not be started.");
                return 4;
            }
            0
        }
        Action::Unregister => {
            if !clear_user_registration_shadows(&root) {
                error_box("The stale current-user TSF registration could not be removed.");
                return 13;
            }
            let _ = win32::launch_and_wait(
                &root.join("bin").join("fcitx5-control.exe"),
                "--shutdown",
                60_000,
            );
            set_sign_in_startup(&root, false);
            let result = elevate_registration(&executable, true);
            if result != 0 {
                error_box("Administrator approval is required to unregister the TSF components.");
                return result;
            }
            win32::message_box_w(
                "Fcitx5 has been unregistered. The portable files can now be removed.",
                "Fcitx5 for Windows Next",
                win32::MB_ICONINFORMATION,
            );
            0
        }
        Action::Start => {
            if !clear_user_registration_shadows(&root) {
                error_box("The stale current-user TSF registration could not be removed.");
                return 13;
            }
            let first_registration = !registration_healthy(&root);
            if first_registration {
                let registration = elevate_registration(&executable, false);
                if registration != 0 {
                    error_box(
                        "Administrator approval is required once to register the TSF components.",
                    );
                    return registration;
                }
            }
            materialize_portable_runtime(&root);
            if !win32::launch_detached(
                &root.join("bin").join("fcitx5-launcher.exe"),
                "--background",
            ) {
                error_box("The input method service could not be started.");
                return 5;
            }
            // Turn sign-in startup on when this copy is first registered; after
            // that the Settings switch decides.
            if first_registration {
                set_sign_in_startup(&root, true);
            }
            win32::message_box_w(
                "Fcitx5 is running. Select it from the Windows input indicator (Win+Space).\n\nUse 'Fcitx5 Settings.exe' in this folder to configure it.",
                "Fcitx5 for Windows Next",
                win32::MB_ICONINFORMATION,
            );
            0
        }
    }
}

/// Adds or removes this copy's per-user sign-in entry. Packaged (UWP) apps
/// cannot start the launcher themselves, so it has to be running already.
/// Best-effort: input still works in desktop apps without it.
fn set_sign_in_startup(root: &Path, enabled: bool) {
    let state = if enabled { "enabled" } else { "disabled" };
    let _ = win32::launch_and_wait(
        &root.join("bin").join("fcitx5-control.exe"),
        &format!("--set-startup {state}"),
        60_000,
    );
}

/// The DLL that 64-bit apps load: ARM64 Windows shares one registration between
/// native and emulated x64 apps, which tsf/arm64 serves.
fn tsf_dll_64(root: &Path) -> PathBuf {
    let arm64 = root.join("tsf").join("arm64").join("fcitx5-tsf.dll");
    if win32::runs_on_arm64() && arm64.is_file() {
        return arm64;
    }
    root.join("tsf").join("x64").join("fcitx5-tsf.dll")
}

fn clear_user_registration_shadows(root: &Path) -> bool {
    let bin = root.join("bin");
    let helpers = [
        (bin.join("fcitx5-register.exe"), tsf_dll_64(root)),
        (
            bin.join("fcitx5-register-x86.exe"),
            root.join("tsf").join("x86").join("fcitx5-tsf.dll"),
        ),
    ];
    helpers.into_iter().all(|(helper, dll)| {
        let arguments = format!("--remove-user-shadow --dll {}", quote(&dll));
        win32::launch_and_wait(&helper, &arguments, 60_000) == Some(0)
    })
}

fn run_registration(root: &Path, unregister: bool) -> i32 {
    let register64 = root.join("bin").join("fcitx5-register.exe");
    let register32 = root.join("bin").join("fcitx5-register-x86.exe");
    let dll64 = tsf_dll_64(root);
    let dll32 = root.join("tsf").join("x86").join("fcitx5-tsf.dll");
    let operation = if unregister {
        "--unregister"
    } else {
        "--repair"
    };
    for (register, dll) in [(register64, dll64), (register32, dll32)] {
        if !register.is_file() || !dll.is_file() {
            return 10;
        }
        let arguments = format!("{operation} --dll {}", quote(&dll));
        let Some(exit_code) = win32::launch_and_wait(&register, &arguments, 60_000) else {
            return 11;
        };
        if exit_code != 0 {
            return 11;
        }
    }
    0
}

fn registration_healthy(root: &Path) -> bool {
    let register64 = root.join("bin").join("fcitx5-register.exe");
    let register32 = root.join("bin").join("fcitx5-register-x86.exe");
    let dll64 = tsf_dll_64(root);
    let dll32 = root.join("tsf").join("x86").join("fcitx5-tsf.dll");
    for (register, dll) in [(register64, dll64), (register32, dll32)] {
        if !register.is_file() || !dll.is_file() {
            return false;
        }
        let arguments = format!("--status --dll {}", quote(&dll));
        if win32::launch_and_wait(&register, &arguments, 60_000) != Some(0) {
            return false;
        }
    }
    true
}

fn elevate_registration(executable: &Path, unregister: bool) -> i32 {
    let argument = if unregister {
        "--elevated-unregister"
    } else {
        "--elevated-register"
    };
    win32::shell_execute_runas_wait(executable, argument, 120_000).unwrap_or(12)
}

fn error_box(detail: &str) {
    win32::message_box_w(
        &format!("Fcitx5 for Windows Next could not complete the operation.\n\n{detail}"),
        "Fcitx5 for Windows Next",
        win32::MB_ICONERROR,
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Start,
    Settings,
    Unregister,
}

fn inferred_action(executable: &Path) -> Action {
    let name = executable
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if name.contains("Settings") {
        Action::Settings
    } else if name.contains("Unregister") {
        Action::Unregister
    } else {
        Action::Start
    }
}

/// Portable archives ship the runtime payload once, at the top level. Create
/// the current runtime generation from it before the service starts. The
/// launcher falls back to the top-level `bin` if this fails, so it is not fatal.
fn materialize_portable_runtime(root: &Path) {
    if !root.join("portable.flag").is_file() {
        return;
    }
    let _ = win32::launch_and_wait(
        &root.join("bin").join("fcitx5-updater.exe"),
        &format!("--materialize-runtime-generation {}", quote(root)),
        300_000,
    );
    // A copy extracted over an older one may still run the older generation. Stop it so
    // the new launcher takes over, then remove the generations nothing runs from anymore.
    let _ = win32::launch_and_wait(
        &root.join("bin").join("fcitx5-control.exe"),
        "--retire-generations",
        30_000,
    );
    let _ = win32::launch_and_wait(
        &root.join("bin").join("fcitx5-updater.exe"),
        &format!("--cleanup-install {}", quote(root)),
        120_000,
    );
}

fn quote(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

#[cfg(windows)]
mod win32 {
    #![deny(unsafe_op_in_unsafe_fn)]

    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    type Handle = *mut c_void;

    pub const MB_ICONERROR: u32 = 0x10;
    pub const MB_ICONINFORMATION: u32 = 0x40;
    const MB_OK: u32 = 0;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 0x0000_0102;
    const ERROR_TIMEOUT: u32 = 1460;
    const SEE_MASK_NOCLOSEPROCESS: u32 = 0x0000_0040;
    const SEE_MASK_NOASYNC: u32 = 0x0000_0100;
    const SW_SHOWNORMAL: i32 = 1;

    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32,
        mask: u32,
        hwnd: Handle,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
        instance: Handle,
        id_list: *mut c_void,
        class: *const u16,
        key_class: Handle,
        hot_key: u32,
        icon_or_monitor: Handle,
        process: Handle,
    }

    #[link(name = "user32")]
    // SAFETY: declarations use the Windows system ABI and exact Win32 layouts; every call below supplies documented valid buffers or handles.
    unsafe extern "system" {
        fn CloseHandle(object: Handle) -> i32;
        fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> i32;
        fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
        fn MessageBoxW(hwnd: Handle, text: *const u16, caption: *const u16, kind: u32) -> i32;
        fn MessageBoxA(hwnd: Handle, text: *const u8, caption: *const u8, kind: u32) -> i32;
    }

    #[link(name = "kernel32")]
    // SAFETY: declarations use the Windows system ABI; the call below passes NUL-terminated names and checks both results.
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Handle;
        fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
        fn GetCurrentProcess() -> Handle;
    }

    type IsWow64Process2 = unsafe extern "system" fn(Handle, *mut u16, *mut u16) -> i32;

    /// True on ARM64 Windows, where this x64 program runs emulated. Windows
    /// versions without IsWow64Process2 have no x64 emulation either.
    pub fn runs_on_arm64() -> bool {
        const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;
        let kernel32: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
        // SAFETY: the name is NUL-terminated; kernel32 stays loaded for the
        // life of the process, so the handle needs no release.
        let module = unsafe { GetModuleHandleW(kernel32.as_ptr()) };
        if module.is_null() {
            return false;
        }
        // SAFETY: `module` is kernel32 and the export name is NUL-terminated.
        let address = unsafe { GetProcAddress(module, c"IsWow64Process2".as_ptr().cast()) };
        if address.is_null() {
            return false;
        }
        // SAFETY: kernel32 exports IsWow64Process2 with exactly this signature.
        let query = unsafe { std::mem::transmute::<*const c_void, IsWow64Process2>(address) };
        let (mut process, mut native) = (0_u16, 0_u16);
        // SAFETY: the pseudo handle is always valid and both outputs are writable.
        let ok = unsafe { query(GetCurrentProcess(), &mut process, &mut native) };
        ok != 0 && native == IMAGE_FILE_MACHINE_ARM64
    }

    #[link(name = "shell32")]
    // SAFETY: ShellExecuteExW uses the Windows system ABI and receives a live, correctly sized ShellExecuteInfoW allocated below.
    unsafe extern "system" {
        fn ShellExecuteExW(execute_info: *mut ShellExecuteInfoW) -> i32;
    }

    pub fn module_path() -> Option<PathBuf> {
        std::env::current_exe().ok()
    }

    pub fn launch_and_wait(executable: &Path, arguments: &str, timeout_ms: u32) -> Option<u32> {
        let mut child = command(executable, arguments, CREATE_NO_WINDOW)
            .spawn()
            .ok()?;
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.code().map(|code| code as u32),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(None) | Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
    }

    pub fn launch_detached(executable: &Path, arguments: &str) -> bool {
        command(executable, arguments, CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .is_ok()
    }

    fn command(executable: &Path, arguments: &str, creation_flags: u32) -> Command {
        let mut command = Command::new(executable);
        if !arguments.is_empty() {
            command.raw_arg(arguments);
        }
        command
            .creation_flags(creation_flags)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    pub fn shell_execute_runas_wait(
        executable: &Path,
        argument: &str,
        timeout_ms: u32,
    ) -> Option<i32> {
        let verb = wide_nul("runas");
        let file = wide_path_nul(executable);
        let parameters = wide_nul(argument);
        let mut info = ShellExecuteInfoW {
            cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
            mask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            hwnd: std::ptr::null_mut(),
            verb: verb.as_ptr(),
            file: file.as_ptr(),
            parameters: parameters.as_ptr(),
            directory: std::ptr::null(),
            show: SW_SHOWNORMAL,
            instance: std::ptr::null_mut(),
            id_list: std::ptr::null_mut(),
            class: std::ptr::null(),
            key_class: std::ptr::null_mut(),
            hot_key: 0,
            icon_or_monitor: std::ptr::null_mut(),
            process: std::ptr::null_mut(),
        };
        // SAFETY: info has the exact Win32 layout and size; its NUL-terminated string fields and mutable storage remain live for the call.
        if unsafe { ShellExecuteExW(&mut info) } == 0 || info.process.is_null() {
            return None;
        }
        // SAFETY: a successful ShellExecuteExW with SEE_MASK_NOCLOSEPROCESS supplies the owned valid process handle used here.
        let wait = unsafe { WaitForSingleObject(info.process, timeout_ms) };
        let mut exit_code = 13;
        if wait == WAIT_OBJECT_0 {
            // SAFETY: info.process remains the owned valid process handle and exit_code is aligned writable storage for this call.
            let _ = unsafe { GetExitCodeProcess(info.process, &mut exit_code) };
        } else if wait == WAIT_TIMEOUT {
            // SAFETY: info.process remains the owned valid handle; termination and waiting leave ownership with this function.
            unsafe {
                let _ = TerminateProcess(info.process, ERROR_TIMEOUT);
                let _ = WaitForSingleObject(info.process, 5000);
            }
            exit_code = ERROR_TIMEOUT;
        }
        // SAFETY: info.process is the owned handle returned by ShellExecuteExW and is closed exactly once after all use.
        unsafe {
            let _ = CloseHandle(info.process);
        }
        Some(exit_code as i32)
    }

    pub fn message_box_w(text: &str, caption: &str, icon: u32) {
        let text = wide_nul(text);
        let caption = wide_nul(caption);
        // SAFETY: text and caption are NUL-terminated UTF-16 buffers that remain live for the synchronous call; null hwnd is allowed.
        unsafe {
            let _ = MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MB_OK | icon,
            );
        }
    }

    pub fn message_box_a(text: &str, caption: &str, icon: u32) {
        let text = nul_bytes(text);
        let caption = nul_bytes(caption);
        // SAFETY: text and caption are NUL-terminated byte buffers that remain live for the synchronous call; null hwnd is allowed.
        unsafe {
            let _ = MessageBoxA(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MB_OK | icon,
            );
        }
    }

    fn wide_path(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    fn wide_path_nul(path: &Path) -> Vec<u16> {
        wide_path(path)
    }

    fn wide_nul(value: &str) -> Vec<u16> {
        value.encode_utf16().chain([0]).collect()
    }

    fn nul_bytes(value: &str) -> Vec<u8> {
        value
            .as_bytes()
            .iter()
            .copied()
            .filter(|byte| *byte != 0)
            .chain([0])
            .collect()
    }
}
