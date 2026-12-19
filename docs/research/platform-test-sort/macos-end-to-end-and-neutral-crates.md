# Sort E: the end-to-end crate from the macOS side, and the crates with no platform code

Checkout: `origin/main` at `b840585b`. Read only. Nothing was built or run.

## How to read this

- **Depth.** I read in full: `packaged.rs`, `runtime_directory.rs`, `descriptor_limit.rs`, `enclosing.rs`,
  `upgrade.rs`, `relay_stop.rs`, `hostile.rs`, `gone_at_connect.rs`. `shared_home.rs` and its three
  submodules: every doc comment, every test signature and every operating-system call, not every line.
  Every other file is judged from grep hits read in context plus each test's name and doc comment. Rows
  marked *(by doc)* were not read line by line.
- **Linux counterpart.** Every file here but `relay_stop.rs` compiles on Linux too, so a Neutral test's
  Linux counterpart is **the same function in the same file**. The only tests with no Linux counterpart
  are the two `#[cfg(target_os = "macos")]` tests in `library.rs`, and they are Platform.
- **Kinds.** `Neutral`, `Platform`, `Both` as in the brief. For Platform halves: **U** = Unix-shared
  body (Linux proves it), **M** = macOS-only body takes part.
- Paths under `crates/` are shortened: `platform/` = `crates/climon2-platform/`, `e2e/` = `crates/climon2-e2e/tests/`.

## Does the e2e crate run on Windows? No.

- `crates/climon2-e2e/Cargo.toml` has `libc`, `nix` and `portable-pty` as unconditional dev-dependencies. `nix` does not build on Windows.
- 37 of 53 test files carry `#![cfg(any(target_os = "macos", target_os = "linux"))]`. The 16 with no condition
  (`annotations_library`, `clipboard_library`, `control`, `control_faults`, `instance`, `library`, `limits`, `mixed`,
  `notifications`, `passive`, `passive_admission`, `passive_faults`, `status`, `status_faults`, `termination`,
  `termination_faults`) all pull in `tests/support/`, which uses `nix`, Unix sockets and `std::os::unix`. They are the client-library suites.
- `xtask/src/quality.rs` `WINDOWS_SUITE` (lines 106-200) has no `climon2-e2e` entry. `SUITE` is `--workspace` only when not Windows (line 727).
- `.github/workflows/check.yml`: the Windows Test job (lines ~300-370) never names `climon2-e2e`. Its packaged smoke test is `climon2-cli`'s `packaged_windows.rs`.
- **macOS runs the crate twice today**: once in `cargo xtask test` (line 178, hooked workspace build), and once whole in
  `Final archive / macos-15 / bash 5` (lines 769-775, `cargo test -p climon2-e2e` with `CLIMON2_E2E_ARCHIVE`, lines 766-768). The plan must cut both.

## Totals for the e2e crate

53 files, 39,634 lines, **447 tests** (10 + 4 of them in `shared_home/*.rs`).

| | Tests |
|---|---|
| Run on macOS today | 441 |
| Linux only, never run on macOS | 6: `relay_stop.rs` (2), `library.rs::installed_library_loads_under_the_users_loader_environment`, `instance.rs::installed_library_snapshot_counts_every_allocation_its_instance_holds`, `instance.rs::installed_library_snapshot_counts_a_passive_connections_allocation`, `monitor.rs::the_operating_system_descriptor_limit_bounds_admission_until_it_rises` |
| macOS only | 2, both in `library.rs` |

---

# Part 1: files read in full

### `e2e/packaged.rs`
`#![cfg(any(macos, linux))]`, 1,049 lines, 19 tests. Mixed: 8 Neutral, 10 Both, 1 Platform (a Linux fact). No scenario ID but COM-01 and HDL-01; references are issues.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `installer_built_bash_smoke_lists_one_session_and_preserves_exit_seven` | #21.6, #38 | Both | Neutral: launcher → CLI → daemon → client, `c2 list`, depth, exit 7. Platform (U, M passes through): installer swap `climon2-install/src/platform/macos.rs`; PTY `climon2-daemon/src/pty.rs`; exec hand-off `climon2-cli/src/unix.rs: exec_client`; wait status `platform/src/process.rs: unix::wait`; peer uid `platform/src/peer/macos.rs` | Same function on Linux. Each seam has its own test (`platform/tests/{daemon,process,terminal,runtime}.rs`) | whole-product |
| `installed_generic_fixture_preserves_runtime_contract_and_log_privacy` | #16, #25, #29, #38 | Both | Neutral: argv, env, TERM/COLORTERM, log privacy. Platform (U): PTY size, resize, isatty, cwd: `climon2-daemon/src/pty.rs` | `platform/tests/pty.rs`, `terminal.rs::issue20_real_pty_size_and_zero_fallback` | whole-product |
| `installed_nested_bash_sessions_are_both_listed_and_route_exit_status` | #16, #29, #38, #139 | Both | Neutral: depth, prompt text, statuses. Platform (M): "nested" is `platform/src/enclosing/unix.rs: is_on` + `platform/src/process/macos.rs: controlling_device, stable_start` | none in the platform crate; `climon2-cli/tests/enclosing.rs::a_process_on_the_sessions_terminal_is_inside_it` | whole-product |
| `installed_tui_roundtrips_queries_mouse_paste_and_resize_without_reset` | #16, #20, #38 | Neutral | wire, vt, client | same function on Linux | - |
| `installed_real_vim_edits_and_saves`, `installed_real_less_navigates_and_resizes` | #16, #21.10, #38 | Neutral | no platform source. Note: they run the operating system's own `/usr/bin/vim` and `/usr/bin/less`, so the macOS run is the only one against Apple's builds | same functions on Linux (against Ubuntu's vim and less) | - |
| `killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing` | HDL-01, #19, #21.7 | Both | Neutral: the daemon's leave policy and five-second grace. Platform (U + M): `platform/src/process.rs: unix::hangup, end_hangup, TerminalSession::kill`; `process/macos.rs: listed_pids` | `platform/tests/process.rs::issue19_hangup_escalates_group_after_real_five_seconds`, `issue19_kill_session_*` (run on macOS) | unit-sized half |
| `killed_installed_command_returns_137_and_cleans_descendants` | #19, #20 | Both | Platform (U + M): `process.rs: unix::wait/reap`; `process/macos.rs: listed_pids` | `process.rs::issue19_waitpid_preserves_exit_and_real_signal_status`, `issue19_kill_session_kills_every_job_but_not_new_sessions` | unit-sized half |
| `killed_installed_daemon_reports_logs_and_list_reclaims_stale_session` | #19, #25, #26 | Both | Neutral: one diagnostic, log path, 125. Platform (M): stale proof `process/macos.rs: is_same_daemon, start_time`; `connection.rs: nobody_listening`; PTY hang-up | `process.rs::issue26_identity_uses_start_time_and_refuses_zero_or_pid_reuse`, `connection.rs::issue311_only_a_missing_or_refusing_socket_says_nobody_listens`, `hangup.rs::issue19_closing_real_controlling_pty_delivers_hangup` | unit-sized half |
| `debug_hook_startup_panic_and_never_ready_report_and_clean_up` | #19, #21.7, #25 | Both | Neutral: diagnostics. Platform (U): readiness pipe and five-second deadline `platform/src/daemon.rs` (unix body) | `platform/tests/daemon.rs::issue19_readiness_uses_real_five_second_absolute_deadline`, `issue19_empty_readiness_kills_daemon_...` | unit-sized half. Skipped in archive mode |
| `installed_log_headers_links_and_filters_survive_exec_handoffs` | #25, #28 | Both | Neutral: headers, filters, links. Platform (U): the CLI's log and the client's carry one PID: `climon2-cli/src/unix.rs: exec_client` | **only here** (unsure: `climon2-cli/tests` not read; grep finds no PID-retention test) | whole-product |
| `missing_installed_client_after_ready_is_diagnostic_and_cleans_command` | ADR 0001, #19, #25 | Both | Neutral: diagnostic. Platform (U): `climon2-cli/src/unix.rs: exec_client` failing, `stop_daemon` | **only here** (unsure, as above) | whole-product |
| `debug_hook_mid_install_crash_recovers_without_stranding_live_client` | #21.17-20 | Both | Platform (M takes part): `climon2-install/src/platform/macos.rs` swap, `climon2-install/src/{transaction,publish}.rs` | `climon2-install/tests/install.rs::same_version_swap_crash_is_recoverable_without_touching_other_versions` (not read) | unit-sized half. Skipped in archive mode |
| `installed_session_survives_raw_socket_abuse_and_pending_hello` | COM-01, #19, #20 | Neutral | daemon framing and hello deadline | same function | - |
| `actual_previous_release_remains_live_across_current_archive_install` | ADRs 0001/0002/0005, #26, #39 | Neutral | version routing. Returns at once unless `CLIMON2_E2E_PREVIOUS_ARCHIVE` is set, so it only runs in the archive job | same function | whole-product |
| `controlled_versions_route_their_own_frozen_client_across_current_handoff`, `debug_hook_client_panic_after_exec_logs_and_uses_daemon_leave_policy` | ADRs 0001/0002, #28; #19, #25 | Neutral | CLI routing; client panic capture | same functions. Skipped in archive mode | - |
| `an_installation_names_its_programs_built_without_test_hooks` | #1556 | Neutral | test support (`support::unhooked`) | same function | - |
| `a_fork_during_a_private_installation_leaves_its_executables_runnable` | (ETXTBSY) | Platform, a **Linux** fact | It proves `support/mod.rs: Installed::new` stages with `cp -a` so that Linux's ETXTBSY cannot hit. No macOS body is involved | Linux run is the real one | unit-sized. macOS run proves nothing |

