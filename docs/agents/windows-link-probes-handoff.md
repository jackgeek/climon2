# Windows link probes: handoff for a session on the Windows 11 VM

## Start here

You are running on the owner's Windows 11 VM. Your ticket is
[Probe Windows facts for monitor links and record Windows link security (#545)](https://github.com/jackgeek/climon2/issues/545).
Its body lists the six probes, the acceptance criteria and the full draft of
ADR 0013. Read it first, then `AGENTS.md`.

Your job is to **measure**. You record what Windows does, and you turn the
measurements into the research document and ADR 0013. The owner already made
the decisions the ADR records (2026-11-28). A measurement that contradicts one
is the most valuable result you can bring: report it to the owner and leave
that decision open in the ADR. Never adjust a probe until it agrees.

The session that wrote this ran on Linux and has never run anything on
Windows. Every expectation in #545 comes from reading documentation.

## Where #545 sits

- **The spec.** [#488](https://github.com/jackgeek/climon2/issues/488), monitor
  links. On 2026-11-28 the owner widened it to Windows at both ends: a Windows
  relay serves its sessions, and a Windows hub monitor pairs with and drives
  relays. The Windows work is Stack W, tickets #544 to #553. Its cadence is in
  [the Stack W comment](https://github.com/jackgeek/climon2/issues/488#issuecomment-7240663173).
- **Your neighbours.** #546 (key storage) and #547 (link sockets, the home
  lock and the host name) are built on your measurements, and both are blocked by you
  and by #544. #544, Windows CI and the Windows gate for Stack W, is
  [PR #554](https://github.com/jackgeek/climon2/pull/554), open and green.
- **Precedent.** #300 probed the Windows port's lifecycle facts the same way.
  Its handoff is [`windows-probe-handoff.md`](windows-probe-handoff.md), and its
  results are on the `research/windows-probes` branch. Reuse its method; its
  facts are about sessions, not links.
- **Existing Windows security.** ADR 0003, "Private files and folders",
  defines the private descriptor that ADR 0013 extends to `links/`. The code
  is `crates/climon2-platform/src/private/windows.rs`.

## How to work

A coordinator session on Linux owns `feature/monitor-links`. It merges pull
requests and runs the gates. Work alongside it like this:

1. Work in a worktree under `..\climon2.worktrees\`, on branch
   `monitor-links/win-545-link-probes`, cut from `origin/feature/monitor-links`.
2. Commit the probe scripts under `probes/`, the measurements in
   `docs/research/windows-link-probes.md`, and ADR 0013 as
   `docs/adr/0013-windows-link-security.md`. Number 0012 is taken by open
   PR #485. Add the ADR 0003 seam-list line the acceptance criteria name. Each
   commit says why, what and how you proved it, and ends with `(#545)`.
3. Open a pull request into `feature/monitor-links` with "Part of #488" and
   "Resolves #545", using the `pr` skill. The coordinator lands it once its CI
   is green, alongside #544, #546 and #547.

Owner rules this repository's `AGENTS.md` does not spell out:

- Commits and pull requests carry no AI attribution lines: no
  `Co-Authored-By` trailer, no "Generated with" footer.
- Push only your own branch, with ordinary pushes. Pull requests land through
  the coordinator.
- When a permission prompt is denied, stop and report it. Leave the action
  undone.

## The VM is also a runner

This VM hosts the self-hosted runner `climon2-windows-vm`. It was back online
on 2026-11-28, and it runs the Windows native-only gate that Stack W's manual
Quality runs dispatch. So:

- **Leave the VM as you found it.** The firewall, exclusive-listener and
  close-budget probes need allow rules, block rules, a second local account
  and listening ports. Delete each of them when its probe ends, and record
  in the research document what you created and removed. A leftover rule or
  account changes what the next gate measures.
- **Check the runner before a long probe.** If it is running a job, wait or
  pick a probe that does not compete for the CPU. Timing probes (Defender's
  scan hold, the close budget) are invalid while a gate runs.
- **The `windows-2025` measurements** need a GitHub-hosted job. Add a
  temporary workflow on your branch that runs the probe scripts on
  `windows-2025` when the pull request runs. Record the image version it
  reports, and remove the workflow in your last commit. If that cannot be
  done, say so in the research document and on the pull request.

## Done means

- Every acceptance criterion of #545 is ticked, or it is named on the pull
  request with the reason it is open.
- The research document gives, for each probe, the Windows build, the runner
  image version and the host it was measured on, plus the exact one-time,
  port-based firewall rule the user guide will publish.
- Every "(probe)" in the ADR draft is replaced by a measured value, or the
  owner has re-decided the decision it contradicts.
- A comment on #545 summarises each probe's result in one line, links the
  pull request, and lists any contradiction for the owner.

## Suggested skills

- `research`, for the measurements and the research document.
- `domain-modeling`, for ADR 0013 and any glossary term it introduces.
- `pr`, for the pull request body.
- `ub-mode`, for the probe scripts.
