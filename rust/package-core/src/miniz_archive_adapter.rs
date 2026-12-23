#![deny(unsafe_op_in_unsafe_fn)]

use super::{archive_error, ArchiveEntry, ArchiveError, MAX_ARCHIVE_BYTES};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

#[repr(C)]
struct Fcitx5MinizEntry {
    name: [c_char; 512],
    uncompressed_size: u64,
    directory: c_uint,
    encrypted: c_uint,
    supported: c_uint,
    unix_symlink: c_uint,
}

unsafe extern "C" {
    fn fcitx5_miniz_open_utf16(
        path: *const u16,
        maximum_archive_bytes: u64,
        out_archive: *mut *mut c_void,
    ) -> c_int;
    fn fcitx5_miniz_close(archive: *mut c_void);
    fn fcitx5_miniz_num_files(archive: *mut c_void) -> c_uint;
    fn fcitx5_miniz_stat(
        archive: *mut c_void,
        index: c_uint,
        out_entry: *mut Fcitx5MinizEntry,
    ) -> c_int;
    fn fcitx5_miniz_locate(
        archive: *mut c_void,
        name: *const c_char,
        out_index: *mut c_uint,
    ) -> c_int;
    fn fcitx5_miniz_validate(archive: *mut c_void, index: c_uint) -> c_int;
    fn fcitx5_miniz_extract(
        archive: *mut c_void,
        index: c_uint,
        output: *mut u8,
        output_size: usize,
    ) -> c_int;
}

pub struct ZipArchive {
    handle: *mut c_void,
}

impl ZipArchive {
    pub fn open(path: &Path) -> Result<Self, ArchiveError> {
        let mut wide_path: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide_path.is_empty() {
            return Err(archive_error(
                "invalid_archive",
                "unable to open package archive",
            ));
        }
        wide_path.push(0);
        let mut handle = std::ptr::null_mut();
        // SAFETY: `wide_path` is NUL-terminated and the output handle points to
        // initialized local storage for this synchronous adapter call.
        let opened =
            unsafe { fcitx5_miniz_open_utf16(wide_path.as_ptr(), MAX_ARCHIVE_BYTES, &mut handle) };
        if opened == 0 || handle.is_null() {
            return Err(archive_error(
                "invalid_archive",
                "ZIP central directory is invalid",
            ));
        }
        Ok(Self { handle })
    }

    pub fn len(&self) -> usize {
        // SAFETY: `ZipArchive` owns a live miniz handle until its Drop implementation.
        unsafe { fcitx5_miniz_num_files(self.handle) as usize }
    }

    pub fn stat(&self, index: usize) -> Result<ArchiveEntry, ArchiveError> {
        let mut raw = Fcitx5MinizEntry {
            name: [0; 512],
            uncompressed_size: 0,
            directory: 0,
            encrypted: 0,
            supported: 0,
            unix_symlink: 0,
        };
        // SAFETY: the archive handle is live and `raw` is writable C-layout storage.
        let ok = unsafe { fcitx5_miniz_stat(self.handle, index as c_uint, &mut raw) };
        if ok == 0 {
            return Err(archive_error(
                "invalid_archive",
                "archive entry metadata is invalid",
            ));
        }
        // SAFETY: miniz populated `raw.name` as its fixed-size NUL-terminated name field.
        let name = unsafe { CStr::from_ptr(raw.name.as_ptr()) }
            .to_str()
            .map_err(|_| archive_error("unsafe_archive_path", "archive path is not valid UTF-8"))?
            .to_owned();
        Ok(ArchiveEntry {
            name,
            uncompressed_size: raw.uncompressed_size,
            directory: raw.directory != 0,
            encrypted: raw.encrypted != 0,
            supported: raw.supported != 0,
            unix_symlink: raw.unix_symlink != 0,
        })
    }

    pub fn locate(&self, name: &str) -> Result<usize, ArchiveError> {
        let name = CString::new(name).map_err(|_| {
            archive_error("unsafe_archive_path", "archive path contains a NUL byte")
        })?;
        let mut index = 0;
        // SAFETY: the archive handle is live; `name` is NUL-terminated and `index` writable.
        let ok = unsafe { fcitx5_miniz_locate(self.handle, name.as_ptr(), &mut index) };
        if ok == 0 {
            return Err(archive_error(
                "invalid_archive",
                "required archive entry is missing",
            ));
        }
        Ok(index as usize)
    }

    pub fn validate(&self, index: usize) -> Result<(), ArchiveError> {
        // SAFETY: the archive handle is live and `index` is passed by value.
        let ok = unsafe { fcitx5_miniz_validate(self.handle, index as c_uint) };
        if ok == 0 {
            return Err(archive_error(
                "invalid_archive",
                "archive entry integrity validation failed",
            ));
        }
        Ok(())
    }

    pub fn extract(&self, index: usize, maximum_size: u64) -> Result<Vec<u8>, ArchiveError> {
        let entry = self.stat(index)?;
        if entry.directory
            || entry.encrypted
            || !entry.supported
            || entry.unix_symlink
            || entry.uncompressed_size > maximum_size
            || entry.uncompressed_size > usize::MAX as u64
        {
            return Err(archive_error(
                "invalid_archive",
                "archive entry violates type or size constraints",
            ));
        }
        let mut output = vec![0_u8; entry.uncompressed_size as usize];
        // SAFETY: the live archive owns `index`; the Vec supplies a writable
        // allocation exactly `output.len()` bytes long for this synchronous extraction.
        let ok = unsafe {
            fcitx5_miniz_extract(
                self.handle,
                index as c_uint,
                output.as_mut_ptr(),
                output.len(),
            )
        };
        if ok == 0 {
            return Err(archive_error(
                "invalid_archive",
                "archive entry failed integrity validation",
            ));
        }
        Ok(output)
    }
}

impl Drop for ZipArchive {
    fn drop(&mut self) {
        // SAFETY: Drop runs once and this type uniquely owns the miniz handle.
        unsafe { fcitx5_miniz_close(self.handle) };
    }
}
