//! What a transport plugin asks its user (#2406; spec #2370, Prompts). The
//! library shows and answers none by itself: a relay's
//! [`Offers::answer`](crate::Offers) says that its plugin asks something,
//! and a consumer opens it only when its user asks for that, in the host
//! code's [`PromptBox`](crate::PromptBox). A prompt waits with no deadline.
//! One plugin may serve several relays: they share its one prompt, and one
//! reply answers it for them all.
use super::Monitor;
use climon2_link::PublicKey;
use climon2_plugin_host::{Prompt, PromptNumber, Reply};

impl Monitor {
    /// The prompt that the transport plugin of the relay with `relay`'s key
    /// has open. A view that leaves this process says only that there is
    /// one.
    pub fn prompt(&self, relay: &PublicKey) -> Option<Prompt> {
        self.remote.prompt(relay)
    }

    /// The prompt that the pairing under way waits on, while its transport
    /// plugin has one open (#2405).
    pub fn pairing_prompt(&self) -> Option<Prompt> {
        self.remote.pairing_prompt()
    }

    /// Gives up the pairing under way while it waits on its plugin's prompt,
    /// which would otherwise be for as long as that takes: whether there was
    /// such a pairing. Nothing has been dialled for it, no news of it
    /// follows, and the plugin is told that its path is not needed.
    pub fn give_up_pairing(&mut self) -> bool {
        self.remote.give_up_pairing()
    }

    /// Whether the prompt `number` still waits: not once it is answered,
    /// its plugin took it back, or its plugin is gone.
    pub fn prompt_waits(&self, number: PromptNumber) -> bool {
        self.remote.prompt_waits(number)
    }

    /// Hands the plugin whose open prompt is `to` its user's `reply`, which
    /// goes nowhere else: with that prompt gone, it is dropped.
    pub fn answer_prompt(&self, to: PromptNumber, reply: Reply) {
        self.remote.answer_prompt(to, reply);
    }
}