**The Unix packaged smoke test** is one function: `installer_built_bash_smoke_lists_one_session_and_preserves_exit_seven`
(bash 5 from `controlled_bash()`, exit status 7, `OUTER-STATUS=7`, `package.assert_clean()`, and in archive mode
`assert_archive_default_levels()`). Without bash 5 it returns early. It needs `tests/support/mod.rs` (`Package`, the installer or the archive)
and `climon2-test-term`. To keep "a small packaged smoke test" on macOS it must move out of this crate or the crate must gain a filter
(`cargo test -p climon2-e2e --test packaged installer_built_bash_smoke`), since the file holds 18 other tests.
The archive job also relies on `support/mod.rs: extract_payload` (lines 805-830), which checks the archive's file list and the
`-macos-universal` suffix with `LIBRARY = libclimon2_client.dylib`: that check is a macOS-only fact proved **only here**.
Nothing in this crate checks that the binaries are universal (no `lipo`, no `codesign`).

### `e2e/runtime_directory.rs`
`#![cfg(any(macos, linux))]`, 295 lines, 6 tests, #134, no scenario ID. Mixed: 3 Neutral, 3 Both.

| Test | IDs / reference | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `installed_sessions_stay_reachable_before_and_after_the_folder_changes` | #134 | Both | Neutral: recorded socket path wins, `list`/`attach`/`kill` reach all. Platform (U): chosen folder made `0700`: `platform/src/runtime.rs: unix` + `private.rs: private_directory` | `platform/tests/chosen_runtime.rs::a_missing_folder_is_created_private_and_used_again` | unit-sized half |
| `installed_commands_refuse_an_unsafe_or_too_long_folder_with_125` | #134 | Both | Neutral: every command refuses with 125 before a session exists. Platform (U): "group or other permissions" `private.rs:85`; the 61-byte limit is `climon2-core/src/layout/unix.rs: SOCKET_PATH_MAX = 103` | `chosen_runtime.rs::a_folder_others_could_use_is_refused_and_never_repaired`; `climon2-core/tests/runtime_config.rs::a_folder_too_long_for_a_sessions_socket_is_refused`, `the_socket_path_limit_is_the_platforms_own` | unit-sized half |
| `installed_homes_that_share_a_folder_never_touch_each_others_sockets` | #134 | Both | Neutral: a home cleans only its own stale socket. Platform (M): a killed daemon is proved dead: `process/macos.rs: is_same_daemon` | `process.rs::issue26_identity_uses_start_time_and_refuses_zero_or_pid_reuse` | unit-sized half |
| `installed_exec_makes_only_the_folder_the_user_chose`, `installed_monitor_shows_a_session_in_the_folder`, `installed_relay_serves_a_session_in_the_folder` | #134 | Neutral | config reaches each program. The "own" folder is computed with `platform::runtime::temp_root` itself (`climon2-test-term/src/temp_home.rs:25`), so the root's choice (TMPDIR or XDG) is not asserted here | same functions; root choice: `platform/tests/production_runtime.rs` | - |

No test here asserts a real 103-byte socket binds on macOS (`sun_path` is 104 there). That is not a gap of this file; say so in the plan if a unit test is wanted.

### `e2e/descriptor_limit.rs`
`#![cfg(any(macos, linux))]`, 132 lines, 2 tests, #1256. Both, 2 of 2.

| Test | Ref | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `issue1256_the_monitor_alone_gets_the_limit_it_raised` | #1256 | Both | Neutral: needed = 1,240 from the default limits; the monitor starts no child; a session's daemon and command keep 256. Platform (U + M): `platform/src/descriptor_limit.rs: native::raise/raised` and on macOS `descriptor_limit/macos.rs: kernel_most` | inline `the_limit_rises_to_what_is_needed_within_what_is_allowed`, `a_raise_and_a_failure_are_logged`; `macos.rs` inline `the_most_is_what_sysctl_reports`; `platform/tests/descriptor_limit.rs::issue1256_a_limit_high_enough_stays` | unit-sized half; "nothing else gets it" is whole-product and neutral |
| `issue1256_the_monitor_goes_on_within_a_low_hard_limit` | #1256 | Both | as above | `platform/tests/descriptor_limit.rs::issue1256_the_hard_limit_bounds_a_raise` | unit-sized half |

Conditioned inside: lines 73 and 109, `#[cfg(target_os = "linux")]`: only Linux reads `/proc/<pid>/limits` for the monitor's and the daemon's real soft limit. On macOS the test checks the log line and the shells' `ulimit -Sn` only.

