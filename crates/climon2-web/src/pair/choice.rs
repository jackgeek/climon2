//! Which address `c2 web pair` pairs a browser at (resolution #1142,
//! item 9): the one `--address` names, `localhost` or a public one that
//! the web monitor serves; else its one public address; else, with several, the one the user
//! chooses by its number; and `localhost` when it has none. Pure: the
//! question is asked and answered at the command's terminal
//! ([`super::dialogue`]).
use crate::answers;
use climon2_core::{config::web::Origin, web::PairAt};

/// What is known of the address before anything is asked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Choice {
    /// The pairing is for this address.
    At(String),
    /// The user chooses one of these public addresses, of which there
    /// are two or more.
    Among(Vec<Origin>),
}

/// The choice for a web monitor on `port` that serves the public
/// addresses `served`, when `--address` named `named`. An address that
/// the web monitor does not serve is refused with the reason given.
pub(crate) fn choice(
    named: Option<&PairAt>,
    served: &[Origin],
    port: u16,
) -> Result<Choice, String> {
    match named {
        Some(PairAt::Localhost) => Ok(Choice::At(answers::localhost(port))),
        Some(PairAt::Public(named)) => public(named, served),
        None => Ok(offered(served, port)),
    }
}

/// The choice when the public address `named` was named: that one, when it
/// is one of `served`.
fn public(named: &Origin, served: &[Origin]) -> Result<Choice, String> {
    if served.contains(named) {
        return Ok(Choice::At(named.to_string()));
    }
    Err(unserved(named, served))
}

/// The choice when no address was named: `localhost` with no public
/// address, the only one, or one of several.
fn offered(served: &[Origin], port: u16) -> Choice {
    match served {
        [] => Choice::At(answers::localhost(port)),
        [only] => Choice::At(only.to_string()),
        several => Choice::Among(several.to_vec()),
    }
}

/// Why `named` cannot be paired at, with what can be.
fn unserved(named: &Origin, served: &[Origin]) -> String {
    let refused = format!("the web monitor that is running does not serve {named}");
    if served.is_empty() {
        return format!("{refused}: it has no public address");
    }
    let served: Vec<String> = served.iter().map(Origin::to_string).collect();
    format!("{refused}; its public addresses: {}", served.join(", "))
}

/// The question that lists `served` by number.
pub(crate) fn question(served: &[Origin]) -> String {
    let mut text = format!("The web monitor has {} public addresses:\n", served.len());
    for (number, address) in (1..).zip(served) {
        text.push_str(&format!("  {number}  {address}\n"));
    }
    text.push_str(&again(served));
    text
}

/// What asks for a number, the first time and after an answer that is
/// none.
pub(crate) fn again(served: &[Origin]) -> String {
    let most = served.len();
    format!("Pair at which one? Type its number, 1 to {most}, and press Enter: ")
}

