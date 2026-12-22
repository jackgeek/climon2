//! Reading members of a JSON object that came from outside: a request's
//! body, a message of the command socket, or a file of the web monitor's
//! own that something else may have changed.
use serde_json::Value;

/// The text of each member of `value` that `names` names. None when
/// `value` is no object, or lacks one, or one is not text.
pub(crate) fn texts<'a, const N: usize>(
    value: &'a Value,
    names: [&str; N],
) -> Option<[&'a str; N]> {
    let found = names.iter().map_while(|name| value.get(name)?.as_str());
    found.collect::<Vec<_>>().try_into().ok()
}

/// As [`texts`], for an object that has those members and no other.
pub(crate) fn exactly<'a, const N: usize>(
    value: &'a Value,
    names: [&str; N],
) -> Option<[&'a str; N]> {
    let object = value.as_object().filter(|object| object.len() == N);
    object.and_then(|_| texts(value, names))
}

/// The member `name` of `value`, when it is a whole number that is not
/// negative.
pub(crate) fn number(value: &Value, name: &str) -> Option<u64> {
    value.get(name)?.as_u64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Each named member's text, in the order asked, and nothing when one
    /// is missing or is not text, or the value is no object.
    #[test]
    fn the_named_members_are_read_as_text() {
        let value = json!({ "a": "1", "b": "2", "c": 3 });
        assert_eq!(texts(&value, ["b", "a"]), Some(["2", "1"]));
        assert_eq!(texts(&value, []), Some([]));
        assert_eq!(texts(&value, ["a", "c"]), None);
        assert_eq!(texts(&value, ["a", "d"]), None);
        assert_eq!(texts(&json!(["a"]), ["a"]), None);
        assert_eq!(texts(&json!("a"), ["a"]), None);
    }

    /// An object with a member more than those named is not exactly them.
    #[test]
    fn an_object_with_another_member_is_not_exactly_the_named_ones() {
        let value = json!({ "a": "1", "b": "2" });
        assert_eq!(exactly(&value, ["a", "b"]), Some(["1", "2"]));
        assert_eq!(exactly(&value, ["a"]), None);
        assert_eq!(exactly(&value, ["a", "b", "c"]), None);
        assert_eq!(exactly(&json!({}), []), Some([]));
        assert_eq!(exactly(&json!([]), []), None);
        assert_eq!(exactly(&json!({ "a": 1 }), ["a"]), None);
    }

    /// A number is a whole one that is not negative.
    #[test]
    fn a_number_is_whole_and_not_negative() {
        let value = json!({ "a": 7, "b": -1, "c": 1.5, "d": "7" });
        assert_eq!(number(&value, "a"), Some(7));
        for other in ["b", "c", "d", "e"] {
            assert_eq!(number(&value, other), None, "{other}");
        }
    }
}
