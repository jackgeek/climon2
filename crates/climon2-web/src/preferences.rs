//! The web view preferences (web view protocol, `preferences` and
//! `preference_set`): the choices a user makes in a web view that the web
//! monitor remembers, one set for the climon2 home and every web view of
//! it, in `<climon2 home>/web-preferences.toml`
//! (docs/for-humans/behaviour/web-monitor/preferences.md).
//!
//! The fields are the registry's ([`climon2_core::web_preferences`]), and a
//! web view can name nothing else: a [`Choice`] is a field of it with a
//! value that field may have. How the file is read and replaced, what is
//! kept of one that cannot be used and the rule for `version` are the
//! monitor library's `saved` module, which the TUI's preferences file goes
//! through too. So the file is read once, at the start, and written only
//! when a choice changes, one field at a time.
use crate::{
    library::saved::{self, SavedFile},
    records,
};
use climon2_core::{
    layout::HomeLayout,
    preferences::{Field, FieldDefault, Kind},
    web_preferences::{self, fields},
};
use climon2_platform::patience::Patience;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// One field and a value it may have.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    field: &'static Field,
    value: Value,
}

impl Choice {
    /// The choice of `value` for the preference `name`, when there is such
    /// a preference and it may be exactly that.
    pub(crate) fn of(name: &str, value: Value) -> Option<Self> {
        let field = fields().iter().find(|field| field.name == name)?;
        let exact = allowed(field.kind, &value).as_ref() == Some(&value);
        exact.then_some(Self { field, value })
    }
}

/// What `value` is for a field of the type `kind`: itself when the field
/// may have it, and a key row without what no row holds and with its fixed
/// buttons.
fn allowed(kind: Kind, value: &Value) -> Option<Value> {
    let fits = match kind {
        Kind::Choice(names) => value.as_str().is_some_and(|text| names.contains(&text)),
        Kind::Integer { min, max } => value.as_i64().is_some_and(|n| (min..=max).contains(&n)),
        Kind::Boolean => value.is_boolean(),
        Kind::KeyRow => return key_row(value),
    };
    fits.then(|| value.clone())
}

/// The key row of the list of names `value`.
fn key_row(value: &Value) -> Option<Value> {
    let names: Option<Vec<&str>> = value.as_array()?.iter().map(Value::as_str).collect();
    Some(json!(web_preferences::key_row(names?)))
}

/// The value `written` of the file as JSON, and null when it is of a type
/// that no field has.
fn as_json(written: &saved::Value) -> Value {
    let text = written.as_str().map(Value::from);
    let number = written.as_integer().map(Value::from);
    let list = |list: &saved::Array| list.iter().map(as_json).collect();
    text.or(number)
        .or(written.as_bool().map(Value::from))
        .or(written.as_array().map(list))
        .unwrap_or_default()
}

/// The web view preferences of a web monitor that runs.
#[derive(Debug)]
pub(crate) struct Preferences {
    file: SavedFile,
    /// What each field is while nothing is chosen.
    defaults: Map<String, Value>,
    /// What the file held at the start, and what was chosen since.
    chosen: Map<String, Value>,
    /// The fields whose last choice could not be saved.
    unsaved: BTreeSet<&'static str>,
    /// The first problem of the file at the start, if it had one.
    problem: Option<String>,
    /// The `preferences` message that says all of it.
    message: String,
}

