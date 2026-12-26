# What GitHub Pages can serve at climon.org/demo

Findings for [#2498](https://github.com/jackgeek/climon2/issues/2498) on the
[browser-only demo map](https://github.com/jackgeek/climon2/issues/2497),
2026-12-26. No demo deployed.

**Use `demo/index.html` in the existing Pages artifact.** Give visitors
`https://climon.org/demo`; expect a redirect to `https://climon.org/demo/`.
Use the slash form as the canonical URL, with `./` assets or module-relative
URLs. Keep view changes in memory or in a fragment, not routes that need a
server rewrite. No homepage link, domain change or second site is needed.
The slash behavior is inferred from live directories, not yet verified for
the demo itself.

## What publishes

The [Pages API](https://api.github.com/repos/jackgeek/climon2/pages)
returned `build_type: workflow`, `cname: climon.org`, `https_enforced: true`
and `html_url: https://climon.org/`. The [successful deployment](https://github.com/jackgeek/climon2/actions/runs/51969498757/job/160681524523)
of `04cac77c` points there too. The artifact root maps to `/`, not `/climon2/`.
The site and Pages workflow were unchanged at `origin/main` `ae13fdef`.

The [workflow](https://github.com/jackgeek/climon2/blob/ae13fdeffd7c5661c3929b1cd3bc31148c5c5f53/.github/workflows/pages.yml)
tests on PRs and main pushes touching `site/**`, `tools/test-pages.py` or
the workflow itself, and on manual dispatch. Only main, never a PR, can
deploy after tests. That job checks out afresh and uploads the whole
[site directory](https://github.com/jackgeek/climon2/tree/ae13fdeffd7c5661c3929b1cd3bc31148c5c5f53/site)
as-is. Prebuilt `site/demo/` would be included. A build in the test job alone
would **not** ship; generated files need to reach the uploaded tree and
inputs outside those paths need trigger coverage. Preserve the other files.

The [current test](https://github.com/jackgeek/climon2/blob/ae13fdeffd7c5661c3929b1cd3bc31148c5c5f53/tools/test-pages.py)
walks HTML recursively and checks local `src` and `href` files for nonzero
size. It tries `.html` for extensionless links, not directory indexes.
It won't prove that dynamic imports, worker scripts or Wasm load, or that
HTTP redirects and headers are correct.

## What the hosts actually returned

GETs around 20:17 UTC, without following redirects. Recheck with
`curl -sS -D - -o /dev/null URL`. These are observations, not a cache or
header guarantee.

| URL on `https://climon.org` | Result |
| --- | --- |
| [Root](https://climon.org/) and [favicon](https://climon.org/favicon.png) | 200 `text/html; charset=utf-8` and 200 `image/png`; each body matched the tracked file byte for byte. |
| [`/.well-known`](https://climon.org/.well-known) | 301 to `https://climon.org/.well-known/`; the directory has no index and the slash URL returned 404. |
| [Nested JSON](https://climon.org/.well-known/microsoft-identity-association.json) | 200 `application/json; charset=utf-8`. |
| [`/demo`](https://climon.org/demo) and [`/demo/`](https://climon.org/demo/) | Both 404 HTML. The error page's restrictive Content-Security-Policy was **not** on the root page. |

The three 200s had `Cache-Control: max-age=600`, `ETag`, `Last-Modified`
and `Vary: Accept-Encoding`; the 301 also had `max-age=600`. The root
returned 304 for `If-None-Match: "6b2fe15f-c80"`. Expect [fresh cached
responses](https://www.rfc-editor.org/rfc/rfc9111.html#section-4.2) across a
release. Fingerprint dependent files and keep old versions reachable for
stale HTML and open tabs; don't promise instant updates or offline use.

No `.wasm`, JS or CSS file was present to measure on this site.
[GitHub's MIME rules](https://docs.github.com/en/pages/getting-started-with-github-pages/creating-a-github-pages-site#mime-types-on-github-pages)
use [mime-db](https://github.com/jshttp/mime-db/blob/ba120a7f71bc8ab7d5299e88c0049063239029a7/db.json)
(`.css` → `text/css`, `.js` → JavaScript, `.wasm` → `application/wasm`),
without per-repo overrides. On **another Pages origin**, MDN's
[example directory](https://mdn.github.io/webassembly-examples/js-api-examples)
gave 301 to the slash URL, then 200 HTML. Its
[simple.wasm](https://mdn.github.io/webassembly-examples/js-api-examples/simple.wasm)
gave 200 `application/wasm`, 83 bytes beginning `00 61 73 6d 01 00 00 00`.
[Wasm streaming](https://www.w3.org/TR/wasm-web-api-2/) requires this MIME
type without parameters. If chosen, verify status and type before streaming;
for a successful binary response with a different type, [instantiate the
bytes](https://www.w3.org/TR/wasm-js-api-2/) instead. Don't mistake 404 HTML
for a module.

## What the browser can rely on

- Root had `Access-Control-Allow-Origin: *`, **no** Cross-Origin-Opener-Policy
  or Cross-Origin-Embedder-Policy. CORS is not [cross-origin isolation](https://html.spec.whatwg.org/multipage/browsers.html#the-coop-headers).
  No configurable response-header step appears in this workflow. Don't depend
  on custom headers, `crossOriginIsolated`, [shared memory](https://html.spec.whatwg.org/multipage/structured-data.html#structuredserializeinternal)
  or Wasm threads. Plain JS or single-threaded Wasm can use a same-origin
  [dedicated worker](https://html.spec.whatwg.org/multipage/workers.html)
  and messages without shared memory or a service worker.
- If needed, register `/demo/sw.js` over HTTPS with scope `/demo/`, its
  [default and usual maximum](https://www.w3.org/TR/service-workers/#service-worker-allowed).
  Don't depend on `Service-Worker-Allowed` to widen it. This covers clients
  under `/demo/`, not `/demo` before redirection or `/`. Scope limits which
  pages it controls, **not** every URL those pages fetch. Avoid unrelated
  fetches and don't clear other caches. Paths are not separate [origins](https://html.spec.whatwg.org/multipage/browsers.html#origins);
  namespace any [storage](https://storage.spec.whatwg.org/) and remember
  [notification permission](https://notifications.spec.whatwg.org/#permissions)
  is not demo-only.
- [Pages is static](https://docs.github.com/en/pages/getting-started-with-github-pages/what-is-github-pages).
  Unlinked files remain public. No real credentials, sessions, monitor
  connection or push sender: use an in-page preview, not a claim of
  [production delivery](../adr/0020-notifications-use-web-push.md). This is
  not the [loopback service](../adr/0017-web-monitor-serves-plain-http-on-loopback.md)
  or a change to the [production code policy](../adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md).

[GitHub's limits](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits)
apply to the **whole site**: 1 GB published, 10 minutes to deploy, soft
100 GB/month bandwidth, possible 429s. The soft ten builds/hour limit
exempts custom Actions workflows. Measure cold transfer size before setting
a budget; actual traffic, compression and cache hits are unknown.

**Still to verify on publication:** GET both spellings, follow the redirect,
reload directly, inspect actual asset types and cache headers, and exercise
any chosen module and worker in browsers under `/demo/`. Check that root
remains unchanged and outside demo worker control. A local static server
alone cannot establish the published headers.
