//! Two events that are one record each and no line on the terminal
//! (resolution #1132, items 2 and 14): a web view that broke the web view
//! protocol, and a public address that its transport withdrew.
use crate::browsers::Paired;
use climon2_core::config::web::Origin;

/// A web view of `paired` sent what the web view protocol does not allow,
/// and is closed for it. Nothing of what it sent is recorded.
pub(crate) fn protocol_violation(paired: &Paired) {
    let (id, name) = (paired.id(), &paired.browser.name);
    tracing::info!(browser = %name, %id, "protocol violation");
}

/// The transport withdrew `address`, which is served no more.
pub(crate) fn address_withdrawn(address: &Origin) {
    tracing::info!(%address, "address withdrawn");
}

#[cfg(test)]
mod tests {
    // Each expectation is written from resolution #1132, items 2 and 14.
    use super::super::tests::recorded;
    use super::*;
    use crate::signin::tests::{HERE, paired_at};

    #[test]
    fn a_violation_and_a_withdrawn_address_are_one_record_each_and_no_line() {
        let phone = paired_at(HERE, "Phone");
        let (log, printed) = recorded(usize::MAX, |_| {
            protocol_violation(&phone);
            address_withdrawn(&Origin::parse("https://reported.example").unwrap());
        });
        let records: Vec<&str> = log.lines().collect();
        let violation = format!("protocol violation browser=\"Phone\" id={}", phone.id());
        assert!(records[0].contains(" INFO "), "{log}");
        assert!(records[0].ends_with(&violation), "{log}");
        assert!(records[1].contains(" INFO "), "{log}");
        let withdrawn = "address withdrawn address=https://reported.example";
        assert!(records[1].ends_with(withdrawn), "{log}");
        assert_eq!(records.len(), 2, "{log}");
        assert_eq!(printed, "");
    }
}
