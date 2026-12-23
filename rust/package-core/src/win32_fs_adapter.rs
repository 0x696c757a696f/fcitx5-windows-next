#![deny(unsafe_op_in_unsafe_fn)]

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 0x4;
const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

unsafe extern "system" {
    fn MoveFileExW(existing_file_name: *const u16, new_file_name: *const u16, flags: u32) -> i32;
}

pub fn current_process_id() -> u32 {
    std::process::id()
}

/// Milliseconds since the Unix epoch plus a per-process counter, so two
/// temporary names taken in the same millisecond still differ.
pub fn tick_count64() -> u64 {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let milliseconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0);
    milliseconds
        .wrapping_mul(1024)
        .wrapping_add(COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 1024)
}

pub fn sleep_ms(milliseconds: u32) {
    std::thread::sleep(std::time::Duration::from_millis(u64::from(milliseconds)));
}

pub fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    let mut source_wide: Vec<u16> = source.as_os_str().encode_wide().collect();
    let mut destination_wide: Vec<u16> = destination.as_os_str().encode_wide().collect();
    source_wide.push(0);
    destination_wide.push(0);
    // SAFETY: both local UTF-16 vectors are NUL-terminated and remain live
    // for MoveFileExW's synchronous call.
    let ok = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn move_file(source: &Path, destination: &Path) -> io::Result<()> {
    let mut source_wide: Vec<u16> = source.as_os_str().encode_wide().collect();
    let mut destination_wide: Vec<u16> = destination.as_os_str().encode_wide().collect();
    source_wide.push(0);
    destination_wide.push(0);
    // SAFETY: both local UTF-16 vectors are NUL-terminated and remain live
    // for MoveFileExW's synchronous call.
    let ok = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn delete_file(path: &Path) -> io::Result<()> {
    std::fs::remove_file(path)
}

pub fn schedule_delete_on_reboot(path: &Path) -> io::Result<()> {
    let mut path_wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    path_wide.push(0);
    // SAFETY: `path_wide` is NUL-terminated; a null destination is required
    // by the delayed-delete Windows API contract.
    let ok = unsafe {
        MoveFileExW(
            path_wide.as_ptr(),
            std::ptr::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn publish_directory(source: &Path, destination: &Path) -> io::Result<()> {
    let mut source_wide: Vec<u16> = source.as_os_str().encode_wide().collect();
    let mut destination_wide: Vec<u16> = destination.as_os_str().encode_wide().collect();
    source_wide.push(0);
    destination_wide.push(0);
    // SAFETY: both local UTF-16 vectors are NUL-terminated and remain live
    // for MoveFileExW's synchronous call.
    let ok = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