impl Preferences {
    /// Reads the preferences file of `home`. `settings` are the effective
    /// settings by their paths ([`crate::settings::effective`]): one of
    /// them is a field's default.
    pub(crate) fn read(home: &HomeLayout, settings: &Value) -> Self {
        let opened = saved::open(home.web_preferences(), &mut Patience::default());
        let mut chosen = Map::new();
        let problem = match opened.found {
            Ok(None) => None,
            Ok(Some(saved)) => saved.read(fields(), |field, value| {
                let value = allowed(field.kind, &as_json(value));
                let fits = value.is_some();
                chosen.extend(value.map(|value| (field.name.to_owned(), value)));
                fits
            }),
            Err(problem) => Some(problem.to_string()),
        };
        let defaults = defaults(settings);
        Self {
            file: opened.file,
            message: message(&defaults, &chosen),
            defaults,
            chosen,
            unsaved: BTreeSet::new(),
            problem,
        }
    }
    /// The `preferences` message with the value of every field now.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    /// The first problem of the file at the start, if it had one.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Makes `choice`, which holds for the rest of the run whether or not it
    /// is saved. A choice that changes nothing and is saved already writes
    /// nothing. Why it could not be saved, if it could not.
    pub(crate) fn choose(&mut self, choice: Choice) -> Result<(), String> {
        let Choice { field, value } = choice;
        let name = field.name;
        if self.chosen.get(name) == Some(&value) && !self.unsaved.contains(name) {
            return Ok(());
        }
        // The names and the values of the registry are written alike in
        // JSON and in TOML: numbers, booleans, and text with nothing to
        // escape.
        let text = value.to_string();
        self.chosen.insert(name.to_owned(), value);
        self.message = message(&self.defaults, &self.chosen);
        let change = |file: &str| saved::with_field(file, name, &text);
        match self
            .file
            .save(web_preferences::VERSION, change, || self.fresh())
        {
            Ok(()) => {
                self.unsaved.remove(name);
                Ok(())
            }
            Err(error) => {
                self.unsaved.insert(name);
                records::preference_not_saved(name, &error);
                Err(error.to_string())
            }
        }
    }

    /// A new file's lines after its version: every field, but for one that a
    /// setting decides while it is not chosen.
    fn fresh(&self) -> String {
        let line = |field: &Field| {
            let set = matches!(field.default, FieldDefault::Setting(_));
            let default = self.defaults.get(field.name).filter(|_| !set);
            let value = self.chosen.get(field.name).or(default)?;
            Some(format!("{} = {value}\n", field.name))
        };
        fields().iter().filter_map(line).collect()
    }
}

/// What each field is while nothing is chosen, with the effective
/// `settings`.
fn defaults(settings: &Value) -> Map<String, Value> {
    let default = |field: &Field| match field.default {
        FieldDefault::Text(text) => json!(text),
        FieldDefault::Integer(number) => json!(number),
        FieldDefault::Boolean(on) => json!(on),
        FieldDefault::KeyRow => json!(web_preferences::default_key_row()),
        FieldDefault::Setting(path) => settings[path].clone(),
    };
    let fields = fields().iter();
    fields
        .map(|field| (field.name.to_owned(), default(field)))
        .collect()
}

