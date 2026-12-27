//! What a plugin is, as its source states it once: its `hello` reply and
//! its metadata file both come from here, so they cannot disagree.
use crate::{Opt, Shown};
use serde_json::{Value, json};
use std::fmt::Write;

/// A first-party plugin's name, roles, ends and options.
pub struct Plugin {
    /// The reserved name, as in `climon2-transport-<name>`.
    pub name: &'static str,
    /// Whether it has the web role.
    pub web: bool,
    /// The ends of the link role it has.
    pub link: &'static [End],
    /// Every option it has ever shipped, the retired ones too.
    pub options: &'static [Opt],
}

/// An end of the link role.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    Hub,
    Relay,
}

/// What one plugin process serves, with the port it is to make reachable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Serving {
    /// The web monitor's loopback port.
    Web { port: u16 },
    /// The hub end, which makes no port reachable.
    Hub,
    /// The port the relay listens on.
    Relay { port: u16 },
}

impl End {
    fn word(self) -> &'static str {
        match self {
            Self::Hub => "hub",
            Self::Relay => "relay",
        }
    }

    pub(crate) fn named(word: &str) -> Option<Self> {
        [Self::Hub, Self::Relay]
            .into_iter()
            .find(|end| end.word() == word)
    }
}

impl Plugin {
    fn ends(&self) -> Value {
        self.link.iter().map(|end| end.word()).collect()
    }

    /// The result of `hello`, for contract version 1.
    pub(crate) fn hello(&self) -> Value {
        json!({
            "version": 1,
            "name": self.name,
            "web": self.web,
            "link": self.ends(),
            "capabilities": [],
        })
    }

    /// The one line a plugin says of itself when nobody asked it to serve.
    pub(crate) fn about(&self) -> String {
        let name = self.name;
        format!("climon2-transport-{name} is a climon2 transport plugin: climon2 starts it.")
    }

    /// The metadata file these facts make. Each plugin's file is checked in
    /// beside its source, and its Contract tests hold it to this.
    pub fn metadata_file(&self) -> String {
        let mut file = format!("web = {}\nlink = {}\n", self.web, toml(&self.ends()));
        for option in self.options {
            option.table(&mut file);
        }
        file
    }
}

impl Opt {
    fn table(&self, file: &mut String) {
        let (word, value) = match &self.shown {
            Shown::Default(value) => ("default", value),
            Shown::Example(value) => ("example", value),
        };
        let description = Value::from(self.description);
        write!(
            file,
            "\n[options.{}]\ndescription = {description}\n{word} = {}\n",
            self.key,
            toml(&value.json()),
        )
        .expect("writing to a string");
        if self.retired {
            file.push_str("retired = true\n");
        }
    }
}

/// A value, with a list spaced as TOML files are by hand.
fn toml(value: &Value) -> String {
    value.to_string().replace("\",\"", "\", \"")
}
