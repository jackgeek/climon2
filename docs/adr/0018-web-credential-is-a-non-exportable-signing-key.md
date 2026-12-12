# A browser's credential is a signing key it cannot export

A browser has no OS identity, so each browser must hold something that proves it belongs to the user of the [web monitor](../../GLOSSARY.md#web-monitor), and whoever holds it has a shell. We decided that the credential is an ECDSA P-256 signing key that the browser generates itself and that page script can use but never export. The web monitor stores only the public key, and on every WebSocket connection it sends a fresh challenge for the browser to sign. No cookie or token is involved, and no HTTP request carries a credential. A browser obtains its key's acceptance by pairing: a one-time code started on the serving machine or in an already-paired browser, confirmed by comparing a check number derived from the new key. Decided on [#236](https://github.com/jackgeek/climon2/issues/236).

## Considered options

- **A session cookie.** Rejected. A browser sends a cookie automatically, which is what cross-site attacks borrow; cookies are shared across ports on `localhost`; and a cookie shown once to an impostor on the port can be replayed ([threat model](../for-humans/threat-model.md), THR-06).
- **A bearer token kept by page script.** Rejected. It can be copied out of the browser and replayed, and the web monitor would hold something that lets a reader of its files pose as a browser (THR-15).
- **Codes from an authenticator app (TOTP) for pairing.** Left out. Its secret must be stored in usable form on the serving machine, and a code can be phished.
- **Approval prompts pushed to paired browsers.** Rejected in favour of pairing that always starts from something the user already controls, so a stranger can start nothing.

## Consequences

- Nothing secret crosses the wire or sits on the serving machine.
- The key is stored per address, so a browser that reaches the web monitor at two addresses is two paired browsers, and a changed address means pairing again.
- Safari deletes a site's stored data, this key included, after seven days of Safari use without a visit. A Home Screen web app avoids that, but a dev tunnel's sign-in does not work in one. A passkey, opted into after pairing, lets such a browser pair again without a code; the web monitor stores only the passkey's public part.
- A key that cannot be exported can still be used by any script running on the page, so the page must load nothing from elsewhere (THR-09).