### `e2e/enclosing.rs`
`#![cfg(any(macos, linux))]`, 96 lines, 3 tests, #681. Both, 3 of 3. The platform half is macOS-only code.

| Test | Ref | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `a_monitor_outside_the_session_it_inherited_shows_it`, `attach_outside_the_session_it_inherited_attaches_to_it` | #681 | Both | Neutral: monitor's hidden row and attach's refusal consult one check. Platform (M): a process on another terminal is outside: `platform/src/enclosing/unix.rs: is_on`, `process/macos.rs: controlling_device, stable_start` | **none in the platform crate** (inline test covers only PID 0). `climon2-cli/tests/enclosing.rs::a_process_on_another_terminal_is_outside_the_session_it_names` asserts it through the CLI binary | unit-sized |
| `a_session_started_outside_the_one_it_inherited_is_not_nested_but_runs_no_relay` | #681 | Both | Platform (M): depth 1, no warning: as above. Neutral: the relay refuses by environment alone (`climon2-relay/src/start.rs`) | as above | unit-sized half |

### `e2e/shared_home.rs` (with `shared_home/{faults,marked,reconnects}.rs`)
`#![cfg(any(macos, linux))]`, 876 + 495 lines, 10 + 4 tests. 13 Neutral, 1 Both.

| Test (or group) | IDs | Kind | Proved by | Counterpart / closer | Size |
|---|---|---|---|---|---|
| `home_01_two_monitors_of_one_home_each_drive_a_remote_session`; `home_05_a_refused_stream_awaits_resources_in_its_own_monitor_only`; `home_06_a_cut_a_hold_and_a_stop_reach_every_monitor_of_the_home`; `home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home`; `home_06_a_new_pairing_closes_every_link_of_the_home_as_replaced`; `home_08_a_pairing_outlives_every_monitor_of_its_home`; `home_08_pairing_again_has_every_monitor_of_the_home_redial_at_once`; `home_09_every_monitor_follows_the_first_one_told_the_relay_forgot_the_home`; `sto_05_a_dial_under_way_is_abandoned_on_a_disconnect_and_a_forget` | HOME-01, HOME-05, LIM-09, HOME-06, STO-03, HOME-08, HOME-09, STO-05 | Neutral | relay, monitor, link, store | same functions on Linux | - |
| `faults.rs::home_02_other_monitors_ending_leave_the_controlling_one_untouched` | HOME-02 | Neutral | relay's silence limit on its hook clock. SIGKILL/SIGSTOP/SIGCONT are the test's tools, not what is asserted | same function | - |
| `marked.rs::home_09_a_linked_monitor_keeps_its_link_through_the_mark_until_the_relays_close` | HOME-09 | Neutral | store watching. The test sets mode `0600` on its own fixture (line 50) | same function | - |
| `reconnects.rs::sto_05_a_reconnect_has_every_waiting_monitor_dial_at_once`, `sto_05_an_address_edit_abandons_a_dial_under_way_but_no_link` | STO-05 | Neutral | monitor, store | same functions | - |
| `home_06_an_upgrade_restart_closes_every_link_and_every_monitor_links_again` | HOME-06 | Both | Neutral: close reason, relink with no PIN. Platform (U + M): the relay execs with its listener handed over: see `upgrade.rs` | see `upgrade.rs` | whole-product |

### `e2e/upgrade.rs`
`#![cfg(any(macos, linux))]`, 275 lines, 5 tests, REV-08, LOG-03, #509, #1256. Both, 5 of 5.

| Test | IDs | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `rev_08_the_relay_restarts_into_the_new_version_and_relinks_without_a_pin`, `rev_08_a_live_invitation_holds_the_restart_until_it_ends`, `rev_08_a_hold_survives_the_restart` | REV-08, LOG-03 | Both | Neutral: close reason, invitation holds it, hold kept, pairing kept, logs. Platform: same process, same terminal, same port: `climon2-relay/src/unix.rs: restarted, exec, take_over` (U); `platform/src/handover.rs` (U); `platform/src/link_socket/unix.rs: check_handed`, and on macOS `link_socket/macos.rs: listening` (M) | `platform/tests/seam_handover.rs` (7 tests, `#![cfg(unix)]`), inline `link_socket/unix.rs::only_a_listener_is_listening`. `climon2-relay/src/unix.rs` itself: **only here** (the relay's own tests name no restart) | whole-product |
| `rev_08_a_new_version_that_fails_to_start_shows_its_error_and_nothing_falls_back` | REV-08 | Both | Neutral: nothing falls back, error shown. Platform (U): exec replaces the process, so the new version's status is the terminal's: `climon2-relay/src/unix.rs: exec` | **only here** | whole-product |
| `issue1256_an_upgrade_restart_starts_from_the_users_descriptor_limit` | #1256 | Both | Neutral: needed = 511. Platform (U): `descriptor_limit::restore` before exec, called in `climon2-relay/src/unix.rs: restarted` | `platform/tests/descriptor_limit.rs::issue1256_a_raised_limit_is_put_back_for_the_next_program`; the relay calling it: **only here** | whole-product |

### `e2e/relay_stop.rs`
`#![cfg(target_os = "linux")]`, 150 lines, 2 tests, #1275, REV-08. **Not run on macOS**, so nothing to move.
`a_relay_stuck_in_a_library_load_stops_once_its_wait_is_over`, `a_relay_stuck_in_a_library_load_restarts_once_its_wait_is_over`: Both on Linux.
They rest on glibc's loader lock (a FIFO in the library's place) and `/proc/<pid>/task/*/comm`. Both return early in archive mode.

### `e2e/hostile.rs`
`#![cfg(any(macos, linux))]`, 575 lines, 6 tests. All Neutral.

| Tests | IDs | Kind | Counterpart |
|---|---|---|---|
| `hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text`, `hos_02_a_relay_that_breaks_the_protocol_loses_only_its_own_link`, `hos_04_a_hostile_relay_reaches_no_session_but_its_own`, `hos_03_hostile_copies_reach_the_host_clipboard_only_through_the_consent_key`, `hos_06_bad_annotations_end_only_their_own_stream`, `a_relay_that_never_ends_a_stream_fails_the_exit_naming_only_its_leave` | HOS-01, HOS-02, HOS-03, HOS-04, HOS-06; #516 | Neutral: monitor, link code, renderer | same functions on Linux |

### `e2e/gone_at_connect.rs`
`#![cfg(any(macos, linux))]`, 111 lines, 1 test. Neutral.
`a_session_that_ends_while_the_monitor_connects_shows_as_gone`: REC-01, #1095, #293, #985. Monitor and client library; held by a library hook. Skipped in archive mode. Same function on Linux.

---

# Part 1: files with exceptions found by grep

### `e2e/library.rs`
No file condition, 515 lines, 10 tests (7 on both, 1 Linux only, 2 macOS only). LIB-01, LIB-02, LIM-04, DOC-01; #75, #84.

