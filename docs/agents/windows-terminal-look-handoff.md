# Terminal look probes: handoff for a session on the Windows 11 VM

## Start here

You are running on the owner's Windows 11 VM. Your ticket is
[Probe what Windows Terminal and the VS Code terminal give the new look (#1471)](https://github.com/jackgeek/climon2/issues/1471).
Read it first, then `AGENTS.md`, then
[`docs/research/windows-terminal-look.md`](../research/windows-terminal-look.md).

Your job is to **measure**. The probe, its scripts and the research document
are written. Nothing has run on Windows: the session that wrote them ran on
Linux, had no Windows machine, no PowerShell and no GUI terminal, and never
parsed a script. Every "Expected" in the research document comes from
reading Windows Terminal's, VS Code's and xterm.js's source, or from runs in
tmux and in xterm.js's headless build on Linux.

- A measurement that contradicts an expectation is the most valuable result
  you can bring. Record it, and tell the owner in your report: #1509 asserts
  what you find.
- A script that fails to run is a different matter: fix the script, and say
  in your commit what was wrong.

## Where #1471 sits

- **The spec.** [#1455](https://github.com/jackgeek/climon2/issues/1455), the
  TUI's new look. Its amendment is
  [PR #1458](https://github.com/jackgeek/climon2/pull/1458), branch
  `spec/1455-tui-web-look`. It states two limits already: a host without the
  colour replies or 24-bit colour gets reversed highlights and no backdrop
  (CHR-11, DRW-02, STA-09), and a host without a title stack keeps
  `🔗 climon2` after exit (NOT-04,
  `docs/for-humans/protocol/monitor-host/title.md`).
- **Who uses your facts.** [#1509](https://github.com/jackgeek/climon2/issues/1509)
  runs every new and amended TUI scenario on Windows, with the Windows forms
  your facts require stated in the spec and the Windows pages.
- **Precedent.** #545 and #1431 probed Windows facts the same way. Their
  handoffs are [`windows-link-probes-handoff.md`](windows-link-probes-handoff.md)
  and `windows-web-probes-handoff.md` (PR #1552).

## How to work

1. Work in a worktree under `..\climon2.worktrees\`, on branch
   `tui-look/1471-terminal-probe` if its pull request is still open, or on a
   new `tui-look/1471-<slug>` cut from `origin/feature/tui-look`.
2. Build the probe: in `probes\terminal-look`,
   `cargo build --release --locked`.
3. Run `scripts\environment.ps1` once, from any PowerShell 7.
4. **Windows Terminal.** Open a new Windows Terminal window with its
   default profile, maximise it, and in it run:

   ```powershell
   pwsh -NoProfile -File <repo>\probes\terminal-look\scripts\look.ps1 -HostName wt
   ```

   Keep your hands off the mouse and keyboard until it prints `done`, about
   two minutes. It clicks and drags inside the window by itself.
5. **VS Code.** Open VS Code with its default settings on any folder,
   open an ordinary integrated terminal (Ctrl+\`, not a task terminal: a
   task terminal's tab shows the task's name), maximise the panel, and run
   the same command with `-HostName vscode`.
6. If the mouse record shows no reports at all for the plain click, the
   synthetic input did not reach the host. Run that host again with
   `-ByHand`: the probe then asks for each gesture and waits for Enter.
7. Read every result: `results\<host>-<time>\probe.jsonl`,
   `sampler.jsonl` and the pictures. Look at the glyph pictures yourself as
   well as at the scan's numbers. Fill each "Result" in the research
   document and its Environment section, and move each fact in its table to
   measured. Add a Surprises section at the top if anything contradicts an
   expectation.
8. Write the limits the facts imply into
   [`docs/for-humans/windows/qualification.md`](../for-humans/windows/qualification.md)
   (the section on the new look) and, where a promise changes, into the
   spec page that makes it. If a fact needs a check a person makes in the
   real application, propose a manual checklist item: its ID comes from the
   coordinator, never guessed.
9. Commit the results, the documents and any script fix. Each commit says
   why, what and how you proved it, and ends with `(#1471)`. Push to the
   open pull request, or open one into `feature/tui-look` with the `pr`
   skill.

Owner rules that `AGENTS.md` does not spell out:

- Commits and pull requests carry no AI attribution lines: no
  `Co-Authored-By` trailer and no "Generated with" footer.
- Push only your own branch, with ordinary pushes. Pull requests land
  through the coordinator.
- When a permission prompt is denied, stop and report it. Leave the action
  undone.
- The repository and its issues are public. Write what the terminals do and
  what climon2 promises. A results file must hold nothing private: the
  scripts record only the host settings that matter, and window titles
  during the run.

## What the probes touch

- **The clipboard.** The probe sets it several times. Nothing else on the
  machine changes: no setting, no file outside `results\`, no install.
- **The VM is also a runner.** It hosts `climon2-windows-vm`, which runs the
  Windows gate. No probe here measures time, so a running job does not
  spoil a result, but the synthetic clicks go to whatever window is in
  front: start a run only when no other window will come to the front.
- **Never read or use `C:\c2runner\.env`.**

## Done means

- Every fact in the research document's table is measured in both hosts,
  or named on the pull request with the reason it is open.
- The research document gives the Windows build and the hosts' versions,
  and the raw output is in `probes/terminal-look/results/`.
- The Windows pages state the limits the facts imply.
- A comment on #1471 gives each fact's result in one line for each host,
  links the pull request, and lists any contradiction for the owner.

## Suggested skills

- `research`, for the measurements and the research document.
- `writing-for-humans`, for the Windows pages.
- `pr`, for the pull request body.
- `ub-mode`, for any change to the probe.
