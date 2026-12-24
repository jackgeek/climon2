# HTTP paths

**Status: agreed in
[#1143](https://github.com/jackgeek/climon2/issues/1143). Implemented so far
([#1329](https://github.com/jackgeek/climon2/issues/1329),
[#1331](https://github.com/jackgeek/climon2/issues/1331)): `GET` and `HEAD`
of the document, of the manifest and of the script, the stylesheet, the font
and the two icons under `/assets/`, each cached as the table says; the
redirect from the two numeric addresses; the refusals 431, 421, 404, 403 and
413; and the headers that every answer carries. With
[#1332](https://github.com/jackgeek/climon2/issues/1332):
[`POST /pair`](post-pair.md) and [`POST /pair/status`](post-pair-status.md),
and the refusals 409 and 400 on those two. With
[#1333](https://github.com/jackgeek/climon2/issues/1333): `GET /socket`, the
upgrade to a WebSocket, and the 10 seconds a connection has to
[sign in](sign-in.md) on it. With
[#1364](https://github.com/jackgeek/climon2/issues/1364): the 10 seconds of
every connection without a credential, whatever it asked for. With
[#1362](https://github.com/jackgeek/climon2/issues/1362):
[`POST /passkey/challenge`](post-passkey-challenge.md) and
[`POST /passkey`](post-passkey.md). With [#1351](https://github.com/jackgeek/climon2/issues/1351): the
listed public addresses, beside `localhost`. With
[#1366](https://github.com/jackgeek/climon2/issues/1366): the answer to a
request for a foreign worker's script. Nothing more of this page is
implemented.**
Every HTTP request a [web monitor](../../../../GLOSSARY.md#web-monitor)
answers. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

No HTTP request carries the credential. Everything below answers without one,
and everything that needs one goes over the [WebSocket](../TERMS.md#websocket)
after it has [signed in](sign-in.md).

## Paths

| Method and path | Answer | Cached |
|---|---|---|
| `GET /` | The document. It states a SHA-384 hash of the script and of the stylesheet, and a browser refuses either file when its bytes are not those. | `no-store` |
| `GET /assets/<name>.<hash>.<extension>` | The script, the stylesheet, the terminal font (regular and bold), the icons (192 and 512 pixels, and maskable) and the logo. `<hash>` is of the file's content. | One year, `immutable` |
| `GET /manifest.webmanifest` | The web app manifest. | `no-store` |
| `GET /notify/worker.js` | The notification worker's script. Its scope is `/notify/`, which holds no page. | `no-store` |
| `GET /socket?build=<build>` | The WebSocket upgrade. | |
| `POST /pair?build=<build>` | Enter a [pairing code](sign-in.md#pairing-with-a-code). | `no-store` |
| `POST /pair/status?build=<build>` | Ask whether the pairing was approved. | `no-store` |
| [`POST /passkey/challenge?build=<build>`](post-passkey-challenge.md) | Ask for a [passkey challenge](sign-in.md#pairing-with-a-passkey). | `no-store` |
| [`POST /passkey?build=<build>`](post-passkey.md) | Pair with a passkey. | `no-store` |

`HEAD` is answered wherever `GET` is, except on `/socket`. A `POST` body and
its answer are one [JSON](../TERMS.md#json) object. An answer has status 200
and a `result` field, refusals of a code or a passkey included.

Two requests are recognised before the path:

- A `GET` or a `HEAD` whose `Host` is `127.0.0.1` or `[::1]`, on any port, is
  redirected with status 307 to the root of `localhost` on the web monitor's
  own port, whatever path it asked for. Any other method there gets the 421.
- A `GET` that a browser marks as fetching a worker's script, with a
  `Service-Worker` header that says `script`, for any target but
  `/notify/worker.js`, is answered with
  [a worker that removes itself](#the-worker-that-removes-itself). It
  removes what another program left at this address. This is recognised
  after the address and in place of the path: the request passes the 421
  and the redirect first, and gets the 413 if it has a body. Its `Origin`
  is not asked for.

## The worker that removes itself

A browser keeps a worker that a page once registered at an address, and
asks for its script again from time to time. The web monitor has one worker
of its own, the notification worker. Any other was left by another program
that answered at this address
([threat model, THR-19](../../threat-model.md#thr-19)). The answer to a
request for its script is status 200,
`Content-Type: text/javascript; charset=utf-8`, `Cache-Control: no-store`,
the headers every answer carries, and exactly this script, whatever the
path:

```js
// climon2: this worker is not the web monitor's own. It removes itself and
// reloads its pages.
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      const pages = await self.clients.matchAll({ type: "window" });
      await self.registration.unregister();
      for (const page of pages) {
        page.navigate(page.url).catch(() => {});
      }
    })(),
  );
});
```

The browser puts it in the place of the worker it held. It unregisters
itself and reloads each page it controls, and those then load from the web
monitor. The page does the rest when it starts
([Lifecycle](README.md#lifecycle)): it unregisters every worker but the
notification worker, which is the registration with the scope `/notify/`
whose every script is `/notify/worker.js`, and deletes every cache. A
page that a worker controls then reloads or stops, and does nothing else.

A browser asks for a worker's script when it chooses to, and may use a
stored copy for up to a day. Until it asks, or until the web monitor's page
loads in that browser, what was left stays.

## Refusals

Checked in this order. Each has one fixed plain-text line as its body, which
repeats nothing from the request.

| Status | When |
|---|---|
| 431 | The request's first line and headers are larger than 32 KiB, or it has more than 64 headers. |
| 421 | `Host`, or a forwarded host header, is neither `localhost` nor a listed [public address](../../../../GLOSSARY.md#web-monitor). The body names climon2 and the `web.addresses` setting. |
| 404 | The path and method are not in the table above. This includes a cross-origin preflight request. |
| 403 | `Origin` is missing or does not match `Host`, on `/socket` or a `POST`. |
| 413 | A `POST` body is larger than 16 KiB, or any other request has a body. |
| 409 | The query is not exactly `build=` and this web monitor's build, on a `POST`. On `/socket` this is close code 4000 instead. |
| 400 | A `POST` body is not the object its path expects, or a request for `/socket` is not a WebSocket upgrade. |

The web monitor compares what a request sent byte for byte. It folds no name
to one case, and decodes, shortens or completes nothing.

- **`Host`.** A request has exactly one `Host` header. It is `localhost`, in
  lower case, alone or followed by `:` and a port from 1 to 65535 with no
  leading zero. Or it is a public address that the `web.addresses` setting
  lists, written as that setting holds it without its `https://`: the host
  name in lower case, followed by `:` and the port only when the port is not
  443. A request with no `Host`, with two, or with any other value gets the
  421. So does a listed name with another port, with port 443 written out,
  or in another case.
- **What is never learned.** The addresses are fixed when the web monitor
  starts. No request adds one or changes one.
- **Forwarded host headers.** These are `X-Forwarded-Host`,
  `X-Original-Host` and a `host` parameter of `Forwarded`. Each one present
  must hold exactly the value of `Host`, or the request gets the 421, even
  when it names another address the web monitor is served at. A forwarded
  header can refuse a request and never admits one.
- **`Origin`.** On `/socket` and on a `POST`, a request has exactly one
  `Origin` header. At `localhost` it is `http://` followed by the value of
  `Host`. At a public address it is `https://` followed by the value of
  `Host`. A missing one, `null`, a repeated one and any other value get the
  403.
- **Transports.** A transport that passes `Host` and `Origin` on as the
  browser sent them works at its listed address. One that rewrites either is
  not supported, and no check is loosened for it: its requests are held to
  the same rules as any other, and fail them.
- **Bodies.** A request declares its body with one `Content-Length` of
  decimal digits. A repeated `Content-Length`, one that is not a number, and
  any `Transfer-Encoding` get the 413, as a body over the cap does.
- **The path.** A file's path is the whole request target: a query after it
  gets the 404. `/socket` and the `POST` paths take a query.

What is not an HTTP request gets no answer, and its connection is closed.

## Headers of every answer

Every answer, the refusals and the redirect included, carries the headers
fixed by
[Define how the web view's assets are served and hardened](https://github.com/jackgeek/climon2/issues/1014),
each once:

| Header | Value |
|---|---|
| `Content-Security-Policy` | `default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; font-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types climon2-worker` |
| `X-Frame-Options` | `DENY` |
| `Cross-Origin-Opener-Policy` | `same-origin` |
| `Cross-Origin-Resource-Policy` | `same-origin` |
| `X-Content-Type-Options` | `nosniff` |
| `Referrer-Policy` | `no-referrer` |
| `X-Robots-Tag` | `noindex, nofollow` |
| `Permissions-Policy` | Every feature it names is denied (`camera=()` and so on), except `clipboard-read`, `clipboard-write`, `publickey-credentials-create`, `publickey-credentials-get`, `fullscreen` and `screen-wake-lock`, which are allowed for the page's own address (`(self)`) and for no other. |
| `Connection` | `close` |

Each answer also states an exact `Content-Type`, its `Content-Length` and a
`Cache-Control`, which is `no-store` for every refusal and for the redirect.
The web monitor answers one request on a connection and then ends its side.
The one exception is the upgrade on `/socket`.

## The upgrade

A request for `/socket` that passes the checks above is a WebSocket upgrade
when it is a `GET` of HTTP/1.1 with exactly one each of `Upgrade: websocket`,
`Connection: Upgrade`, `Sec-WebSocket-Version: 13` and a `Sec-WebSocket-Key`.
Anything else gets the 400.

The answer is `101 Switching Protocols` with `Upgrade`, `Connection` and
`Sec-WebSocket-Accept`, and the headers every answer carries except
`Connection: close`. The web monitor agrees to no subprotocol and no
extension. A message on the socket is 65,536 bytes at most.

The build in the query is checked after the upgrade and not before it,
because a page cannot read an HTTP status. A page of another build gets the
101 and then close code 4000, with nothing sent between.

No answer carries a header that lets another site read it (no
`Access-Control-` header), a `Server` header, `Strict-Transport-Security`, a
cookie or `Service-Worker-Allowed`.

## Limits

A connection without a credential has 10 seconds. At most 64 exist at once,
and the newest takes the place of the oldest. A `/socket` connection counts
until it has signed in. No request is refused for arriving too often.

The 10 seconds run from the moment the web monitor accepted the connection,
and it is then ended with nothing more sent, an answer that was not yet
taken in full included.
