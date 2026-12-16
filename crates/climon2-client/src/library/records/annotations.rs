//! An Annotations record as the library delivers it (#607): the whole
//! current value, pointing into the library's own copy.
use super::optional;
use climon2_core::{native, wire};

/// The text bytes a record of `annotations` owns.
pub(super) fn bytes(annotations: &wire::Annotations) -> u64 {
    let name = annotations
        .name
        .as_ref()
        .map_or(0, |name| name.as_str().len());
    let note = annotations
        .note
        .as_ref()
        .map_or(0, |note| note.as_str().len());
    (name + note) as u64
}

/// `annotations` as native: its colour's number or `CM1_COLOR_NONE`, and
/// each text present only when set.
pub(super) fn annotations(annotations: &wire::Annotations) -> native::Annotations {
    native::Annotations {
        color: annotations
            .color
            .map_or(native::COLOR_NONE, wire::Color::number),
        reserved: 0,
        name: optional(annotations.name.as_ref().map(wire::Name::as_str)),
        note: optional(annotations.note.as_ref().map(wire::Note::as_str)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unset annotations are all zero; set ones carry the colour's number
    /// and point at their exact text, charged by its bytes.
    #[test]
    fn annotations_are_their_native_record() {
        let none = wire::Annotations::default();
        let unset = annotations(&none);
        assert_eq!((unset.color, unset.reserved), (native::COLOR_NONE, 0));
        assert_eq!((unset.name.present, unset.note.present), (0, 0));
        assert!(unset.name.value.data.is_null() && unset.note.value.data.is_null());
        assert_eq!(bytes(&none), 0);

        let set = wire::Annotations {
            name: wire::Name::new("api".into()),
            color: Some(wire::Color::BrightWhite),
            note: wire::Note::new("é\n".into()),
        };
        let native = annotations(&set);
        assert_eq!(native.color, native::COLOR_BRIGHT_WHITE);
        let name = set.name.as_ref().unwrap().as_str();
        assert_eq!(native.name.present, 1);
        assert_eq!(native.name.value.data, name.as_ptr());
        assert_eq!(native.name.value.length, 3);
        assert_eq!(native.note.present, 1);
        assert_eq!(native.note.value.length, 3);
        assert_eq!(bytes(&set), 6);
    }
}
