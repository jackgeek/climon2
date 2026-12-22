# Windows web monitor probes: handoff for a session on the Windows 11 VM

## Start here

You are running on the owner's Windows 11 VM. Your ticket is
[Probe Windows facts for the web monitor, and record its Windows security (#1431)](https://github.com/jackgeek/climon2/issues/1431).
Read it first, then `AGENTS.md`, then
[`docs/research/windows-web-probes.md`](../research/windows-web-probes.md) and
[ADR 0025](../adr/0025-web-monitor-windows-security.md).

Your job is to **measure on the VM what the hosted machines could not**.
The probes ran on 2026-12-22 on two Windows machines hosted by GitHub:
Windows 11 for ARM64 and Windows Server 2025 for x64. The research document
holds every result, and its "Not measured" section lists what is left:
Windows 11 on x64, UAC off, and the two checks by hand. The scripts ran as
they are in PowerShell 7 on both machines.

- A measurement that contradicts an expectation or a decision is the most
  valuable result you can bring. Report it to the owner and leave that
  decision open in the ADR. Never adjust a probe until it agrees.
- A script that fails to run is a different matter: fix the script, and say
  in your commit what was wrong.

## Where #1431 sits

- **The spec.** [#1300](https://github.com/jackgeek/climon2/issues/1300), the
  web monitor. The owner brought Windows into it on 2026-12-18, in
  [this amendment](https://github.com/jackgeek/climon2/issues/1300#issuecomment-7846537525).
  The Windows tickets are #1431 to #1442, and #1431 is the only one that may
  start before the Linux work is further on.
- **Precedent.** [#545](https://github.com/jackgeek/climon2/issues/545) probed
  the Windows facts of monitor links the same way. Its handoff is
  [`windows-link-probes-handoff.md`](windows-link-probes-handoff.md), its
  results are [`windows-link-probes.md`](../research/windows-link-probes.md),
  and its probe is `probes/windows-links`. Several facts #1431 needs were
  measured there, and the research document says which.
- **The decisions.** The owner has made them: ADR 0025 records them, and
  marks which rest on facts not yet measured.

## How to work

1. Work in a worktree under `..\climon2.worktrees\`, on a branch named
   `web-monitor/win-1431-<slug>` cut from `origin/feature/web-monitor`, or on
   `web-monitor/win-1431-probe` if its pull request is still open.
2. Build the probe in `probes\windows-web`:
   `cargo build --release --locked --features https`. Record in the research
   document whether it built without NASM and CMake, as ADR 0024 expects. If
   the `https` feature will not build, build without it, run the other
   probes, and report that.
3. Run the scripts from `probes\windows-web\scripts`, in PowerShell 7, in the
   interactive session, elevated:

   | Script | Needs | About how long |
   | --- | --- | --- |
   | `environment.ps1` | Nothing. Run it first. | Seconds |
   | `roots.ps1` | The `https` feature and the internet | Seconds |
   | `identity.ps1` | Elevation: it makes the account `c2probe` | A few minutes |
   | `exclusive.ps1` | Elevation: it makes the account `c2probe` | About ten minutes |
   | `handed.ps1` | Elevation: it makes the account `c2probe` | About eight minutes |
   | `firewall.ps1` | Elevation and the desktop: a prompt would show there | Two minutes |
   | `close.ps1` | The desktop | Five minutes |
   | `close-vscode.ps1` | VS Code with workspace trust off and automatic tasks allowed | Five minutes |
   | `qr.ps1` | The desktop, unlocked, with nothing over the new windows | Six minutes |
   | `qr-vscode.ps1` | VS Code, as above | Two minutes |

4. Read every result file, and keep it in a folder of its own under
   `results\`, as the hosted machines' are. Add the VM to the research
   document's Environment table, say under each probe where the VM differs
   from the hosted machines, and add to Surprises anything that contradicts
   a result there.
5. Bring ADR 0025's "Measured and not yet measured" up to date. Change
   nothing else in it without the owner: a contradiction is the owner's to
   decide.
6. Commit the results, the documents and any script fix. Each commit says
   why, what and how you proved it, and ends with `(#1431)`. Open a pull
   request into `feature/web-monitor` with the `pr` skill, or push to the
   open one.

Owner rules that `AGENTS.md` does not spell out:

- Commits and pull requests carry no AI attribution lines: no
  `Co-Authored-By` trailer and no "Generated with" footer.
- Push only your own branch, with ordinary pushes. Pull requests land
  through the coordinator.
- When a permission prompt is denied, stop and report it. Leave the action
  undone.
- The repository and its issues are public. Write what Windows does and what
  climon2 promises or does not defend. Never write how an attack is carried
  out.

## The VM is also a runner

This VM hosts the self-hosted runner `climon2-windows-vm`, which runs the
Windows gate.

- **Never read or use `C:\c2runner\.env`.** It holds the credentials of the
  runner's second account. The probes make their own temporary account,
  `c2probe`, with a random password, and delete it.
- **Leave the VM as you found it.** Each script removes what it made and
  writes what it removed to `results\cleanup.log`: the account `c2probe` and
  its profile, the folders `C:\c2webprobe`, `C:\c2webfw` and `C:\c2webvsc`,
  and every firewall rule for a program under `C:\c2webfw`. Check the log
  after each script. If a script stopped half way, remove those by hand and
  say so in the research document.
- **Check the runner before a timing probe.** `close.ps1` and
  `close-vscode.ps1` measure times. If the runner is running a job, wait.
  Record the runner's state for each probe.
- No probe changes the certificate store, installs anything or changes a
  setting of Windows.

## By hand

- **A phone.** `qr-decode` reads a picture of the window. A phone's camera
  is the reader that matters. Ask the owner to scan each variant in each
  host, or run `probe qr --variant <name> --hold 60000` for them, and record
  which variants the phone read.
- **Sign-out and shutdown.** Either would end your session, and the VM runs
  gates. They stay unmeasured unless the owner does them, as for #545.

## Done means

- Every acceptance criterion of #1431 is ticked, or it is named on the pull
  request with the reason it is open.
- The research document gives, for each probe, the Windows build and what
  was seen, with the raw output in `probes/windows-web/results/`.
- ADR 0025 says of each fact whether it is measured, and the owner has
  decided again wherever a measurement contradicted a decision.
- A comment on #1431 gives each probe's result in one line, links the pull
  request, and lists any contradiction for the owner.

## Suggested skills

- `research`, for the measurements and the research document.
- `domain-modeling`, for ADR 0025.
- `pr`, for the pull request body.
- `ub-mode`, for any change to the probe.
