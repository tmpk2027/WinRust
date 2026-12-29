//! UTF-16 length rules, kept free of Win32 imports so they can be tested anywhere.

/// NUL-terminated UTF-16 for Win32 wide APIs: the one shared copy (was redefined in 27 files).
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Bytes of a UNICODE_STRING that form whole `u16` units: an odd trailing byte is not part of any unit.
pub(crate) fn whole_units(bytes: usize) -> usize {
    bytes & !1
}

#[cfg(test)]
mod tests {
    use super::{wide, whole_units};

    #[test]
    fn wide_is_nul_terminated() {
        assert_eq!(wide(""), vec![0]);
        assert_eq!(wide("ab"), vec![97, 98, 0]);
    }

    #[test]
    fn odd_byte_lengths_keep_only_whole_units() {
        assert_eq!(whole_units(0), 0);
        assert_eq!(whole_units(2), 2);
        assert_eq!(whole_units(3), 2);
        assert_eq!(whole_units(5), 4);
        assert_eq!(whole_units(16), 16);
    }
}
