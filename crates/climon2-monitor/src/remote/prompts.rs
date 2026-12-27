//! The prompts of this monitor's transport plugins (#2406), by the relay
//! whose record names the plugin.
use super::Remote;
use climon2_link::PublicKey;
use climon2_plugin_host::{Prompt, PromptNumber, Reply};

impl Remote {
    /// The prompt the plugin of the remembered relay with key `relay` has
    /// open.
    pub(crate) fn prompt(&self, relay: &PublicKey) -> Option<Prompt> {
        let plugin = self.known(relay)?.transport.as_ref()?;
        self.standings.prompt(plugin)
    }

    /// Whether a plugin still has the prompt `number` open.
    pub(crate) fn prompt_waits(&self, number: PromptNumber) -> bool {
        self.standings.asks(number)
    }

    /// Hands the user's `reply` to the plugin whose prompt is `to`.
    /// A pairing that waits on that prompt hears of it first.
    pub(crate) fn answer_prompt(&self, to: PromptNumber, reply: Reply) {
        self.pairing_answered(to, matches!(reply, Reply::Cancelled));
        self.shared.transports.answer(to, reply);
    }
}
