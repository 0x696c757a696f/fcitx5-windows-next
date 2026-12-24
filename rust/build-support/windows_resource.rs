#![forbid(unsafe_code)]

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn target_architecture() -> &'static str {
    match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    }
}

fn resource_compiler() -> Option<PathBuf> {
    if let Some(configured) = env::var_os("RC").map(PathBuf::from) {
        if configured.is_file() {
            return Some(configured);
        }
    }

    for directory in env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default()
    {
        for executable in ["llvm-rc.exe", "rc.exe"] {
            let candidate = directory.join(executable);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let sdk = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut candidates = std::fs::read_dir(sdk)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(target_architecture()).join("rc.exe"))
        .filter(|path| path.is_file())
        .collect::<Vec<_>>();
    candidates.sort();
    candidates.pop()
}

fn watch(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

/// What Explorer and security software show for a program file.
fn description(stem: &str) -> &'static str {
    match stem {
        "fcitx5-bootstrap" => "Fcitx5 portable starter",
        "fcitx5-config" => "Fcitx5 Settings",
        "fcitx5-control" => "Fcitx5 command line control",
        "fcitx5-deployer" => "Fcitx5 plugin installer",
        "fcitx5-downloader" => "Fcitx5 plugin downloader",
        "fcitx5-launcher" => "Fcitx5 input method service",
        "fcitx5-register" => "Fcitx5 input method registration",
        "fcitx5-tsf" => "Fcitx5 text service",
        "fcitx5-ui" => "Fcitx5 candidate window",
        "fcitx5-updater" => "Fcitx5 updater",
        _ => "Fcitx5 package tool",
    }
}

/// A resource script that adds version information to `resource_script`.
/// Files without it look anonymous to users and to security software.
fn versioned_script(resource_script: &Path, stem: &str, library: bool) -> String {
    println!("cargo:rerun-if-env-changed=FCITX_WINDOWS_VERSION");
    let version = env::var("FCITX_WINDOWS_VERSION")
        .or_else(|_| env::var("CARGO_PKG_VERSION"))
        .expect("package version");
    let mut numbers = version
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u16>().unwrap_or(0));
    let [major, minor, patch] = std::array::from_fn(|_| numbers.next().unwrap_or(0));
    let (file_type, extension) = if library { (2, "dll") } else { (1, "exe") };
    let script = resource_script
        .file_name()
        .and_then(|name| name.to_str())
        .expect("resource script name");
    format!(
        r#"LANGUAGE 0x09, 0x01
1 VERSIONINFO
FILEVERSION {major}, {minor}, {patch}, 0
PRODUCTVERSION {major}, {minor}, {patch}, 0
FILEOS 0x40004
FILETYPE {file_type}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Fcitx5 for Windows Next"
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{stem}"
      VALUE "LegalCopyright", "Open source software, see the license files"
      VALUE "OriginalFilename", "{stem}.{extension}"
      VALUE "ProductName", "Fcitx5 for Windows Next"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 0x04B0
  END
END
#include "{script}"
"#,
        description = description(stem),
    )
}

fn compile(resource_script: &Path, include_dir: &Path, stem: &str, library: bool) -> PathBuf {
    watch(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../build-support/windows_resource.rs")
            .as_path(),
    );
    watch(resource_script);
    watch(include_dir.join("resource.h").as_path());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("build output"));
    let generated = out_dir.join(format!("{stem}-version.rc"));
    std::fs::write(&generated, versioned_script(resource_script, stem, library))
        .expect("write the version resource script");
    let output = out_dir.join(format!("{stem}.res"));
    let compiler = resource_compiler().expect("rc.exe or llvm-rc.exe is required");
    let status = Command::new(&compiler)
        .arg("/nologo")
        .arg(format!("/I{}", include_dir.display()))
        .arg(format!("/fo{}", output.display()))
        .arg(&generated)
        .status()
        .expect("run resource compiler");
    assert!(
        status.success(),
        "resource compiler {} failed for {}",
        compiler.display(),
        resource_script.display()
    );
    output
}

#[allow(dead_code)]
pub fn compile_for_bins(
    resource_script: &Path,
    include_dir: &Path,
    icons: &[&Path],
    binaries: &[&str],
) {
    if !cfg!(target_os = "windows") {
        return;
    }
    for icon in icons {
        watch(icon);
    }
    for binary in binaries {
        let output = compile(resource_script, include_dir, binary, false);
        println!("cargo:rustc-link-arg-bin={binary}={}", output.display());
    }
}

#[allow(dead_code)]
pub fn compile_for_cdylib(resource_script: &Path, include_dir: &Path, icons: &[&Path], stem: &str) {
    if !cfg!(target_os = "windows") {
        return;
    }
    for icon in icons {
        watch(icon);
    }
    let output = compile(resource_script, include_dir, stem, true);
    println!("cargo:rustc-link-arg={}", output.display());
}
