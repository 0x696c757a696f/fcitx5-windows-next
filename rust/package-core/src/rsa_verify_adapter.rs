#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{c_int, c_void};

unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        ph_algorithm: *mut *mut c_void,
        psz_alg_id: *const u16,
        psz_implementation: *const u16,
        dw_flags: u32,
    ) -> c_int;
    fn BCryptCloseAlgorithmProvider(h_algorithm: *mut c_void, dw_flags: u32) -> c_int;
    fn BCryptImportKeyPair(
        h_algorithm: *mut c_void,
        h_import_key: *mut c_void,
        psz_blob_type: *const u16,
        ph_key: *mut *mut c_void,
        pb_input: *mut u8,
        cb_input: u32,
        dw_flags: u32,
    ) -> c_int;
    fn BCryptDestroyKey(h_key: *mut c_void) -> c_int;
    fn BCryptVerifySignature(
        h_key: *mut c_void,
        p_padding_info: *const c_void,
        pb_hash: *const u8,
        cb_hash: u32,
        pb_signature: *const u8,
        cb_signature: u32,
        dw_flags: u32,
    ) -> c_int;
}

const BCRYPT_RSA_ALGORITHM: &[u16] = &[b'R' as u16, b'S' as u16, b'A' as u16, 0];
const BCRYPT_RSAPUBLIC_BLOB: &[u16] = &[
    b'R' as u16,
    b'S' as u16,
    b'A' as u16,
    b'P' as u16,
    b'U' as u16,
    b'B' as u16,
    b'L' as u16,
    b'I' as u16,
    b'C' as u16,
    b'B' as u16,
    b'L' as u16,
    b'O' as u16,
    b'B' as u16,
    0,
];
const BCRYPT_SHA256_ALGORITHM: &[u16] = &[
    b'S' as u16,
    b'H' as u16,
    b'A' as u16,
    b'2' as u16,
    b'5' as u16,
    b'6' as u16,
    0,
];
const BCRYPT_PAD_PKCS1: u32 = 0x0000_0002;

#[repr(C)]
struct BcryptPkcs1PaddingInfo {
    psz_alg_id: *const u16,
}

pub fn verify(signature: &[u8], message: &[u8], public_key: &[u8]) -> bool {
    if signature.is_empty() || message.is_empty() || public_key.is_empty() {
        return false;
    }
    let mut algorithm = std::ptr::null_mut();
    // SAFETY: output storage and both static UTF-16 algorithm arguments stay
    // valid for BCrypt's synchronous call.
    let opened = unsafe {
        BCryptOpenAlgorithmProvider(
            &mut algorithm,
            BCRYPT_RSA_ALGORITHM.as_ptr(),
            std::ptr::null(),
            0,
        )
    };
    if opened != 0 || algorithm.is_null() {
        return false;
    }
    let mut key = std::ptr::null_mut();
    // SAFETY: `algorithm` is a live provider, static blob type is NUL-terminated,
    // and `public_key`/`key` are valid for the supplied input/output sizes.
    let imported = unsafe {
        BCryptImportKeyPair(
            algorithm,
            std::ptr::null_mut(),
            BCRYPT_RSAPUBLIC_BLOB.as_ptr(),
            &mut key,
            public_key.as_ptr() as *mut u8,
            public_key.len() as u32,
            0,
        )
    };
    if imported != 0 || key.is_null() {
        // SAFETY: this branch still exclusively owns the successfully opened provider.
        let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
        return false;
    }
    let hash = super::sha256_bytes(message);
    let padding = BcryptPkcs1PaddingInfo {
        psz_alg_id: BCRYPT_SHA256_ALGORITHM.as_ptr(),
    };
    // SAFETY: `key` is live, and padding, hash, and signature buffers remain
    // valid and immutable for BCryptVerifySignature's synchronous read.
    let status = unsafe {
        BCryptVerifySignature(
            key,
            &padding as *const _ as *const c_void,
            hash.as_ptr(),
            hash.len() as u32,
            signature.as_ptr(),
            signature.len() as u32,
            BCRYPT_PAD_PKCS1,
        )
    };
    // SAFETY: `key` is the uniquely owned handle returned by BCryptImportKeyPair.
    let _ = unsafe { BCryptDestroyKey(key) };
    // SAFETY: `algorithm` remains uniquely owned after its imported key is destroyed.
    let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
    status == 0
}
