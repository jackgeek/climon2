# The web view runs only its own code and xterm.js, compiled into the web monitor

A [web view](../../GLOSSARY.md#web-monitor) holds a signing key that any script on its page can use ([ADR 0018](0018-web-credential-is-a-non-exportable-signing-key.md)), so every line that runs there is trusted with a shell as the user. We decided to keep that code as small and as fixed as we can. The page's HTML, script and styles are compiled into the `climon2-web` executable and served from memory. The only code in the page that climon2 did not write is xterm.js, the terminal emulator that draws session content: the unmodified upstream release, pinned, with its DOM renderer and a closed list of two addons (`fit`, and one for Unicode character widths). Everything else is TypeScript written here, with no UI framework. Bun builds the page: it bundles and runs the page's unit tests, and the TypeScript compiler checks types. Decided on [#1014](https://github.com/jackgeek/climon2/issues/1014).

Built so far ([#1329](https://github.com/jackgeek/climon2/issues/1329)): the page's build by a pinned Bun, and the web monitor serving the built page from memory. The page holds xterm.js with its fit and unicode11 addons, and draws the session its user selects ([#1340](https://github.com/jackgeek/climon2/issues/1340)). The comparison of character widths chose the unicode11 addon: it differs from the monitor library's model on 6,197 code points, xterm.js's own table on 15,883 and the grapheme addon on 147,152. The document states the hash of its script and of its stylesheet, a test runs the page without the permission for inline styles, and the page reports a policy violation over its signed-in connection ([#1367](https://github.com/jackgeek/climon2/issues/1367)). The notification worker, at its one path and in a scope that holds no page, and the policy's one named exception that registers it are built ([#1424](https://github.com/jackgeek/climon2/issues/1424)). Windows builds the same page, byte for byte, by the Bun release pinned for it ([#1432](https://github.com/jackgeek/climon2/issues/1432)); no Windows program serves it yet. The rest is a plan.

## Considered options

- **Loose page files in the version folder**, beside the executable. Rejected. Serving from disk needs path handling that can be got wrong, and the files could drift from the executable they belong to.
- **A UI framework.** Rejected. It adds a tree of packages to the code trusted with the key, for an interface of a few panels.
- **Node with esbuild** in place of Bun. Rejected. It trusts a runtime, a package manager and a separate bundler where Bun is one binary, and npm runs a package's install scripts unless told not to; Bun runs none unless a package is listed.
- **Committing the built page**, so that Cargo alone builds the web monitor. Rejected. It puts generated script that nobody can review into the repository.
- **A patched xterm.js** that needs no inline styles. Rejected. xterm.js writes styles into the page and has no option to avoid it, so the page's content security policy allows inline styles. A fork of a terminal emulator is a larger risk than that allowance, which lets nothing leave the page because the policy allows no other origin.
- **xterm.js's WebGL renderer.** Left out for now. It is more code and a graphics surface, and adding it later changes nothing else here.

## Consequences

- Building `climon2-web` needs Bun on every platform and in CI. Its release binary is pinned by hash in `pins/`, and every package version is locked.
- The page loads one script file and one stylesheet, with xterm.js bundled in. The build identifier that the page states when it connects ([ADR 0012](0012-browser-as-disposable-renderer.md)) is a hash of the built files, so a development rebuild is told apart as a release is.
- The released executable has no mode that reads page files from disk.
- The Unicode width addon is chosen by a test that compares xterm.js's character widths with those of the monitor library's model, so that the two agree on where each character sits.
- A test runs the page under a policy without inline styles and fails once xterm.js no longer needs them, so an upgrade that fixes this tightens the policy.
- The page may not turn text into markup or script, with one named exception. Chromium and Firefox refuse to register the notification worker ([ADR 0020](0020-notifications-use-web-push.md)) under a policy with no exception, so the policy names one, `climon2-worker`, that returns the worker's fixed address whatever it is given ([#1145](https://github.com/jackgeek/climon2/issues/1145)).
- The page's tests in real browsers run on Playwright and Node, both pinned. Neither is needed to build or run climon2, and nothing of them is in the page.
- An xterm.js upgrade is a deliberate change with its own review.
