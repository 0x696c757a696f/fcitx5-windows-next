#![forbid(unsafe_code)]

//! Downloads repository files through the downloader process.

use super::*;

/// The only network seam used by repository refresh and archive download.
///
/// Implementations must return at most `maximum_bytes`. Production callers normally use
/// [`DownloaderRepositoryTransport`]; tests can provide a deterministic fixture transport.
pub trait RepositoryTransport {
    /// Fetches one HTTPS resource after the façade has validated its endpoint.
    fn fetch(&mut self, url: &str, maximum_bytes: u64) -> Result<Vec<u8>, PackageFacadeError>;

    /// Fetches a package archive whose SHA-256 the verified index names. Archives are far
    /// larger than signed metadata, so a transport with per-kind size budgets must not
    /// treat them as metadata.
    fn fetch_archive(
        &mut self,
        url: &str,
        sha256: &HexDigest32,
        maximum_bytes: u64,
    ) -> Result<Vec<u8>, PackageFacadeError> {
        let _ = sha256;
        self.fetch(url, maximum_bytes)
    }
}

/// Production adapter that delegates HTTPS transfer to the unelevated downloader executable.
#[derive(Clone, Debug)]
pub struct DownloaderRepositoryTransport {
    pub(super) downloader_path: PathBuf,
    pub(super) scratch_root: PathBuf,
    pub(super) next_file: u64,
}

impl DownloaderRepositoryTransport {
    /// Creates an adapter for the shipping `fcitx5-downloader` executable.
    #[must_use]
    pub fn new(downloader_path: PathBuf, scratch_root: PathBuf) -> Self {
        Self {
            downloader_path,
            scratch_root,
            next_file: 0,
        }
    }
}

/// Arguments for one `fcitx5-downloader` transfer. The downloader allows signed metadata
/// only 1 MiB; a package archive is checked against its index hash under the archive budget.
pub(super) fn downloader_arguments(
    url: &str,
    sha256: Option<&HexDigest32>,
    destination: &Path,
) -> Vec<std::ffi::OsString> {
    let mut arguments = Vec::with_capacity(4);
    match sha256 {
        Some(sha256) => {
            arguments.push("--download".into());
            arguments.push(url.into());
            arguments.push(sha256.as_str().into());
        }
        None => {
            arguments.push("--download-signed-metadata".into());
            arguments.push(url.into());
        }
    }
    arguments.push(destination.as_os_str().to_owned());
    arguments
}

pub(super) const DOWNLOADER_REPORT_LIMIT: u64 = 1024;

/// Codes the downloader may report. Anything else is treated as a network failure so an
/// unexpected child can not invent error classes.
pub(super) const DOWNLOADER_FAILURE_CODES: [&str; 8] = [
    "hash_mismatch",
    "invalid_download",
    "io_error",
    "privilege_boundary",
    "redirect_http_downgrade",
    "redirect_limit_exceeded",
    "redirect_location_invalid",
    "redirect_location_missing",
];

pub(super) fn downloader_failure(report: &[u8]) -> PackageFacadeError {
    let report = String::from_utf8_lossy(report);
    let reported = report
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .and_then(|line| line.split_once(": "))
        .and_then(|(code, message)| {
            DOWNLOADER_FAILURE_CODES
                .iter()
                .find(|known| **known == code)
                .map(|known| (*known, message))
        });
    match reported {
        Some((code, message)) => PackageFacadeError::new(
            code,
            message
                .chars()
                .filter(|character| !character.is_control())
                .take(160)
                .collect::<String>(),
        ),
        None => PackageFacadeError::new(
            "network_error",
            "repository download failed; check the network connection",
        ),
    }
}

impl DownloaderRepositoryTransport {
    pub(super) fn download(
        &mut self,
        url: &str,
        sha256: Option<&HexDigest32>,
        maximum_bytes: u64,
    ) -> Result<Vec<u8>, PackageFacadeError> {
        validate_https_repository_url(url)?;
        fs::create_dir_all(&self.scratch_root).map_err(|error| {
            PackageFacadeError::new(
                "io_error",
                format!("download scratch directory failed: {error}"),
            )
        })?;
        let destination = self
            .scratch_root
            .join(format!("repository-{}.download", self.next_file));
        self.next_file = self.next_file.saturating_add(1);
        if destination.exists() {
            return Err(PackageFacadeError::new(
                "io_error",
                "repository download destination already exists",
            ));
        }
        let mut command = Command::new(&self.downloader_path);
        command
            .args(downloader_arguments(url, sha256, &destination))
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        // The downloader is a console program. Control runs without a console, so without
        // this flag Windows would open a new console window for every repository refresh.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            PackageFacadeError::new(
                "network_error",
                format!("repository downloader could not start: {error}"),
            )
        })?;
        // The downloader reports one "<code>: <message>" line. Read a bounded prefix and
        // close the pipe so a misbehaving child can neither grow memory nor block on it.
        let mut report = Vec::with_capacity(256);
        if let Some(stderr) = child.stderr.take() {
            let _ = stderr
                .take(DOWNLOADER_REPORT_LIMIT)
                .read_to_end(&mut report);
        }
        let status = child.wait().map_err(|error| {
            PackageFacadeError::new(
                "network_error",
                format!("repository downloader did not finish: {error}"),
            )
        })?;
        if !status.success() {
            let _ = fs::remove_file(&destination);
            return Err(downloader_failure(&report));
        }
        let result = read_bounded_file(&destination, maximum_bytes)
            .map_err(|error| PackageFacadeError::new(error.code, error.message));
        let _ = fs::remove_file(&destination);
        result
    }
}

impl RepositoryTransport for DownloaderRepositoryTransport {
    fn fetch(&mut self, url: &str, maximum_bytes: u64) -> Result<Vec<u8>, PackageFacadeError> {
        self.download(url, None, maximum_bytes)
    }

    fn fetch_archive(
        &mut self,
        url: &str,
        sha256: &HexDigest32,
        maximum_bytes: u64,
    ) -> Result<Vec<u8>, PackageFacadeError> {
        self.download(url, Some(sha256), maximum_bytes)
    }
}
