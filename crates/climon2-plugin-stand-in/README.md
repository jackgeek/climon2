# climon2-plugin-stand-in

The [plugin stand-in](../../GLOSSARY.md#testing) of the
[transport plugin acceptance criteria](../../docs/for-humans/behaviour/transport-plugin/acceptance.md)
as a program (#2396): a test-only transport plugin that keeps the contract
exactly, or with the one defect its test chose. It is never shipped, and it
depends on no workspace crate.

## In a test

```rust
let stand_in = PluginStandIn::new();
stand_in.install(&plugins_folder, "foo", EVERYTHING);
stand_in.next(Behaviour::exact().stop(Stop::Ignores).with_child());

// Have the code under test start the plugin `foo`. Then:
let run = stand_in.wait_for_run(1);
assert_eq!(run.started().arguments, ["serve"]);
let start = run.wait_for_message("start");
let child = run.wait_for_child();

// Have the code under test stop the plugin and move its clock. Then:
run.wait_until_gone();
child.wait_until_gone();
```

- **Installing.** `install(folder, name, metadata)` copies the program to
  `climon2-transport-<name>` in `folder` and writes its metadata file beside
  it. `EVERYTHING` is a metadata file with every role. A test that moves the
  file, or reaches it through a link, tells the stand-in with `place`.
- **Behaviour.** `next` queues the behaviour of one start. A start with
  nothing queued does what `always` says, or is exact. `Behaviour` chooses what the stand-in supports,
  how it treats `hello`, `start`, `resolve` and `stop`, whether it starts a
  child that ignores every signal it can (`with_child`), whether that child
  also holds the plugin's stdout open (`sharing_output`), and whether it stops reading its
  input. `knowing` names the options it accepts, so that it refuses any
  other, and `with` gives it one `Defect`. On Windows `prying` has it and its
  child write to their console's screen and read what is typed there, and
  `breaking_away` has it ask for a child outside its job. `by_hand` says what a run with no
  `serve` does.
- **A run.** Each time the program is run, in any way, is a `Run`:
  `started()` says how (program, arguments, environment, working directory
  and open descriptors), `heard()` what the host wrote to it. A test makes
  it write with `say`, `send`, `notify`, `complain`, `acknowledge` and
  `offer`, and ends it with `crash`.
- **Waiting.** Every `wait_` method returns when the thing has happened and
  fails the test after five minutes of real time. Nothing else in the crate
  reads a clock.

## After every scenario

`check(homes, texts, secrets)` is the blanket check of the acceptance
criteria. It fails when a run or a child of a run still answers, when the
console of one had a window, when a file under one of `homes` holds one of `secrets`, or when one of `texts`,
the scenario's logs and screens, does. A test calls it last, or from the
`Drop` of its scenario.

Whatever its defect, a stand-in and its child exit when their test's
connection closes, so a failed or killed test leaves no process behind. The
file that tells a program where its test listens is in the temporary
folder, and is removed with the `PluginStandIn`.
