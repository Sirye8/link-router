//! Conversions between Rust strings and Windows UTF-16 strings.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

/// A null-terminated UTF-16 copy of `s`. Text with an embedded null is
/// refused, because Windows would silently cut it short there.
pub fn wide(s: impl AsRef<OsStr>) -> Result<Vec<u16>, String> {
    let s = s.as_ref();
    let mut v: Vec<u16> = s.encode_wide().collect();
    if v.contains(&0) {
        return Err("the text contains a null character".into());
    }
    v.push(0);
    Ok(v)
}

/// Reads a UTF-16 buffer up to its first null.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
