//! `CM1_SET_ANNOTATIONS` (#607): a field mask, a colour, a name and a note,
//! checked and copied at `submit` into a valid change. A member outside the
//! mask is zero; a name or note in it is null and zero to clear, or
//! nonempty UTF-8 within its bound; the colour is 0 (none) to 14.

use super::{
    super::failure::{Failure, require},
    Act, Capacity, Command, Operation, REQUEST, TOO_LARGE, invalid,
};
use climon2_core::{
    native::{self, Bytes},
    wire::{Change, Color, NAME_SCALARS, NOTE_BYTES, Name, Note},
};
use std::slice;

/// Every field bit.
const FIELDS: u32 = native::ANNOTATION_NAME | native::ANNOTATION_COLOR | native::ANNOTATION_NOTE;
/// The most UTF-8 bytes a name of 64 scalar values takes.
const NAME_BYTES: u64 = 4 * NAME_SCALARS as u64;

/// A field's edit: kept, cleared, or set.
type Edit<T> = Option<Option<T>>;

/// # Safety
///
/// The tag names `set_annotations`, whose nonnull buffers cover their
/// lengths.
pub(super) unsafe fn set_annotations(
    request: &native::Request,
    capacity: Capacity,
) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    let set = unsafe { request.args.set_annotations };
    let fields = Fields::new(&set)?;
    let charge = REQUEST + set.name.length + set.note.length;
    require(charge <= capacity.request_bytes, TOO_LARGE)?;
    // SAFETY: guaranteed by the caller, and each length is bounded.
    let change = unsafe { fields.change() }?;
    let annotate = Command {
        generation: None,
        act: Act::Annotate(change),
    };
    Ok((Operation::Command(annotate), charge))
}

/// A request's members, shaped by its mask but not yet read.
struct Fields {
    name: Field,
    note: Field,
    color: u32,
    color_named: bool,
}

impl Fields {
    fn new(set: &native::SetAnnotations) -> Result<Self, Failure> {
        require(
            set.fields != 0 && set.fields & !FIELDS == 0,
            invalid("fields is a nonzero combination of the three annotation bits"),
        )?;
        let named = |bit: u32| set.fields & bit != 0;
        Ok(Self {
            name: Field::new(set.name, named(native::ANNOTATION_NAME), NAME_BYTES)?,
            note: Field::new(set.note, named(native::ANNOTATION_NOTE), NOTE_BYTES as u64)?,
            color: set.color,
            color_named: named(native::ANNOTATION_COLOR),
        })
    }

    /// The change they ask for: the colour, then the name and the note.
    ///
    /// # Safety
    ///
    /// Each nonnull buffer covers its length.
    unsafe fn change(self) -> Result<Change, Failure> {
        let color = color(self.color, self.color_named)?;
        // SAFETY (both): guaranteed by the caller.
        let name = unsafe {
            self.name
                .read(Name::new, "a name is 1 to 64 characters without controls")
        }?;
        let note = unsafe {
            self.note.read(
                Note::new,
                "a note is 1 to 4,096 bytes without controls but line feed and tab",
            )
        }?;
        Ok(Change::new(name, color, note).expect("the mask names a field"))
    }
}

/// A name or note member: outside the mask, null and zero; inside it,
/// null and zero to clear, or a nonnull buffer within `bound` bytes.
struct Field {
    bytes: Bytes,
    named: bool,
}

impl Field {
    fn new(bytes: Bytes, named: bool, bound: u64) -> Result<Self, Failure> {
        require(
            shaped(bytes, named, bound),
            invalid("an annotation is null and zero, or text within its bound, and only if named"),
        )?;
        Ok(Self { bytes, named })
    }

    /// Its edit, validated as `valid`, or `message`.
    ///
    /// # Safety
    ///
    /// A nonnull buffer covers its length, which [`Field::new`] bounded.
    unsafe fn read<T>(
        self,
        valid: fn(String) -> Option<T>,
        message: &'static str,
    ) -> Result<Edit<T>, Failure> {
        if !self.named {
            return Ok(None);
        }
        if self.bytes.data.is_null() {
            return Ok(Some(None));
        }
        // SAFETY: guaranteed by the caller.
        let bytes = unsafe { slice::from_raw_parts(self.bytes.data, self.bytes.length as usize) };
        std::str::from_utf8(bytes)
            .ok()
            .and_then(|text| valid(text.to_owned()))
            .map(|value| Some(Some(value)))
            .ok_or(invalid(message))
    }
}

/// Whether a member is null and zero, or, when `named`, nonnull with at
/// most `bound` bytes; an empty one is no valid name or note, which
/// [`Field::read`] refuses.
fn shaped(bytes: Bytes, named: bool, bound: u64) -> bool {
    if bytes.data.is_null() {
        return bytes.length == 0;
    }
    named && bytes.length <= bound
}

/// The colour edit: outside the mask, zero; inside it, `CM1_COLOR_NONE`
/// to clear or a colour 1 to 14.
fn color(color: u32, named: bool) -> Result<Edit<Color>, Failure> {
    match (named, color) {
        (false, 0) => Ok(None),
        (true, native::COLOR_NONE) => Ok(Some(None)),
        (true, number) => Color::from_number(number)
            .map(|color| Some(Some(color)))
            .ok_or(invalid("a colour is 0 to 14")),
        (false, _) => Err(invalid("an unnamed colour is zero")),
    }
}
