# climon2-provider-stand-in

The [provider stand-in](../../GLOSSARY.md#testing) of the
[transport plugin acceptance criteria](../../docs/for-humans/behaviour/transport-plugin/acceptance.md)
(#2415): a test-only program that takes the name of `tailscale`, `devtunnel`,
`ngrok` or `ssh`, plays scripted runs of it and records how it was called and
stopped. It is never shipped, and it depends on no workspace crate.

## In a plugin's test

```rust
let provider = ProviderStandIn::install(Program::Tailscale, folder);
provider.answer(&["version"], Script::read(version));
provider.answer(&["status", "--json"], Script::read(signed_out));
provider.answer(&["serve"], Script::read(serving));

// Start the plugin with `folder` on its PATH, or `provider.path()` as its
// `program` option. Then:
let serve = provider.wait_for_call(&["serve"], 1);
assert_eq!(serve.environment("TS_DEBUG"), None);
serve.wait_until_at("connected");
serve.release("connected");

// Tell the plugin to stop, then:
serve.wait_for_signal(Signal::SigInt);
// Move the plugin's clock to its kill, then:
assert_eq!(serve.wait_for_end(), End::Killed);
```

- **Which script answers.** A plugin calls its provider many times.
  `answer(words, script)` answers every later call whose arguments begin with
  `words`; `&[]` fits every call. The longest words that fit win, and the same
  words again replace their script, which is how a poll sees a sign-in finish.
- **A call that nothing answers** exits with 125, and every later wait of the
  test fails at once, naming its arguments.
- **The record.** `provider.calls()` gives every call in order. Each has its
  `arguments()`, its `pid()`, any `environment(name)`, its `signals()` and its `end()`:
  `Exited`, `Signalled`, `OutputClosed`, `Killed` or `Refused`. All but
  `Killed` are in the record before the process is gone.
- **Before a kill, wait for the signal.** A program killed the moment after a
  signal has no time to record it, so call `wait_for_signal` before you move
  the plugin's clock to its kill.
- **No timers.** Only `release` ends a wait, and dropping the
  `ProviderStandIn` ends every call still playing.

A test of another package finds the stand-in's executable beside its own
build. `cargo test --workspace` builds it; for one package, run
`cargo test -p climon2-provider-stand-in --no-run` first.

## The script format

```json
{
  "program": "tailscale",
  "source": {
    "recorded": {
      "version": "1.104.2",
      "platform": "linux-x86_64",
      "arguments": ["serve", "--https=443", "http://127.0.0.1:8080"]
    }
  },
  "run": [
    { "stdout": "Available within your tailnet:\n" },
    { "wait": "connected" },
    { "stderr": "a warning\n" }
  ],
  "then": "stays",
  "signals": {
    "SIGINT": { "run": [{ "stdout": "closing\n" }], "then": { "exit": 0 } },
    "SIGTERM": { "then": "goes-on" }
  }
}
```

| Key | Meaning |
|---|---|
| `program` | `tailscale`, `devtunnel`, `ngrok` or `ssh`. |
| `source` | Where the script comes from: `recorded`, with the program's version, the platform and the arguments of the run, or `{ "by-hand": "<where its texts were measured>" }`. A script without one is refused. |
| `run` | The steps, in order. `stdout` and `stderr` write exactly their text, line ending included. `starts` starts the stand-in once more, as a program that starts another does: its text is the one argument of that call, which is recorded and answered like any other and can outlive this one. `wait` holds the run until the test releases that name, which stands once in a script. |
| `then` | `{ "exit": <0 to 255> }`, or `"stays"` for a program that runs until it is stopped. |
| `signals` | What SIGHUP, SIGINT or SIGTERM does, or on Windows `CTRL_BREAK`: an optional `run`, then `{ "exit": <code> }`, `"dies"` (the signal ends it) or `"goes-on"` (it ignores the signal). A signal that is not named ends the program. |

`climon2-provider-record` records a script from the real program:
[Recording a provider script](../../docs/for-humans/development.md#recording-a-provider-script).
A script is never replaced by a newer one; both stay, and the plugin passes
both.

## Windows

Playing, the arguments, the environment, waits and kills work the same way.
The only signal is Ctrl+Break, `CTRL_BREAK` in a script and
`Signal::CtrlBreak` in a test; the names of the Unix signals may stand in the
same script and never come. The recording command records only a run that ends
by itself there.