| Test | IDs | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `installed_library_substituted_through_dyld_library_path_is_refused` (`#[cfg(target_os = "macos")]`) | LIB-01 | Platform, **M** | `platform/src/library/macos.rs: loaded_instead, image_of` (`dladdr` names the image of a decoy that **has** the bootstrap) | **only here**. `platform/tests/library.rs::library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap` covers only the other branch. No Linux counterpart | unit-sized (needs a child process with `DYLD_LIBRARY_PATH`) |
| `substitute_without_a_bootstrap_is_refused_naming_every_loaded_image_of_its_name` (`#[cfg(target_os = "macos")]`) | LIB-01 Fault | Platform, **M** | `library/macos.rs: images, named_like` | `platform/tests/library.rs::library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap` asserts the refusal. The host named like the library, listed first: **only here**. No Linux counterpart | unit-sized |
| `installed_library_loads_under_the_users_loader_environment` (`#[cfg(target_os = "linux")]`) | LIB-01 | not run on macOS | - | - | - |
| `installed_library_loads_by_absolute_version_path_whatever_current_cwd_and_search_paths` | LIB-01 | Both | Neutral: the library answers with its own folder's release. Platform (U call, operating-system fact differs): an absolute `dlopen` is not diverted by the working directory or `DYLD_FALLBACK_LIBRARY_PATH`: `platform/src/library.rs: unix::bootstrap` | **only here** on macOS (`platform/tests/library.rs` sets no fallback path). Linux: same function with `LD_LIBRARY_PATH` | unit-sized |
| `installed_library_of_another_release_or_none_is_refused_without_substitution`, `default_limits_admit_97_sessions_where_reserved_workers_admitted_55`, and the 4 other tests | LIB-02, LIM-04, DOC-01 | Neutral *(by doc)* | loader's shared checks, admission arithmetic | same functions on Linux; `platform/tests/library.rs::library_describing_another_release_is_refused`, `missing_library_is_refused_...` | - |

### `e2e/mixed.rs`
No file condition, 518 lines, 4 tests, LIB-01, LIB-03, #97. 3 Neutral *(by doc)*, 1 Both.
`mixed_releases_load_by_exact_version_and_run_side_by_side_whatever_current_cwd_and_search_paths`: Both, as the `library.rs` row above
(`DYLD_FALLBACK_LIBRARY_PATH`, lines 314-315); the two-releases-side-by-side half is Neutral. Platform half **only here** on macOS. Whole-product (two releases, real sessions).

### `e2e/instance.rs`
No file condition, 1,868 lines, 19 tests (17 run on macOS). LIB-03 to LIB-06, LIM-01, LIM-02, REC-01; #85. 12 Neutral *(by doc)*, 5 Both, 2 Linux only.

