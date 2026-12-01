//! A Clipboard record as the library delivers it (#476).
use climon2_core::native;

/// A copy's native record: its bytes, or too large with none.
pub(super) fn clipboard(copy: Option<&[u8]>) -> native::Clipboard {
    let (kind, bytes) = match copy {
        Some(bytes) => (native::COPIED, bytes),
        None => (native::COPY_TOO_LARGE, &[][..]),
    };
    native::Clipboard {
        kind,
        reserved: 0,
        bytes: copied(bytes),
    }
}

/// `bytes` as native bytes, with no pointer when there are none.
fn copied(bytes: &[u8]) -> native::Bytes {
    let data = if bytes.is_empty() {
        std::ptr::null()
    } else {
        bytes.as_ptr()
    };
    native::Bytes {
        data,
        length: bytes.len() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy is `CM1_COPIED` pointing at its exact bytes, and a copy too
    /// large is `CM1_COPY_TOO_LARGE` with no bytes and no pointer; the
    /// reserved field is zero either way.
    #[test]
    fn a_copy_or_a_copy_too_large_is_its_native_record() {
        let bytes = b"\x00\xffcopied";
        let copied = clipboard(Some(bytes));
        assert_eq!((copied.kind, copied.reserved), (native::COPIED, 0));
        assert_eq!(copied.bytes.data, bytes.as_ptr());
        assert_eq!(copied.bytes.length, 8);
        let too_large = clipboard(None);
        assert_eq!(
            (too_large.kind, too_large.reserved),
            (native::COPY_TOO_LARGE, 0)
        );
        assert!(too_large.bytes.data.is_null());
        assert_eq!(too_large.bytes.length, 0);
    }
}
