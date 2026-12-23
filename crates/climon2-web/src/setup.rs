//! The `setup` message (web view protocol, State): what does not change
//! while a web view is connected. All of it but the paired browser and its
//! address is the same for every web view and is made once, from the
//! configuration that was read at the start.
use crate::browsers::Paired;
use climon2_core::config::web::WebConfig;
use serde_json::{Value, json};

/// The `setup` of every web view.
#[derive(Debug)]
pub(crate) struct Setup(Value);

impl Setup {
    /// What `config` sets.
    pub(crate) fn of(config: &WebConfig) -> serde_json::Result<Self> {
        let web = serde_json::to_value(config.web())?;
        let monitor = config.monitor();
        let clipboard = monitor.settings().limits.clipboard().bytes();
        Ok(Self(json!({
            "type": "setup",
            "wide_from_px": web["wide_from_px"],
            "header_items": web["header"]["items"],
            "strip_items": web["strip"]["items"],
            "show_key_hints": monitor.tui().show_key_hints,
            "limits": { "clipboard_bytes": clipboard },
            // There is no push key yet: notifications come with #1418.
            "notifications": null,
        })))
    }

    /// The message for a web view of `paired`.
    pub(crate) fn message(&self, paired: &Paired) -> String {
        let mut message = self.0.clone();
        message["browser"] = json!(paired.browser.key.browser_id());
        message["address"] = json!(paired.browser.address);
        message.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signin::tests::{HERE, paired_at};

    fn message(config: &str) -> Value {
        let config = WebConfig::parse(config.as_bytes()).unwrap();
        let setup = Setup::of(&config).unwrap();
        serde_json::from_str(&setup.message(&paired_at(HERE, "Phone"))).unwrap()
    }

    /// `setup` names the paired browser and its address and gives what the
    /// configuration sets: the defaults, then other values.
    #[test]
    fn setup_says_who_the_web_view_is_and_what_is_configured() {
        let browser = paired_at(HERE, "Phone").browser.key.browser_id();
        let mut expected = json!({
            "type": "setup", "browser": browser, "address": HERE,
            "wide_from_px": 700, "header_items": null, "strip_items": null,
            "show_key_hints": true, "limits": { "clipboard_bytes": 1_048_576 },
            "notifications": null,
        });
        assert_eq!(message(""), expected);
        expected["wide_from_px"] = json!(900);
        expected["show_key_hints"] = json!(false);
        expected["header_items"] = json!([{ "item": "label", "width": 200 }]);
        expected["strip_items"] = json!([{ "item": "status" }]);
        expected["limits"]["clipboard_bytes"] = json!(64 * 1024);
        let set = "web.wide_from_px = 900\n\
                   web.header.items = [{ item = \"label\", width = 200 }]\n\
                   web.strip.items = [{ item = \"status\" }]\n\
                   tui.show_key_hints = false\n\
                   monitor.limits.payload.clipboard_kib = 64\n";
        assert_eq!(message(set), expected);
    }
}