| Test | IDs | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `installed_library_notification_descriptor_is_borrowed_and_safe_to_poll_racing_the_end` | LIB-04 | Both | Neutral: borrowed, same descriptor each call, readable only from terminal evidence. Platform **M** (`#[cfg(target_os = "macos")]` line 1831: `kind.fifo`; close-on-exec; 4 descriptors): `platform/src/notifier/macos.rs: Notifier::new, DESCRIPTORS` | raise/clear: `platform/tests/notifier.rs::issue312_a_notifier_is_readable_from_a_raise_until_cleared`. Close-on-exec, "a pipe", and that `DESCRIPTORS = 2` is what is really held: **only here** | unit-sized |
| `installed_library_create_rejects_limits_it_cannot_honour_and_exhausted_descriptors`, `installed_library_instances_keep_their_own_copies_paths_settings_and_logs`, `installed_library_charges_a_delivery_until_it_is_released` | LIB-03, LIM-02 | Both | Neutral: everything but the count. Platform **M**: `INSTANCE_DESCRIPTORS` is 4 on macOS, 2 on Linux (`support/library.rs:28-31`), from `notifier/macos.rs: DESCRIPTORS` | count: **only here** | unit-sized |
| `installed_library_create_rejects_invalid_identity_and_paths_without_handles` | LIB-03 | Both | Neutral: null arguments, release, generation. Platform (U; the value is the system's): `PATH_MAX` bytes refused, one less accepted, non-UTF-8 kept: `platform/src/native_path.rs` unix body, `runtime.rs:171 PATH_MAX` | none found (no inline test in `native_path.rs`): **only here** | unit-sized |
| 2 allocation tests (`#[cfg(all(x86_64, linux, gnu))]`) | LIM-02, LIB-03 | not run on macOS | - | - | - |
| the other 12 | LIB-03 to LIB-06, LIM-01, REC-01 | Neutral *(by doc)* | client library | same functions | - |

Also conditioned: `A_LOG` (lines 889-892): the log path is non-UTF-8 on Linux only, because macOS file systems refuse such names. The macOS run proves less, nothing more.

### `e2e/passive.rs`, `e2e/passive_faults.rs`, `e2e/termination_faults.rs`, `e2e/termination.rs`, `e2e/limits.rs`
No file condition. 7 + 9 + 4 + 5 + 11 tests.

| Test (or group) | IDs | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `passive_faults.rs::installed_library_never_raises_sigpipe_in_its_embedder` | LIB-05 | Platform, **M** on macOS | `platform/src/connection/macos.rs: quiet, send` (`SO_NOSIGPIPE`). Linux uses `connection/linux.rs` | **only here**. `platform/tests/notifier.rs::issue312_a_send_to_a_closed_peer_fails_with_epipe` says itself that a Rust test binary ignores SIGPIPE and cannot see the signal | unit-sized, but needs a child process with SIGPIPE at its default |
| users of `assert_passive` (`passive.rs`: 2 tests), `assert_settled` (`passive_faults.rs`: 5 tests), `assert_cases` (`termination_faults.rs`: 3 tests) | COM-01..03, EXT-01, EXT-02, LIB-04, LIB-05, COM-06, DEL-02, REC-01 | Both | Neutral: everything but one number. Platform **M**: `"descriptors" == INSTANCE_DESCRIPTORS` (+1 per connection) | count: **only here** | unit-sized |
| `limits.rs::installed_library_reports_descriptor_exhaustion_explicitly` | LIM-04 | Both | Platform (U): `platform/src/process.rs: unix::out_of_descriptors` | `platform/tests/process.rs::issue312_only_emfile_and_enfile_are_out_of_descriptors` | unit-sized half |
| `termination.rs::installed_library_relays_each_real_command_final_apart_from_signals` | COM-06, REC-01 | Both | Platform (U): exit 143 told from SIGTERM: `process.rs: unix::wait` | `process.rs::issue19_waitpid_preserves_exit_and_real_signal_status` | unit-sized half |
| `passive.rs::installed_library_reports_a_lost_leave_to_a_stopped_daemon_as_unconfirmed` | EXT-02 | Neutral | SIGSTOP is the test's tool | same function | - |
| all others in these five files | as listed in the table below | Neutral *(by doc)* | client library | same functions | - |

### `e2e/monitor.rs`
`#![cfg(any(macos, linux))]`, 10,515 lines, 116 tests (115 on macOS). *(By doc and grep: not read in full.)* About 104 Neutral, 11 Both, 1 Linux only.
IDs: CFG-01, CHR-06, CHR-15, CHR-16, COM-01, COM-03..06, CTL-01..05, DEL-01, DEL-02, DRW-01..04, DRW-06, DRW-07, DSC-01..06, ENT-01, EXT-01..04, FOC-01, FOC-02, HDL-01, HLP-01, HLP-02, INP-01..05, KEY-03, KEY-04, KEY-10, KEY-12, LIB-01, LIB-02, LIB-05, LIB-06, LIM-01, LIM-03..06, LIM-14, NOT-01..04, REC-01, REC-02, SEL-03, SET-01, SET-04..07, STA-01..08, TRM-01..06, TST-01, TST-06, TST-08; #73, #74.

| Test | IDs | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `installed_monitor_refuses_a_non_terminal_stdin_or_stdout` | INP-01 | Both | U: `platform/src/terminal.rs` unix body (is a terminal) | `platform/tests/terminal.rs::issue20_tty_requires_both_stdin_and_stdout_but_not_stderr` | unit-sized half |
| `signals_release_the_host_with_signal_style_status` | EXT-03 | Both | U: `terminal.rs` signals, raw-mode restore | `terminal.rs::issue20_signals_coalesce_resize_and_report_exit_signal`, `issue20_real_pty_raw_mode_restores_on_drop_and_panic_without_screen_sequences` | unit-sized half |
| `resizing_the_host_redraws_the_monitor_at_the_new_size` | TRM-04 | Both | U: SIGWINCH and size, `terminal.rs` | `terminal.rs::issue20_real_pty_size_and_zero_fallback`, `issue20_signals_coalesce_resize_...` | unit-sized half |
| `a_hung_up_host_input_releases_the_host_before_its_diagnostic`, `host_input_failing_with_eio_releases_the_host_before_its_diagnostic` | EXT-03 | Both | U: `terminal.rs:320 hung_up` (EIO). The test body works around macOS's `PENDIN` (`support/mod.rs:627 termios`) | inline `terminal.rs` test at line 654 | unit-sized half |
| `preferences_are_saved_privately_and_atomically_per_home` | SET-04, SET-05 | Both | U: file mode `0600` under umask 000: `platform/src/private.rs: create_private_file` | `platform/tests/runtime.rs::issue311_a_private_file_is_new_owner_only_and_never_a_symlink`; inline `climon2-monitor-tui/src/preferences.rs::set07_files_are_private_and_a_failed_write_keeps_the_choice` | unit-sized half |
| `saving_removes_temporary_files_that_ended_processes_left_behind` | SET-05 | unsure | "a process no longer running": I did not find which platform call decides it | inline test near `preferences.rs:984` | - |
| `uncertain_discovery_is_explicit_and_never_deletes_metadata_or_clients` | DSC-04 | Both | **M**: a daemon that cannot be proved dead: `process/macos.rs: is_same_daemon`; plus a `0o000` sessions folder | `process.rs::issue26_identity_...` | unit-sized half |
| `the_own_session_is_hidden_while_nested_and_controlled_sessions_appear` | DSC-06, HDL-01, CTL-01 | Both | **M**: `enclosing/unix.rs: is_on`, `process/macos.rs: controlling_device` | none in the platform crate (as `enclosing.rs`) | unit-sized half |
| `a_host_that_stops_reading_stalls_only_its_own_output`, `a_backed_up_host_receives_only_the_newest_frame_once_it_drains` | LIM-06, EXT-01 | Both | U: non-blocking terminal writes, `terminal.rs`; on macOS `terminal/macos.rs: drain_unread` passes through | `terminal.rs::a_full_non_blocking_terminal_refuses_the_rest_of_a_plain_write`, `a_program_on_a_terminal_it_found_non_blocking_delivers_its_whole_last_frame` | unit-sized half |
| `the_operating_system_descriptor_limit_bounds_admission_until_it_rises` (`#[cfg(target_os = "linux")]`) | LIM-04 | not run on macOS | uses `prlimit` | - | - |
| `sessions_appear_as_they_are_created_each_with_one_passive_client` | COM-01, HDL-01, LIB-01 | Neutral | `cfg!(target_os = "linux")` block (line 1830) reads `/proc/<pid>/maps`: the macOS run asserts less | same function | - |
| `a_stalled_release_load_is_reported_and_never_holds_up_the_monitor` | DSC-02 | Neutral | monitor's load workers. The fixture (a FIFO as the library) relies on `dlopen` blocking on both systems | same function | - |
| `a_native_abort_in_a_client_library_ends_the_whole_monitor` | LIB-06 | Neutral | `end_unrestored` (line 10473) only tolerates macOS's EIO on a revoked terminal | same function | - |
| the other ~101 | see ID list | Neutral *(by doc)* | monitor, renderer, client library | same functions | - |

Test-support facts the macOS run alone exercises: `support::HELD_UNREAD = 1022` (macOS terminal input queue, `support/mod.rs:42-58`),
`NOTCHES_PER_READ` (line 7452), `executable()` through `ps` (`support/mod.rs:484`). They are limits of the harness, not product assertions.

### `e2e/continuity.rs`, `e2e/kept.rs`, `e2e/records.rs`
`#![cfg(any(macos, linux))]`. 18, 10 and 5 tests. *(By doc and name.)*

| Test | IDs | Kind | Proved by | Closer test | Size |
|---|---|---|---|---|---|
| `continuity.rs::installed_self_attach_is_refused_without_disturbing_the_session` | plan 6.1 | Both | **M**: inside its own session: `enclosing/unix.rs`, `process/macos.rs: controlling_device` | none in the platform crate; `climon2-cli/tests/enclosing.rs::a_process_on_the_sessions_terminal_is_inside_it` | unit-sized half |
| `continuity.rs::installed_client_releases_the_host_on_every_ending` | 6.1.11 | Both | U: exact termios restored: `terminal.rs` raw mode | `terminal.rs::issue20_real_pty_raw_mode_restores_on_drop_and_panic_...` | unit-sized half |
| `continuity.rs::installed_kill_ends_detached_and_attached_sessions` | 6.1.5 | Both | U + M: session kill and signal-derived status: `process.rs: unix`, `process/macos.rs: listed_pids` | `process.rs::issue19_kill_session_*` | unit-sized half |
| `kept.rs::installed_keep_exec_needs_a_terminal_unless_detached_too`, `installed_detached_exec_from_a_terminal_starts_at_its_size_and_kill_ends_it`, `installed_nested_keep_exec_asks_before_it_starts` | HDL-01 | Both | U: is-a-terminal and size (`terminal.rs`); **M**: nesting (`enclosing`) | `terminal.rs::issue20_tty_requires_...`, `issue20_real_pty_size_and_zero_fallback`, `a_prompt_*` | unit-sized half |
| `records.rs::log_01_each_side_records_its_links_in_its_own_general_log` | LOG-01 | Both | U: log folders `0700`, logs `0600`: `platform/src/logging/unix.rs` | `platform/tests/logging.rs::diagnostic_roles_have_private_files_and_required_headers` | unit-sized half |
| the other 15 + 7 + 4 | CFG-01, TRM-10; HDL-01, CFG-01; HOME-11, LOG-03..07, SEC-07, SEC-10 | Neutral | client, daemon policy, relay, monitor | same functions | - |

---

# Part 1: every other file, one row each

All are `all Neutral` by grep (no `target_os`, `cfg!`, `/proc`, loader variable or system limit in them) and by their tests' doc comments.
Linux counterpart: the same functions. `cond` = file condition (`none` = no `#![cfg]`).

| File | cond | Lines | Tests | IDs ; issues | Verdict |
|---|---|---|---|---|---|
| `annotations_editor.rs` | macos+linux | 624 | 10 | ANN-01..05, ANN-07..09, CHR-10, CHR-12, DRW-02 ; #861, #1203 | all Neutral |
| `annotations_library.rs` | none | 609 | 8 | #607, #1210 | all Neutral |
| `annotations_link.rs` | macos+linux | 425 | 5 | LIM-14, LOSS-10, STR-08, STR-09, STR-10 ; #616, #862 | all Neutral |
| `authority.rs` | macos+linux | 315 | 4 | AUTH-01..06, PAIR-08, REV-05, RLY-04 ; #506 | all Neutral |
| `chrome.rs` | macos+linux | 374 | 6 | CHR-01, CHR-03, CHR-04, CHR-06, CHR-07, CHR-13, CHR-14, INP-05, TRM-03 ; #855 | all Neutral |
| `clipboard.rs` | macos+linux | 424 | 5 | CLP-01, CLP-02, KEY-04 ; #476 | all Neutral |
| `clipboard_library.rs` | none | 385 | 5 | #476 | all Neutral |
| `clipboard_link.rs` | macos+linux | 197 | 2 | STR-07 ; #517 | all Neutral |
| `colours.rs` | macos+linux | 430 | 3 | CHR-09, CHR-10, STA-09, TRM-07 ; #848 | all Neutral |
| `commands.rs` | macos+linux | 936 | 9 | CMD-01..04, DLG-03, LNK-02, LOSS-08, PAIR-09, STO-05..07 ; #513 | all Neutral (line 901 sets `0700`/`0600` on its own fixture) |
| `content.rs` | macos+linux | 270 | 5 | #488, #518 | all Neutral |
| `control.rs` | none | 649 | 7 | COM-02..06, CTL-02, CTL-04, CTL-05, EXT-01, FOC-01 ; #94 | all Neutral |
| `control_faults.rs` | none | 1,249 | 12 | COM-02, COM-03, COM-05, CTL-04, CTL-05, LIB-04, LIM-02, REC-01 ; #94 | all Neutral |
| `dashboard.rs` | macos+linux | 106 | 1 | RLY-04, RLY-05, STO-07 ; #510 | all Neutral |
| `forget.rs` | macos+linux | 263 | 5 | PAIR-09, SEC-09, STO-03, STO-04 ; #507 | all Neutral |
| `host_queries.rs` | macos+linux | 547 | 6 | INP-02, KEY-03, KEY-08, TRM-07..09 ; #854 | all Neutral |
| `keys.rs` | macos+linux | 348 | 3 | KEY-01, KEY-06..08, SET-08 ; #851 | all Neutral |
| `link_state.rs` | macos+linux | 531 | 4 | KEY-04, LNK-07, LNK-10, SEL-05..09 ; #511 | all Neutral |
| `links_dialog.rs` | macos+linux | 733 | 6 | DLG-01, DLG-02, KEY-04, LNK-08, LOSS-08, PAIR-01, PAIR-04, PAIR-09, REV-05, SEL-05, SEL-06 ; #512 | all Neutral. Line 282 matches the key bar only up to `Del`, so it does not see `climon2-monitor-tui/src/delete.rs:65 DELETE_KEY` (`Del (fn+⌫)` on macOS) |
| `loss.rs` | macos+linux | 1,216 | 9 | LOSS-01, LOSS-02, LOSS-04..07, LOSS-09 ; #504, #505 | all Neutral |
| `notifications.rs` | none | 517 | 3 | CTL-03, LIM-01, STA-06 ; #98 | all Neutral |
| `pair.rs` | macos+linux | 302 | 5 | PAIR-01, PAIR-04, PAIR-10 ; #501 | all Neutral |
| `passive_admission.rs` | none | 543 | 6 | COM-02, COM-03, LIB-04 ; #93 | all Neutral |
| `relay.rs` | macos+linux | 74 | 2 | RLY-01 ; #499 | all Neutral |
| `relay_limits.rs` | macos+linux | 815 | 6 | ADV-06, LIM-02, LIM-09, LIM-11, LOSS-03 ; #514 | all Neutral (line 229 sets `SO_RCVBUF` on the test's own socket) |
| `remote.rs` | macos+linux | 200 | 3 | ADV-01, ADV-03..05, SEL-04 ; #502, #503 | all Neutral |
| `revisions.rs` | macos+linux | 259 | 4 | REV-02, REV-05, REV-06 ; #508 | all Neutral |
| `sessions_drawer.rs` | macos+linux | 727 | 9 | CHR-12, CTL-05, DRW-01, DRW-03..05, DRW-09..11, FOC-01, LIM-02 ; #857 | all Neutral |
| `status.rs` | none | 636 | 3 | COM-03, CTL-03, STA-07, STA-08 ; #95, #102 | all Neutral |
| `status_faults.rs` | none | 890 | 4 | COM-03, CTL-03, STA-07, STA-08 ; #95, #326 | all Neutral |
| `streams.rs` | macos+linux | 457 | 7 | ADV-06, COM-04, LIM-07, LIM-10, LOG-03, STR-01, STR-02, STR-04..06 ; #503 | all Neutral |
| `toasts.rs` | macos+linux | 233 | 4 | CHR-04, CHR-05, KEY-10, SET-06, TST-01, TST-07, TST-08 ; #859 | all Neutral |

IDs were grepped from each file and checked against the prefixes in `docs/for-humans/behaviour/**/acceptance*.md`. Decision-item ranges such as `X15-18` or `RT12-13` are not scenario IDs and are left out.

The crate's `src/lib.rs` is two comment lines. `tests/support/*.rs` platform conditions: `mod.rs:176-179` (`LIBRARY` name), `:484` (`executable`), `:805` (archive suffix), `library.rs:28-31` (`INSTANCE_DESCRIPTORS`). No other.

---

# Part 2: crates with no platform code

| Crate | Test files | Tests | Verdict |
|---|---|---|---|
| `climon2-core/tests` | 43 (+ `support/`) | 430 | all Neutral but the hits below. One file is conditioned: `native_layout.rs` |
| `climon2-vt/tests` | 17 (+ `support/`) | 233 | all Neutral, no platform condition. Every grep hit is `\r\n` terminal bytes or `.windows(` on a slice |
| `climon2-link/tests` | 21 (+ 5 support modules) | 220 | all Neutral, no platform condition. `content/{linux,macos,windows}/*.txt` are recordings made on each system; every platform replays all of them (`content_fixtures.rs::every_platform_records_every_script`, `every_fixture_holds_records_the_link_code_reads_and_writes`) |
| `climon2-monitor/tests` (without `saved_windows.rs`) | 23 (+ `common/`, `pair/instance.rs`, `streams/copies.rs`) | 195 | all Neutral but the hits below. Not pure: the tests call `climon2_platform` (`home_lock`, `key_storage`, `logging`, `process::start_time`, `host_name`, `clock`) and share `platform/tests/support/key_files.rs` |
| `climon2-monitor-tui/tests/{build,store}.rs` | 2 | 2 | Neutral, with two fixture conditions below. (`pair.rs`, 9 tests, is `#![cfg(unix)]` and was not in my list) |
| `climon2-config` | no `tests/` folder | 2 inline in `src/lib.rs` (`lim_14_a_ceiling_or_event_queue_below_16384_is_refused_at_start`, `the_client_budget_holds_the_largest_terminal_model`) | Neutral, no platform condition |

### Hits in `climon2-core/tests`

| Test | Ref | Kind | Proved by | Closer test / counterpart | Size |
|---|---|---|---|---|---|
| `runtime_config.rs::the_socket_path_limit_is_the_platforms_own` (`cfg!(windows)`: 107, else 103) | ADR 0003, #134 | Platform | `climon2-core/src/layout/windows.rs: SOCKET_PATH_MAX`; on Linux and macOS `layout/unix.rs` | this is the closest test | unit-sized |
| `runtime_config.rs::a_folder_too_long_for_a_sessions_socket_is_refused`, `c2_config_marks_a_wrong_folder_and_names_the_commands_that_refuse_it` | #134 | Both | Neutral: the refusal and its wording. Platform: the number comes from `SOCKET_PATH_MAX` | as above | unit-sized |
| `layout.rs::issue84_executable_home_is_absolute_and_names_each_versions_client_library` (`cfg!(target_os = "macos")`, `cfg!(windows)`), `issue509_an_executable_home_names_its_launcher_and_current` (`cfg!(windows)`) | LIB-01, #84, #509 | Both | No climon2 platform file: `layout.rs:143,169` use `std::env::consts::{DLL_PREFIX, DLL_SUFFIX, EXE_SUFFIX}`. The name differs per system (`.dylib`, `.dll`, `.so`, `c2.exe`) | Linux runs the `.so`/`c2` branch only. The `.dylib` and `.dll`/`.exe` branches lose their run if these leave macOS and Windows | unit-sized |
| `native_layout.rs` (2 tests): `rust_native_declarations_match_the_published_header`, `a_layout_difference_is_reported_against_the_header`. `#![cfg(any(macos, all(linux, x86_64, gnu)))]`: **not built on Windows** | DOC-01 | Platform by target, not by source | `climon2_core::native` has no condition, but the test checks its layout against `client-v1.h` with `clang -target <host>`: `arm64-apple-macos11` and `x86_64-apple-macos11` only on macOS | Linux proves `x86_64-linux-gnu` only. The Apple targets have **no Linux counterpart** unless clang cross-checks them (`-fsyntax-only`, no SDK header seen in the test; unsure) | unit-sized |
| `cli_flags.rs::exec_refuses_an_annotation_that_is_not_unicode`, `relay.rs::a_listen_value_that_is_not_unicode_is_a_usage_error` (`#[cfg(unix)]` tests); `selector.rs:61`, `title.rs:45` (`#[cfg(unix)]` blocks) | #600 | Neutral | parsers with no condition. Only the non-Unicode input needs `std::os::unix`. Not run on Windows today | Linux runs them | - |
| `config_guide.rs` (4 tests, through `with_unix_example`) | #134 | Neutral | The guide is one text; the helper swaps the platform's example folder for the Unix one | Linux | - |
| `metadata.rs` (`daemon_linux_identity`, origin goldens), `layout.rs::issue316_runtime_directory_without_a_uid_is_the_home_hash_alone` | ADR 0005, #157, #316 | Neutral | pure codecs and naming; they name platforms but run the same everywhere | Linux | - |
| `runtime_config.rs:18 absolute()` | - | fixture | `C:\` or `/` as the root of the test's paths | - | - |

**`climon2-core/src/layout/windows.rs`** is 8 lines: `SOCKET_PATH_MAX = 107` (`sun_path` is 108 bytes of UTF-8 with its NUL) and
`EXAMPLE_DIRECTORY = 'C:\Users\you\c2-run'`, the example `c2 config` shows for `runtime.directory`. `layout.rs:12-20` picks it or
`layout/unix.rs` (103, `"/home/you/.c2-run"`). `layout/unix.rs` is platform code too and is not on the brief's list of native files.
Proved by: `runtime_config.rs::the_socket_path_limit_is_the_platforms_own` (the 107), the two tests above that derive 65 = 107 − 42 from it,
and for the example `config_registry.rs` (its `others`/`unread` helpers set each setting's example and require it to read as that setting) and
`config_guide.rs` (parses it as TOML, then replaces it). **No test pins the Windows example's text.** Other conditions in `climon2-core/src`: none
(`cfg(feature = "test-hooks")` and `cfg!(debug_assertions)` only).

### Hits in `climon2-monitor/tests` and `climon2-monitor-tui/tests`

| Test | Ref | Kind | Proved by | Closer test / counterpart | Size |
|---|---|---|---|---|---|
| `bindings.rs::key_08_changes_are_saved_and_survive_a_restart` (`#[cfg(unix)]` block, line 266) | KEY-08 | Both | Neutral: what is saved. Platform (U): `keybindings.toml` is `0600`: `platform/src/private.rs: create_private_file`. Windows asserts nothing about access | `platform/tests/runtime.rs::issue311_a_private_file_is_new_owner_only_and_never_a_symlink`; Linux runs the block | unit-sized half |
| `status.rs::a_running_monitors_file_holds_what_each_link_thread_last_reported` | #792 | Both | Neutral: contents, rewrite every 5 s. Platform: `key_files::assert_owner_only_folder/file` (mode on Unix, ACL on Windows): `platform/src/key_storage/{unix,windows}.rs` | `platform/tests/seam_key_storage.rs`, `key_storage_windows.rs` | unit-sized half |
| `monitor.rs::a_chosen_runtime_directory_that_cannot_be_made_refuses_the_start` (`cfg!(windows)` picks the path) | #134 | Both | Neutral: the start is refused, the setting is named. Platform: `NotFound` from `platform/src/runtime.rs` (unix) or `runtime/windows.rs` | `platform/tests/chosen_runtime.rs::a_folder_whose_parent_is_missing_is_refused_by_name` (`#![cfg(unix)]`); Windows: `runtime_windows.rs` (not read) | unit-sized half |
| `redial.rs::loss_07_a_connect_not_complete_in_10_seconds_is_a_failed_dial` (`#[cfg(target_os = "linux")]`) | LOSS-07 | Neutral | Linux only today: its fixture needs a zero-length listen queue | already Linux only | - |
| `redial.rs::log_06_the_first_failed_dial_after_the_start_is_info` (`cfg!(unix)`, line 559) | LOG-06 | Neutral | the log level. The test also matches the system's wording of "connection refused", which passes straight through from `std` | Linux asserts the Unix wording; the Windows wording loses its run | - |
| users of `common::uncertain` (`keys.rs` ×3, `streams.rs` ×1, `remote.rs` ×3) and `monitor.rs::uncertain` (×2) | DSC | Neutral, fixture conditioned | `cfg!(unix)`: pid 0 on Unix, this process's pid and start time on Windows. Both make a session discovery cannot judge; the judgement itself is `platform/src/process.rs` + `process/{linux,macos,windows}.rs` | `platform/tests/process.rs`, `process_windows.rs` | - |
| `store.rs`, `shown.rs`, `climon2-monitor-tui/tests/store.rs::sto_02_an_unreadable_store_fails_every_link_command_naming_the_file_and_the_error` | STO-02, #787 | Neutral | `key_files::make_unreadable` is per platform (returns `None` as root); the message carries the system's own error text | Linux | - |
| `climon2-monitor-tui/tests/store.rs::installed` (`cfg!(unix)`: copies with `cp`, else `fs::copy`), `run_in` keeps `SystemRoot` | - | fixture | - | - | - |
| `pair.rs::suggested_host_name` | #1118 | Neutral | computes the expectation with `platform::host_name::get` itself | Linux | - |
| `bindings.rs` texts "Ctrl+Alt is AltGr on Windows", "May not work on macOS unless Option sends Alt" | KEY | Neutral | the same texts on every platform | Linux | - |
| `climon2-monitor-tui/tests/build.rs::cargo_builds_the_plain_or_hooked_monitor_binary_for_its_tests` | ADR 0004, #74 | Neutral | a build fact, per platform build but with no platform code | Linux | - |

Platform conditions in these crates' **sources** that no listed native file holds:
`climon2-monitor-tui/src/delete.rs:65` `DELETE_KEY` is `"Del (fn+⌫)"` under `cfg!(target_os = "macos")`, used by the links dialog's key bar
(`links/mod.rs:177,651,690,693,725`). No integration test in my group asserts the macOS text. `climon2-monitor/src/listing/running.rs:99` and
`climon2-monitor-tui/src/preferences.rs:934,995` are `#[cfg(unix)]` lines inside inline tests.

---

## Summary

### Counts

**e2e crate, judged per test on macOS (441 tests run there):**

| Kind | Tests | Notes |
|---|---|---|
| Neutral | about 376 | about 220 of them judged by doc comment and grep only |
| Both | about 61 | `packaged` 10, `monitor` 11, `upgrade` 5, `instance` 5, `passive_faults` 5, `enclosing` 3, `runtime_directory` 3, `continuity` 3, `kept` 3, `termination_faults` 3, `descriptor_limit` 2, `passive` 2, and 1 each in `shared_home`, `library`, `mixed`, `limits`, `termination`, `records` |
| Platform | 4 | `library.rs` ×2 (macOS only), `passive_faults.rs::installed_library_never_raises_sigpipe_in_its_embedder`, and `packaged.rs::a_fork_during_...` (a Linux fact) |
| Not run on macOS | 6 | Linux only |

Of the Platform and Both halves, about 40 rest on a macOS-only body: `notifier/macos.rs` (15), `process/macos.rs` through enclosing (7),
through stale-daemon proof (3) and through session kill (3), `link_socket/macos.rs` (4), `descriptor_limit/macos.rs` (3), `library/macos.rs` (2 + 2), `connection/macos.rs` (1). The rest are Unix-shared.

**Part 2:** 1,080 tests in 106 files. Platform: 1 (`the_socket_path_limit_is_the_platforms_own`) + `native_layout.rs`'s 2 by target. Both: 7
(2 `runtime_config`, 2 `layout`, `key_08`, the monitor's status file, the chosen-folder refusal). All others Neutral.

### Platform facts proved only here (each needs a unit test before the acceptance test leaves the macOS runner)

1. **macOS never raises SIGPIPE in the embedder** (`connection/macos.rs: quiet`, `SO_NOSIGPIPE`): only `passive_faults.rs::installed_library_never_raises_sigpipe_in_its_embedder`. The platform crate's own test says it cannot see the signal.
2. **A substituted library that has the bootstrap is refused** (`library/macos.rs: image_of`, the `dladdr` branch): only `library.rs::installed_library_substituted_through_dyld_library_path_is_refused`.
3. **The refusal lists a host executable named like the library, in dyld's load order** (`library/macos.rs: named_like`): only `library.rs::substitute_without_a_bootstrap_...`.
4. **An absolute load is not diverted by `DYLD_FALLBACK_LIBRARY_PATH`, the working directory or `current`**: only `library.rs::installed_library_loads_by_absolute_version_path_...` and `mixed.rs::mixed_releases_load_by_exact_version_...`.
5. **The macOS notifier is a close-on-exec pipe and holds exactly `DESCRIPTORS = 2`** (`notifier/macos.rs`): only `instance.rs::installed_library_notification_descriptor_...` and the 14 tests that assert `INSTANCE_DESCRIPTORS`.
6. **Inside or outside a session by terminal** (`enclosing/unix.rs: is_on` + `process/macos.rs: controlling_device`): no test in `climon2-platform`; `enclosing.rs` here and `climon2-cli/tests/enclosing.rs` are the only ones.
7. **`PATH_MAX` bounds a native path** (`native_path.rs` unix body): only `instance.rs::installed_library_create_rejects_invalid_identity_and_paths_without_handles`.
8. **The relay's exec restart** (`climon2-relay/src/unix.rs: restarted, exec`: same process, limit restored first, the new version's status is the terminal's): only `upgrade.rs`, `shared_home.rs::home_06_an_upgrade_restart_...` (and Linux's `relay_stop.rs`). Whole-product.
9. **The CLI's exec hand-off keeps its PID, and a failed one stops the daemon** (`climon2-cli/src/unix.rs: exec_client, stop_daemon`): only `packaged.rs::installed_log_headers_...` and `missing_installed_client_after_ready_...`. Unsure: I did not read `climon2-cli/tests`.
10. **The macOS archive's file list and `-macos-universal` name** (`support/mod.rs: extract_payload`): only in the macOS archive job's run of this crate.
11. Part 2: the `.dylib` and `.dll`/`c2.exe` branches of `climon2-core/tests/layout.rs`, and the Apple targets of `native_layout.rs`, run only on their own runners.

### Neutral tests with no Linux counterpart

None in the e2e crate: every Neutral test is the same function on Linux. In Part 2, none on macOS. On Windows, the Windows wording in
`redial.rs::log_06_...` and the Windows branch of the `uncertain` fixtures have no Linux run, but what they assert is Neutral.

### Could not decide

- `monitor.rs::saving_removes_temporary_files_that_ended_processes_left_behind` (SET-05): which call decides "no longer running" (not found by grep in `preferences.rs`).
- `monitor.rs`, `continuity.rs`, `kept.rs`, and the library suites: the Both rows come from doc comments and names. Each of these passes through the PTY, raw mode and process seams, so more of their tests may hold a Unix-shared assertion (exact termios, signal status) than I listed. None found rests on a macOS-only body beyond those listed.
- `native_layout.rs`: whether clang on Linux can check the two Apple targets (`-fsyntax-only` against `client-v1.h`) was not tried.
- `packaged.rs::installed_real_vim_edits_and_saves`, `installed_real_less_navigates_and_resizes`: Neutral by the brief's rule, yet they are the only runs against Apple's vim and less. The owner should say whether that compatibility evidence is wanted on macOS.
- Closer tests named from `climon2-install/tests`, `climon2-cli/tests` and `platform/tests/*_windows.rs` were found by grep, not read.