/// The `preferences` message: every field, as it was `chosen` or else by
/// its default.
fn message(defaults: &Map<String, Value>, chosen: &Map<String, Value>) -> String {
    let mut message = defaults.clone();
    message.extend(chosen.clone());
    message.insert("type".to_owned(), json!("preferences"));
    Value::Object(message).to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from the web view protocol, the web view
    // preferences page and the acceptance documents' WPREF-01 to WPREF-03.
    use super::*;
    use crate::{key_files, settings};
    use climon2_core::{config::web::WebConfig, layout::WEB_PREFERENCES};
    use std::{fs, path::Path};

    /// The preferences of the home at `home`, whose `config.toml` holds
    /// `config`.
    fn configured(home: &Path, config: &str) -> Preferences {
        let config = WebConfig::parse(config.as_bytes()).unwrap();
        let settings = settings::effective(&config).unwrap();
        Preferences::read(&HomeLayout::at(home).unwrap(), &settings)
    }

    /// The preferences of the home at `home`, with every setting at its
    /// default.
    pub(crate) fn preferences_in(home: &Path) -> Preferences {
        configured(home, "")
    }

    /// The defaults of the web view preferences page.
    fn by_default() -> Value {
        json!({
            "type": "preferences",
            "key_mode": "direct",
            "sidebar": "expanded",
            "sidebar_width": 250,
            "annotations_height": 240,
            "drawers_hidden": false,
            "font_size_wide": 13,
            "font_size_phone": 12,
            "key_row": [
                "sessions.large", "Esc", "Tab", "Ctrl", "Alt", "Shift", "Left", "Down", "Up",
                "Right", "PageUp", "PageDown", "Home", "End", "Delete", "prefix",
                "web.compose", "web.copy", "web.font_smaller", "web.font_larger",
                "web.settings",
            ],
            "bell": false,
            "first_run_hint_shown": false,
            "strip_decorations": true,
            "screen_reader_mode": false,
            "minimum_contrast": false,
            "phone_zoom": false,
        })
    }

    /// The defaults with `changes` made to them.
    fn with(changes: Value) -> Value {
        let mut all = by_default();
        let Value::Object(changes) = changes else {
            panic!("{changes}");
        };
        all.as_object_mut().unwrap().extend(changes);
        all
    }

    fn message(preferences: &Preferences) -> Value {
        serde_json::from_str(preferences.message()).unwrap()
    }

    fn choose(preferences: &mut Preferences, name: &str, value: Value) -> Result<(), String> {
        preferences.choose(Choice::of(name, value).unwrap())
    }

    /// A home whose preferences file holds `text`, and what it holds then.
    struct Home(tempfile::TempDir);

    impl Home {
        fn holding(text: impl AsRef<[u8]>) -> Self {
            let home = Self(tempfile::tempdir().unwrap());
            fs::write(home.0.path().join(WEB_PREFERENCES), text).unwrap();
            home
        }

        fn text(&self) -> String {
            fs::read_to_string(self.0.path().join(WEB_PREFERENCES)).unwrap()
        }

        fn preferences(&self) -> Preferences {
            preferences_in(self.0.path())
        }
    }

    /// Another value than its default for each preference, and how the file
    /// writes it.
    fn others() -> [(&'static str, Value, &'static str); 14] {
        [
            ("key_mode", json!("prefixed"), "\"prefixed\""),
            ("sidebar", json!("closed"), "\"closed\""),
            ("sidebar_width", json!(65535), "65535"),
            ("annotations_height", json!(1), "1"),
            ("drawers_hidden", json!(true), "true"),
            ("font_size_wide", json!(8), "8"),
            ("font_size_phone", json!(40), "40"),
            (
                "key_row",
                json!(["|", "sessions.large", "F12", "web.settings", "Esc"]),
                "[\"|\",\"sessions.large\",\"F12\",\"web.settings\",\"Esc\"]",
            ),
            ("bell", json!(true), "true"),
            ("first_run_hint_shown", json!(true), "true"),
            ("strip_decorations", json!(false), "false"),
            ("screen_reader_mode", json!(true), "true"),
            ("minimum_contrast", json!(true), "true"),
            ("phone_zoom", json!(true), "true"),
        ]
    }

    /// WPREF-01 (C28): every preference can be changed. Each change is in
    /// the message at once, and all of them are there after a restart, from
    /// a file only the user can read.
    #[test]
    fn wpref_01_each_preference_is_changed_and_kept() {
        let home = tempfile::tempdir().unwrap();
        let mut preferences = preferences_in(home.path());
        let mut expected = by_default();
        let names: BTreeSet<_> = others().iter().map(|(name, ..)| *name).collect();
        assert_eq!(names, fields().iter().map(|field| field.name).collect());
        for (name, value, _) in others() {
            assert_ne!(expected[name], value, "{name}");
            expected[name] = value.clone();
            assert_eq!(choose(&mut preferences, name, value), Ok(()));
            assert_eq!(message(&preferences), expected, "{name}");
        }
        key_files::assert_owner_only_file(&home.path().join(WEB_PREFERENCES));
        let again = preferences_in(home.path());
        assert_eq!((message(&again), again.problem()), (expected, None));
    }

    /// WPREF-01 (C28): a new file holds the version, every current value and
    /// the changed one, but no key mode while the setting decides it.
    #[test]
    fn wpref_01_a_new_file_holds_every_value_but_a_settings() {
        let home = tempfile::tempdir().unwrap();
        choose(&mut preferences_in(home.path()), "sidebar", json!("closed")).unwrap();
        let text = fs::read_to_string(home.path().join(WEB_PREFERENCES)).unwrap();
        let row = by_default()["key_row"].to_string();
        let expected = format!(
            "version = 1\nsidebar = \"closed\"\nsidebar_width = 250\nannotations_height = 240\n\
             drawers_hidden = false\nfont_size_wide = 13\nfont_size_phone = 12\nkey_row = {row}\n\
             bell = false\nfirst_run_hint_shown = false\nstrip_decorations = true\n\
             screen_reader_mode = false\nminimum_contrast = false\nphone_zoom = false\n"
        );
        assert_eq!(text, expected);

        // The setting decides until the user does, and then no more.
        let prefixed = "tui.keys.mode = \"prefixed\"\n";
        let mut set = configured(home.path(), prefixed);
        assert_eq!(message(&set)["key_mode"], "prefixed");
        choose(&mut set, "key_mode", json!("prefixed")).unwrap();
        assert_eq!(
            message(&preferences_in(home.path()))["key_mode"],
            "prefixed"
        );
    }

    /// C28: a web view can name a preference and a value it may have, and
    /// nothing else: no other field of the file, no value of another type
    /// or out of range, and no key row that is not exactly one.
    #[test]
    fn a_web_view_can_choose_nothing_but_a_preferences_own_values() {
        for (name, value, _) in others() {
            assert!(Choice::of(name, value).is_some(), "{name}");
            for other in [
                Value::Null,
                json!("later"),
                json!({}),
                json!([1]),
                json!(1.5),
            ] {
                assert_eq!(Choice::of(name, other.clone()), None, "{name}: {other}");
            }
        }
        for (name, value) in [
            ("version", json!(2)),
            ("type", json!("preferences")),
            ("later", json!(true)),
            ("", json!(true)),
            ("sidebar", json!("rail")),
            ("sidebar_width", json!(0)),
            ("sidebar_width", json!(65536)),
            ("annotations_height", json!(-1)),
            ("font_size_wide", json!(7)),
            ("font_size_phone", json!(41)),
            ("font_size_phone", json!("12")),
            ("bell", json!(1)),
            ("key_row", json!([])),
            ("key_row", json!(["Esc", "web.settings"])),
            ("key_row", json!(["sessions.large", "Esc"])),
            (
                "key_row",
                json!(["sessions.large", "later", "web.settings"]),
            ),
            (
                "key_row",
                json!(["sessions.large", "Esc", "Esc", "web.settings"]),
            ),
            ("key_row", json!("Esc")),
        ] {
            assert_eq!(Choice::of(name, value.clone()), None, "{name}: {value}");
        }
    }

    /// WPREF-02 (F12-13, F18): a file that is missing gives defaults and no
    /// problem; one that is not TOML or has no version gives defaults and
    /// one problem. The problem never holds what the file does.
    #[test]
    fn wpref_02_a_file_that_counts_as_missing_gives_defaults() {
        let home = tempfile::tempdir().unwrap();
        let missing = preferences_in(home.path());
        assert_eq!((message(&missing), missing.problem()), (by_default(), None));
        assert!(!home.path().join(WEB_PREFERENCES).exists());

        let version = "version is missing or not a whole number of at least 1";
        for (text, problem) in [
            (&b"secret"[..], "not TOML: "),
            (b"version = 1\nsecret = \"secret", "not TOML: "),
            (b"version = 1\nsecret = secret", "not TOML: "),
            (b"version = 1\nsecret = 1\nsecret = 1", "not TOML: "),
            (b"version = 1\n[secret", "not TOML: "),
            (b"version = 1 # secret \xff", "not TOML: invalid UTF-8"),
            (b"secret = 1\nbell = true\n", version),
            (b"version = \"secret\"\nbell = true\n", version),
        ] {
            let home = Home::holding(text);
            let preferences = home.preferences();
            assert_eq!(message(&preferences), by_default());
            let said = preferences.problem().unwrap();
            assert!(said.starts_with(problem), "{said}");
            assert!(!said.contains("secret"), "{said}");
            assert_eq!(fs::read(home.0.path().join(WEB_PREFERENCES)).unwrap(), text);
        }
    }

    /// WPREF-02 (F18): a wrong field alone takes its default, and the first
    /// one is the problem that is named, without its value.
    #[test]
    fn wpref_02_a_wrong_field_alone_takes_its_default() {
        let must = [
            ("key_mode", "\"direct\" or \"prefixed\""),
            ("sidebar", "\"expanded\" or \"collapsed\" or \"closed\""),
            ("sidebar_width", "a whole number from 1 to 65535"),
            ("annotations_height", "a whole number from 1 to 65535"),
            ("drawers_hidden", "true or false"),
            ("font_size_wide", "a whole number from 8 to 40"),
            ("font_size_phone", "a whole number from 8 to 40"),
            ("key_row", "a list of key names"),
            ("bell", "true or false"),
            ("first_run_hint_shown", "true or false"),
            ("strip_decorations", "true or false"),
            ("screen_reader_mode", "true or false"),
            ("minimum_contrast", "true or false"),
            ("phone_zoom", "true or false"),
        ];
        for ((wrong, _, _), (name, must)) in others().iter().zip(must) {
            assert_eq!(*wrong, name);
            for bad in [
                "\"secret\"",
                "[\"Esc\", 1]",
                "1.5",
                "{ secret = 1 }",
                "1979-05-27",
            ] {
                let mut text = "version = 1\nlater = \"secret\"\n".to_owned();
                let mut expected = by_default();
                for (field, value, written) in others() {
                    let written = if field == name { bad } else { written };
                    text.push_str(&format!("{field} = {written}\n"));
                    if field != name {
                        expected[field] = value;
                    }
                }
                let preferences = Home::holding(&text).preferences();
                assert_eq!(message(&preferences), expected, "{name}: {bad}");
                let problem = format!("{name} must be {must}");
                assert_eq!(preferences.problem(), Some(problem.as_str()), "{bad}");
            }
        }
        let two = Home::holding("version = 1\nbell = 1\nsidebar = \"rail\"\n").preferences();
        let first = "sidebar must be \"expanded\" or \"collapsed\" or \"closed\"";
        assert_eq!(two.problem(), Some(first));
    }

    /// C35: a key row of the file is mended without a problem: what this
    /// release does not know is skipped and the fixed buttons are put back.
    #[test]
    fn a_key_row_of_the_file_is_mended() {
        let home = Home::holding("version = 1\nkey_row = [\"Esc\", \"later\", \"F1\", \"Esc\"]\n");
        let preferences = home.preferences();
        let row = json!(["sessions.large", "Esc", "F1", "web.settings"]);
        assert_eq!(message(&preferences), with(json!({ "key_row": row })));
        assert_eq!(preferences.problem(), None);
    }

    /// WPREF-02 (F13, C28): a write changes one field and keeps every other
    /// byte, a later release's version and fields among them. The file is
    /// not written while nothing changes.
    #[test]
    fn wpref_02_a_write_changes_one_field_and_nothing_else() {
        let theirs = "version = 9 # mine\r\nlater = [1]\r\nbell = true # loud\r\n";
        let home = Home::holding(theirs);
        let mut preferences = home.preferences();
        choose(&mut preferences, "bell", json!(true)).unwrap();
        assert_eq!(home.text(), theirs);
        // What another program wrote meanwhile shows whether it is written.
        let meanwhile = theirs.replace("[1]", "[2]").replace("true", "false");
        fs::write(home.0.path().join(WEB_PREFERENCES), &meanwhile).unwrap();
        choose(&mut preferences, "bell", json!(true)).unwrap();
        assert_eq!(home.text(), meanwhile, "it is so already");
        choose(&mut preferences, "sidebar", json!("collapsed")).unwrap();
        assert_eq!(
            home.text(),
            format!("{meanwhile}sidebar = \"collapsed\"\r\n")
        );
        choose(&mut preferences, "bell", json!(false)).unwrap();
        choose(&mut preferences, "bell", json!(true)).unwrap();
        let expected = format!(
            "{}sidebar = \"collapsed\"\r\n",
            theirs.replace("[1]", "[2]")
        );
        assert_eq!(home.text(), expected);
    }

    /// WPREF-03 (F19): a choice that cannot be saved holds for the run and
    /// says why. The same choice made again tries again, and one saved
    /// after that is saved alone.
    #[test]
    fn wpref_03_a_choice_that_cannot_be_saved_holds_and_is_tried_again() {
        let home = Home::holding("version = 1\n");
        let path = home.0.path().join(WEB_PREFERENCES);
        let mut preferences = home.preferences();
        // A folder in its place can be neither read nor replaced.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        for _ in 0..2 {
            let why = choose(&mut preferences, "bell", json!(true)).unwrap_err();
            assert!(
                why.starts_with("cannot read web-preferences.toml: "),
                "{why}"
            );
            assert_eq!(message(&preferences), with(json!({ "bell": true })));
        }
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "version = 1\n").unwrap();
        choose(&mut preferences, "phone_zoom", json!(true)).unwrap();
        assert_eq!(home.text(), "version = 1\nphone_zoom = true\n");
        choose(&mut preferences, "bell", json!(true)).unwrap();
        assert_eq!(home.text(), "version = 1\nphone_zoom = true\nbell = true\n");
        // It is saved now, and written no more.
        fs::write(&path, "version = 1\n").unwrap();
        choose(&mut preferences, "bell", json!(true)).unwrap();
        assert_eq!(home.text(), "version = 1\n");
    }
}
