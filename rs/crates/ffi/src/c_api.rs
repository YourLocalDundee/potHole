//! The C functions iOS calls (`ios/potHole/Core.swift`, header `ios/potHole/pothole.h`). Bytes in, bytes out, as on
//! Android; the answer is Rust's to free.

use crate::core::{self, Op};
use crate::wire::Out;

/// A call's answer: `len` bytes at `ptr`, given back with `pothole_free`.
#[repr(C)]
pub struct PotholeBytes {
    pub ptr: *mut u8,
    pub len: usize,
}

fn give(bytes: Vec<u8>) -> PotholeBytes {
    let mut b = bytes.into_boxed_slice();
    let out = PotholeBytes { ptr: b.as_mut_ptr(), len: b.len() };
    std::mem::forget(b);
    out
}

/// One call (`core::Op` by number) with `len` bytes at `input` (may be null when `len` is 0).
///
/// # Safety
/// `input` must point at `len` readable bytes when `len` isn't 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pothole_call(op: u32, input: *const u8, len: usize) -> PotholeBytes {
    let input: &[u8] = if len == 0 || input.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(input, len) } };
    give(match Op::from_code(op) {
        Some(op) => core::call(op, input),
        None => Out::error(&format!("no call number {op}")),
    })
}

/// Frees an answer from `pothole_call`.
///
/// # Safety
/// `bytes` must be an answer from `pothole_call`, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pothole_free(bytes: PotholeBytes) {
    if !bytes.ptr.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(bytes.ptr, bytes.len)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_call_is_an_error_answer_and_frees() {
        let a = unsafe { pothole_call(999, std::ptr::null(), 0) };
        let bytes = unsafe { std::slice::from_raw_parts(a.ptr, a.len) }.to_vec();
        unsafe { pothole_free(a) };
        assert_eq!(bytes, Out::error("no call number 999"));
        for code in 1..=19 {
            assert_eq!(Op::from_code(code).map(|o| o as u32), Some(code));
        }
    }

    #[test]
    fn a_call_before_open_says_so() {
        let a = unsafe { pothole_call(Op::States as u32, std::ptr::null(), 0) };
        let bytes = unsafe { std::slice::from_raw_parts(a.ptr, a.len) }.to_vec();
        unsafe { pothole_free(a) };
        assert_eq!(bytes, Out::error("open hasn't run"));
    }
}
