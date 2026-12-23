//! Reading members of a JSON object that came from outside: a request's
//! body, a message of the command socket, or a file of the web monitor's
//! own that something else may have changed. A body and a message are
//! read with [`object`], which takes no object that names a member twice.
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;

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

/// The one JSON object that `bytes` hold, when it names no member twice.
/// None for anything else: what is no JSON, what is no object, and an
/// object that gives a member twice, which would say two things. Only the
/// object's own members are held to that: a caller that takes each member
/// as text ([`texts`], [`exactly`]) takes no object inside it.
pub(crate) fn object(bytes: &[u8]) -> Option<Value> {
    let Once(members) = serde_json::from_slice(bytes).ok()?;
    Some(Value::Object(members))
}

/// The members of a JSON object, each named once.
struct Once(Map<String, Value>);

impl<'de> Deserialize<'de> for Once {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Members)
    }
}

/// Reads an object's members and refuses one that comes a second time.
struct Members;

impl<'de> Visitor<'de> for Members {
    type Value = Once;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Once, A::Error> {
        let mut members = Map::new();
        while let Some((name, value)) = map.next_entry::<String, Value>()? {
            if members.insert(name, value).is_some() {
                return Err(A::Error::custom("a member twice"));
            }
        }
        Ok(Once(members))
    }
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

    /// What came from outside is one JSON object that names no member
    /// twice: a member given twice says two things, and is taken for
    /// neither. What is no object, or no JSON, is none either.
    #[test]
    fn an_object_from_outside_names_no_member_twice() {
        let read = object(br#" {"a":"1","b":{"c":[1,null]}} "#);
        assert_eq!(read, Some(json!({ "a": "1", "b": { "c": [1, null] } })));
        assert_eq!(object(b"{}"), Some(json!({})));
        for refused in [
            &br#"{"a":"1","a":"1"}"#[..],
            br#"{"a":"1","b":"2","a":"3"}"#,
            br#"{"a":"1","a":"2"}"#,
            br#"["a"]"#,
            br#""a""#,
            b"7",
            b"null",
            b"",
            br#"{"a":"1"} {"a":"1"}"#,
            br#"{"a":"1""#,
            b"{\"a\":\"\xff\"}",
        ] {
            assert_eq!(object(refused), None, "{}", refused.escape_ascii());
        }
    }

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
