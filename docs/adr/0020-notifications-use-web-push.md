# Notifications use Web Push, with the push service as a limited third party

The owner requires that a [web view](../../GLOSSARY.md#web-monitor) which is not in front, such as one on a locked phone, still tells the user when a session needs attention. A page that is not running cannot do that itself, so we decided that the [web monitor](../../GLOSSARY.md#web-monitor) sends [notifications](../../GLOSSARY.md#web-monitor) by Web Push: it encrypts each one to the receiving browser and hands it to that browser vendor's [push service](../../GLOSSARY.md#web-monitor) (Apple, Google, Mozilla or Microsoft), signed with a VAPID key of its own. This makes the push service a second kind of third party, makes the web monitor an outbound HTTPS client, and leaves keys, a small script and notification text in the browser; the [threat model](../for-humans/threat-model.md) is amended to say so. Notifications are off until the user turns them on in a paired browser. Decided on [#927](https://github.com/jackgeek/climon2/issues/927), from the findings of [#926](https://github.com/jackgeek/climon2/issues/926).

## Considered options

- **No notifications.** Rejected by the owner. The threat model would stay as it was, but a phone in a pocket would learn nothing until the user opened the web view.
- **Notifications only while the page is open**, raised by the page itself. Rejected: a phone suspends the page within seconds of locking, which is exactly when the notification is wanted.
- **Fixed text only**, such as `A session needs attention`. Rejected by the owner as the default: the point of a notification on a lock screen is to tell which session it is about. It remains as a switch per paired browser.
- **A relay of our own, or a self-hosted notification service.** Rejected: browsers accept pushes only from their vendor's push service, so any other route needs a native app.

## Consequences

- A push service learns that the web monitor exists, the serving machine's IP address, and when, how often and to which device it sends. It cannot read, alter or forge a notification, but it can drop, delay, reorder or repeat one. Every notification is padded to one size and none carries a `Topic` header, so a push service cannot tell sessions apart.
- A notification says the session's name, its title and its status. A session, or a relay offering it, chooses the first two, so either can put its own words on the user's lock screen. The web monitor sends them as plain text with control and direction-override characters removed.
- A notification proves nothing. Tapping one opens the web view, which signs in with its credential as always. A transport provider and a push service acting together could forge one, and a forged notification can open any URL.
- Safari removes a subscription after a few pushes that show nothing, so the browser side always shows what it receives and every decision to withhold a notification is made in the web monitor before sending.
- The address to send to comes from the browser. The web monitor sends only over HTTPS to the push services' known hosts and to hosts the user lists, and never follows a redirect.
- The web monitor's files now hold a VAPID private key and, for each subscribed browser, an address and a secret. Whoever copies them can send notifications to those browsers until the user revokes everything, and still cannot sign in.
- On an iPhone, Web Push exists only in a Home Screen web app, which is its own paired browser.
- Nothing here was run on a device. [Try Web Push on real devices through live tunnels](https://github.com/jackgeek/climon2/issues/1012) is the ticket for that.
