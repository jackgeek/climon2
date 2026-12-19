# HTTP paths

**Status: agreed in
[#1143](https://github.com/jackgeek/climon2/issues/1143). Implemented so far
([#1329](https://github.com/jackgeek/climon2/issues/1329)): `GET` and `HEAD`
of the document, of the manifest and of the script, the stylesheet, the font
and the two icons under `/assets/`, each cached as the table says, and the
404 refusal for everything else. Nothing more of this page is implemented.**
Every HTTP request a [web monitor](../../../../GLOSSARY.md#web-monitor)
answers. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

No HTTP request carries the credential. Everything below answers without one,
and everything that needs one goes over the [WebSocket](../TERMS.md#websocket)
after it has [signed in](sign-in.md).

## Paths

| Method and path | Answer | Cached |
|---|---|---|
| `GET /` | The document. | `no-store` |
| `GET /assets/<name>.<hash>.<extension>` | The script, the stylesheet, the terminal font (regular and bold), the icons (192 and 512 pixels, and maskable) and the logo. `<hash>` is of the file's content. | One year, `immutable` |
| `GET /manifest.webmanifest` | The web app manifest. | `no-store` |
| `GET /notify/worker.js` | The notification worker's script. Its scope is `/notify/`, which holds no page. | `no-store` |
| `GET /socket?build=<build>` | The WebSocket upgrade. | |
| `POST /pair?build=<build>` | Enter a [pairing code](sign-in.md#pairing-with-a-code). | `no-store` |
| `POST /pair/status?build=<build>` | Ask whether the pairing was approved. | `no-store` |
| `POST /passkey/challenge?build=<build>` | Ask for a [passkey challenge](sign-in.md#pairing-with-a-passkey). | `no-store` |
| `POST /passkey?build=<build>` | Pair with a passkey. | `no-store` |

`HEAD` is answered wherever `GET` is, except on `/socket`. A `POST` body and
its answer are one [JSON](../TERMS.md#json) object. An answer has status 200
and a `result` field, refusals of a code or a passkey included.

Two requests are recognised before the path:

- A `GET` whose `Host` is `127.0.0.1` or `[::1]` is redirected with status 307
  to the root of `localhost` on the web monitor's own port.
- A request a browser marks as fetching a worker script, for any path but
  `/notify/worker.js`, is answered with a worker that unregisters itself and
  reloads its pages. It removes what another program left at this address.

## Refusals

Checked in this order. Each has one fixed body that repeats nothing from the
request.

| Status | When |
|---|---|
| 431 | The request headers are larger than 32 KiB. |
| 421 | `Host`, or a forwarded host header, is neither `localhost` nor a listed [public address](../../../../GLOSSARY.md#web-monitor). The body names climon2 and the `web.addresses` setting. |
| 404 | The path and method are not in the table above. This includes a cross-origin preflight request. |
| 403 | `Origin` is missing or does not match `Host`, on `/socket` or a `POST`. |
| 413 | A `POST` body is larger than 16 KiB, or any other request has a body. |
| 409 | `build` is missing or is not this web monitor's, on a `POST`. On `/socket` this is close code 4000 instead. |
| 400 | A `POST` body is not the object its path expects. |

Every answer, these included, carries the headers fixed by
[Define how the web view's assets are served and hardened](https://github.com/jackgeek/climon2/issues/1014).

## Limits

A connection without a credential has 10 seconds. At most 64 exist at once,
and the newest takes the place of the oldest. A `/socket` connection counts
until it has signed in. No request is refused for arriving too often.