/// The address of `served` that `line`, the user's answer, chooses: its
/// number as the question lists it, in plain digits, with spaces around
/// it or none. None for anything else.
pub(crate) fn answered<'a>(line: &[u8], served: &'a [Origin]) -> Option<&'a Origin> {
    let digits = line.trim_ascii();
    let plain = digits.first() != Some(&b'0') && digits.iter().all(u8::is_ascii_digit);
    let number: usize = std::str::from_utf8(digits).ok()?.parse().ok()?;
    served.get(number.checked_sub(1)?).filter(|_| plain)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        super::{
            Input,
            approval::tests::WIDE,
            dialogue::{
                Dialogue, NOT_CHOSEN, Step, WENT_AWAY,
                tests::{BUILD, ended, failed, hello, keys, stopped_by},
            },
        },
        *,
    };
    use serde_json::json;

    pub(crate) fn origins(addresses: &[&str]) -> Vec<Origin> {
        let parsed = addresses.iter().map(|address| Origin::parse(address));
        parsed.map(Option::unwrap).collect()
    }

    const ONE: &str = "https://web.example.com";
    const TWO: &str = "https://tunnel.example.net:8443";

    /// C9: with no public address the pairing is at `localhost` on the
    /// web monitor's own port, with one it is at that one, and with
    /// several the user is asked. `--address` settles it when the web
    /// monitor serves the address named, whether it has one or several.
    #[test]
    fn the_address_is_localhost_the_only_public_one_or_the_users_choice() {
        let at = |address: &str| Ok(Choice::At(address.to_owned()));
        assert_eq!(choice(None, &[], 7280), at("http://localhost:7280"));
        assert_eq!(choice(None, &[], 7301), at("http://localhost:7301"));
        assert_eq!(choice(None, &origins(&[ONE]), 7280), at(ONE));
        let both = origins(&[ONE, TWO]);
        assert_eq!(choice(None, &both, 7280), Ok(Choice::Among(both.clone())));
        let three = origins(&[ONE, TWO, "https://c.example"]);
        assert_eq!(choice(None, &three, 7280), Ok(Choice::Among(three.clone())));

        let public = |origin: &Origin| PairAt::Public(origin.clone());
        for named in &both {
            let chosen = choice(Some(&public(named)), &both, 7280);
            assert_eq!(chosen, at(&named.to_string()));
        }
        assert_eq!(choice(Some(&public(&both[0])), &both[..1], 7280), at(ONE));
        for served in [&both[..], &both[..1], &[]] {
            let chosen = choice(Some(&PairAt::Localhost), served, 7301);
            assert_eq!(chosen, at("http://localhost:7301"));
        }
    }

    /// C9: an address the web monitor does not serve is refused, with the
    /// addresses it does serve, and nothing is asked.
    #[test]
    fn an_address_the_web_monitor_does_not_serve_is_refused() {
        let both = origins(&[ONE, TWO]);
        let other = &PairAt::Public(Origin::parse("https://other.example").unwrap());
        assert_eq!(
            choice(Some(other), &both, 7280),
            Err(
                "the web monitor that is running does not serve https://other.example; its \
                 public addresses: https://web.example.com, https://tunnel.example.net:8443"
                    .to_owned()
            )
        );
        assert_eq!(
            choice(Some(other), &both[1..], 7280),
            Err(
                "the web monitor that is running does not serve https://other.example; its \
                 public addresses: https://tunnel.example.net:8443"
                    .to_owned()
            )
        );
        assert_eq!(
            choice(Some(other), &[], 7280),
            Err(
                "the web monitor that is running does not serve https://other.example: it has \
                 no public address"
                    .to_owned()
            )
        );
    }

    /// C9: the question lists the addresses by number, from 1, in the web
    /// monitor's order.
    #[test]
    fn the_question_lists_the_addresses_by_number() {
        let both = origins(&[ONE, TWO]);
        assert_eq!(
            question(&both),
            "The web monitor has 2 public addresses:\n\
             \x20 1  https://web.example.com\n\
             \x20 2  https://tunnel.example.net:8443\n\
             Pair at which one? Type its number, 1 to 2, and press Enter: "
        );
        assert_eq!(
            again(&origins(&[ONE, TWO, "https://c.example"])),
            "Pair at which one? Type its number, 1 to 3, and press Enter: "
        );
    }

    /// C9: only a number of the list chooses, as it is typed on a line of
    /// its own. Nothing else chooses anything.
    #[test]
    fn only_a_number_of_the_list_chooses_an_address() {
        let sixteen: Vec<String> = (1..=16).map(|n| format!("https://a{n}.example")).collect();
        let sixteen = origins(&sixteen.iter().map(String::as_str).collect::<Vec<_>>());
        for (line, chosen) in [
            (&b"1\n"[..], 0),
            (b"2\n", 1),
            (b"9", 8),
            (b"10\r\n", 9),
            (b"16\n", 15),
            (b"  3 \n", 2),
        ] {
            assert_eq!(answered(line, &sixteen), Some(&sixteen[chosen]), "{line:?}");
        }
        for line in [
            &b"\n"[..],
            b"",
            b"0\n",
            b"17\n",
            b"01\n",
            b"+1\n",
            b"-1\n",
            b"1.\n",
            b"1 2\n",
            b"one\n",
            b"001\n",
            b"\x1b[A\n",
            b"\xff\n",
            b"18446744073709551617\n",
        ] {
            assert_eq!(answered(line, &sixteen), None, "{line:?}");
        }
        let both = origins(&[ONE, TWO]);
        assert_eq!(answered(b"2\n", &both), Some(&both[1]));
        assert_eq!(answered(b"3\n", &both), None);
    }

    fn pair(address: &str) -> Vec<Step> {
        vec![Step::Send(json!({ "type": "pair", "address": address }))]
    }

    /// A dialogue that asked which of [`ONE`] and [`TWO`] to pair at.
    fn asked() -> Dialogue {
        let both = origins(&[ONE, TWO]);
        let mut dialogue = Dialogue::at(Choice::Among(both.clone()), BUILD);
        let asked = dialogue.take(hello(BUILD), WIDE);
        assert_eq!(asked, [Step::Ask(question(&both))]);
        dialogue
    }

    /// WCMD-03 (C9): with several public addresses the command asks
    /// which one, once the web monitor is known to be of its build. An
    /// answer that is no number of the list is asked again and starts
    /// nothing. The number of an address starts the pairing for it, and
    /// nothing typed after that is an answer.
    #[test]
    fn with_several_addresses_the_pairing_is_started_for_the_one_chosen() {
        let both = origins(&[ONE, TWO]);
        let mut dialogue = asked();
        for line in [&b"\n"[..], b"3\n", b"0\n", b"yes\n", b"\t\r"] {
            let again = [Step::Ask(again(&both))];
            assert_eq!(dialogue.take(keys(line), WIDE), again, "{line:?}");
        }
        assert_eq!(dialogue.take(Input::Resized, WIDE), []);
        assert_eq!(dialogue.take(keys(b"2\n"), WIDE), pair(TWO));
        assert_eq!(dialogue.take(keys(b"1\n"), WIDE), []);
        assert_eq!(dialogue.take(Input::Left, WIDE), []);

        assert_eq!(asked().take(keys(b"1\n"), WIDE), pair(ONE));
    }

    /// WCMD-03 (C9): an address that is settled is asked for nothing:
    /// the pairing is started for it at once.
    #[test]
    fn a_settled_address_is_not_asked_for() {
        for address in ["http://localhost:7280", ONE] {
            let mut dialogue = Dialogue::at(Choice::At(address.to_owned()), BUILD);
            assert_eq!(dialogue.take(hello(BUILD), WIDE), pair(address));
        }
    }

    /// At the question nothing is started yet. Input that ends there ends
    /// the command with its reason, a signal ends it as a shell reports
    /// it, and so does the web monitor going away or ending the
    /// connection. A web monitor of another build is asked nothing, and
    /// neither is the user.
    #[test]
    fn the_question_can_end_the_command_and_starts_nothing() {
        assert_eq!(asked().take(Input::Left, WIDE), failed(NOT_CHOSEN));
        assert_eq!(
            NOT_CHOSEN,
            "no address was chosen, so no pairing was started"
        );
        assert_eq!(asked().take(Input::Stopped(2), WIDE), stopped_by(2));
        assert_eq!(asked().take(Input::Lost, WIDE), failed(WENT_AWAY));
        assert_eq!(
            asked().take(ended("cancelled"), WIDE),
            failed("the pairing was cancelled; no browser was paired")
        );

        let both = origins(&[ONE, TWO]);
        let mut dialogue = Dialogue::at(Choice::Among(both), BUILD);
        let steps = dialogue.take(hello("fedcba9876543210"), WIDE);
        assert!(!steps.iter().any(|step| matches!(step, Step::Ask(_))));
        assert_eq!(steps.len(), 3, "{steps:?}");
    }
}
