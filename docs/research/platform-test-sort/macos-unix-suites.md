# Sort D: Unix test files, judged from the macOS side

Checkout: `origin/main` at `b840585b`. Read only; nothing was built or run.

Reading rules used here:

- Every file below also runs on Linux (`cfg(unix)`, `cfg(any(macos, linux))`, or no `cfg`). So for a Neutral test, and for a Unix-shared Platform fact, the Linux counterpart is **the same test on Linux**. I write "same test" for that.
- **Unix-shared**: the deciding body has no condition between Linux and macOS.
- **macOS-only**: a `*/macos.rs` body or a `cfg(target_os = "macos")` line decides the outcome.
- **macOS-only (passed through)**: the macOS body is on the path and must not fail, but the assertion is about something else. Moving the test to Linux loses a smoke run of that body, not a stated fact.
- **Unix-shared body, macOS kernel**: the code is shared, but only the macOS kernel can make the test fail (or the test exists because of a macOS kernel bug). Linux passes it whatever the code does. These lose real coverage if they run on Linux only. I flag each one.
- Groups 3 to 5 and `exec.rs` are judged in clusters. Their Neutral / Both split is approximate (marked "about"). The rows that name a macOS body are exact.

## Group 1: `crates/climon2-platform/tests/`

All are contract suites of a `climon2-platform` seam, so all are Platform, unit-sized, by definition. The split is Unix-shared against macOS-only.

### chosen_runtime.rs

`crates/climon2-platform/tests/chosen_runtime.rs`, `#![cfg(unix)]`, 165 lines, 6 tests, all Platform Unix-shared.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `a_missing_folder_is_created_private_and_used_again`, `only_the_settings_choose_the_folder`, `a_folder_others_could_use_is_refused_and_never_repaired`, `another_users_folder_is_refused`, `a_link_or_a_file_in_the_folders_place_is_refused`, `a_folder_whose_parent_is_missing_is_refused_by_name` | #134 | Platform, Unix-shared | `runtime.rs`: `RuntimeDirectory::configured/chosen/prepare`, `mod unix::bind`; `private.rs`: `private_directory` (Unix body) | same test | unit-sized |

### connection.rs

`crates/climon2-platform/tests/connection.rs`, `#![cfg(any(macos, linux))]`, 42 lines, 2 tests, all Platform Unix-shared.

| Test | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue19_socket_connection_waits_for_real_readiness_until_the_deadline` | #19 | Platform, Unix-shared | `connection.rs`: `connect`, `wait` (no `cfg`); `waiting.rs`: `mod unix::wait` | same test | unit-sized |
| `issue311_only_a_missing_or_refusing_socket_says_nobody_listens` | #311 | Platform, Unix-shared | `connection.rs`: `nobody_listening` | same test | unit-sized |

Note: neither test touches `connection/macos.rs` (`quiet`, `send`). That is in `notifier.rs`.

### daemon.rs

`crates/climon2-platform/tests/daemon.rs`, `#![cfg(any(macos, linux))]`, 411 lines, 16 tests (3 are `#[ignore]` fixtures), mixed: 12 Unix-shared, 4 macOS-only.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue19_an_inherited_readiness_pipe_closes_on_exec`, `issue19_descriptor_3_carries_readiness`, `issue19_a_readiness_descriptor_that_is_not_open_is_refused`, `issue19_readiness_failure_writer_preserves_all_launch_codes_over_real_pipe` | #19 | Platform, Unix-shared | `daemon.rs`: `mod unix::ReadinessWriter::from_inherited`, `close_on_exec`; `ReadinessWriter::send` (no `cfg`) | same test | unit-sized |
| `issue19_dropping_a_pending_daemon_kills_and_reaps_it`, `issue19_the_longest_readiness_failure_message_arrives_whole`, `issue19_daemon_exec_is_detached_and_readiness_preserves_launch_failure`, `issue19_empty_readiness_kills_daemon_and_cleans_metadata_before_socket`, `issue19_invalid_readiness_reply_kills_daemon_and_cleans_files`, `issue19_readiness_uses_real_five_second_absolute_deadline`, `issue19_interrupted_readiness_wait_keeps_its_deadline` | #19 | Platform, Unix-shared; macOS-only passed through | `daemon.rs`: `mod unix::spawn`, `PendingDaemon::wait_ready/abort`, `read_deadline`, `readable`. Passed through on macOS: `daemon.rs:287` `close_all_on_exec`, `process/macos.rs`: `before_fork`, `start_time` | same test; inline `daemon.rs` tests `a_reply_waiting_past_the_deadline_is_read`, `no_reply_past_the_deadline_times_out_at_once` | unit-sized |
| `owned_daemon_fixture` (ignored fixture) | - | fixture of the rows above | - | - | - |
| `issue158_a_daemon_holds_no_leaked_descriptor_of_its_starter` + `owned_leak_fixture` (ignored) | #158 | Platform, **macOS-only** | `daemon.rs:287`: macOS `close_all_on_exec` (`getdtablesize` + `fcntl` loop). On Linux the `close_range` body at `daemon.rs:278` decides | **only here** (no inline test) | unit-sized |
| `issue19_daemon_spawn_survives_concurrent_libnotify_initialisation` + `owned_fork_race_fixture` (ignored) | #19 | Platform, **macOS-only**; both functions are `#[cfg(target_os = "macos")]` | `process/macos.rs`: `before_fork` (`notify_is_valid_token`), called by `daemon.rs: unix::spawn` | **only here** | unit-sized |

Note: `issue158...` runs on Linux too, but there it proves the Linux body. The macOS body has no other test.

### descriptor_limit.rs

`crates/climon2-platform/tests/descriptor_limit.rs`, `#![cfg(unix)]`, 76 lines, 4 tests (1 ignored fixture), all Platform Unix-shared.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue1256_a_raised_limit_is_put_back_for_the_next_program`, `issue1256_the_hard_limit_bounds_a_raise`, `issue1256_a_limit_high_enough_stays`, `raising_fixture` (ignored) | #1256 | Platform, Unix-shared | `descriptor_limit.rs`: `mod native::raise`, `restore`, `raised`, `read`, `write` | same test; inline `the_limit_rises_to_what_is_needed_within_what_is_allowed` | unit-sized |

Note: the limits used (100 to 600) are far below `kern.maxfilesperproc`, so `descriptor_limit/macos.rs: kernel_most` never decides here. Its value is proved by its own inline test `the_most_is_what_sysctl_reports` (macOS only) and by inline `the_kernel_allows_more_than_a_shells_usual_limit`. No test raises a limit against an unlimited hard limit on macOS, which is the case `kernel_most` exists for.

### hangup.rs

`crates/climon2-platform/tests/hangup.rs`, `#![cfg(any(macos, linux))]`, 72 lines, 1 test, Platform Unix-shared with a macOS body passed through.

| Test | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue19_closing_real_controlling_pty_delivers_hangup` | #19, #248 | Platform, Unix-shared; macOS-only passed through | `process.rs`: `mod unix::hangup`, `end_hangup`, `TerminalSession::new/observe`, `Terminal::from_path`. Passed through: `process/macos.rs`: `listed_pids` | same test | unit-sized |

### library.rs

`crates/climon2-platform/tests/library.rs`, `#![cfg(any(macos, linux))]`, 505 lines, 12 tests, mixed: 9 Unix-shared (shared loader code), 3 macOS-only.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `missing_library_is_refused_without_substituting_another_release` | LIB-02, #84 | Platform, Unix-shared | `library.rs`: `mod unix::bootstrap`, `unloadable` (`File::open` fails) | same test | unit-sized |
| `two_loads_of_one_version_share_one_library`, `bootstrap_without_a_revision_one_description_is_refused`, `contained_bootstrap_failure_is_refused_and_recoverable`, `a_description_without_capabilities_loads_with_none`, `contained_bootstrap_failure_that_leaves_its_output_is_a_malformed_description`, `library_describing_another_release_is_refused`, `malformed_description_is_refused_before_any_instance`, `requirements_are_accepted_at_their_minimums` | LIB-01, LIB-02, #84, #503 | Platform; decided by loader code with no `cfg` (`library.rs`: `Loader`, `validate`, `describe`, `shape`, `identity`, `requirements`, `functions`); macOS-only passed through | Passed through on macOS: `library/macos.rs`: `loaded_instead` → `image_of` must name the requested path on every successful open | same test | unit-sized |
| `library_without_the_bootstrap_is_refused_and_stays_loaded` | LIB-02 | Platform, **macOS-only** decides on macOS | `library/macos.rs`: `loaded_instead` with a null symbol → `images()` must list the requested file, else the refusal would be `SubstitutedImage`, not `MissingSymbol`. On Linux `library/linux.rs` returns `None` | **only here** for the null-symbol path; also `climon2-client/tests/termination.rs::a_missing_wrong_release_or_faulty_library_fails_before_any_connection` (further) | unit-sized |
| `library_the_dynamic_loader_cannot_load_is_classified_by_the_loaders_checks` | LIB-02 | Platform, **macOS-only** decides on macOS; the test body branches on `cfg!(target_os = "linux")` and `cfg!(target_arch = "aarch64")` | `library/macos.rs`: `runs_here` (`macho_best_slice_in_fd`), `ARCHITECTURE`. On Linux `library/linux.rs: runs_here` | **only here** | unit-sized |
| `library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap` | LIB-01, #84; `#[cfg(target_os = "macos")]` | Platform, **macOS-only** | `library/macos.rs`: `loaded_instead`, `images`, `named_like` | **only here** in the platform crate; `climon2-e2e/tests/library.rs` (lines 440 to 504) asserts `SubstitutedImage` whole-product | unit-sized |

Note: the case "dyld loaded another file that does export the bootstrap" (`image_of` names a file other than the one requested) has no test in this file. `climon2-e2e/tests/library.rs` has two `DYLD_LIBRARY_PATH` tests; I did not read which path each takes. Unsure.

### notifier.rs

`crates/climon2-platform/tests/notifier.rs`, `#![cfg(any(macos, linux))]`, 80 lines, 4 tests, all Platform macOS-only on macOS.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue312_a_notifier_is_readable_from_a_raise_until_cleared`, `issue312_a_waker_never_blocks`, `a_notification_descriptor_cleared_twice_returns_at_once` | #312 | Platform, **macOS-only** | `notifier/macos.rs`: `Notifier::new/waker/raise/clear/set/descriptor`, `nonblocking` (a pipe; Linux uses `notifier/linux.rs`). The third test exists because of a macOS hang | **only here** | unit-sized |
| `issue312_a_send_to_a_closed_peer_fails_with_epipe` | #312 | Platform, **macOS-only** | `connection/macos.rs`: `quiet` (`SO_NOSIGPIPE`), `send` | **only here** in the platform crate. The test says itself it cannot see the signal: the test binary ignores `SIGPIPE`. The signal is proved by `climon2-e2e/tests/passive_faults.rs::installed_library_never_raises_sigpipe_in_its_embedder` (LIB-05, whole-product) | unit-sized |

### origin.rs

`crates/climon2-platform/tests/origin.rs`, `#![cfg(target_os = "linux")]`, 105 lines, 1 test. **Does not run on macOS.**

| Test | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue133_only_a_stable_machine_id_is_part_of_the_origin` | #133, ADR 0014 | Platform, Linux-only | `origin/linux.rs`: `current_at`, `Sources` | - | unit-sized |

macOS has no such file. `origin/macos.rs` (`here`, `pid_namespace`) is proved by `crates/climon2-platform/tests/process.rs::macos_origin_is_the_hardware_uuid` (unit-sized, `#[cfg(target_os = "macos")]`), and further off by `climon2-daemon/tests/lifecycle.rs::issue133_a_daemon_records_its_origin`.

### presentation.rs

`crates/climon2-platform/tests/presentation.rs`, `#![cfg(any(macos, linux))]`, 134 lines, 4 tests (1 ignored fixture), all Platform Unix-shared.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue37_created_time_uses_the_subprocess_local_timezone`, `the_offset_from_utc_is_the_subprocess_local_timezones_at_each_instant`, `issue37_table_width_follows_real_stdout_terminal_with_80_fallback`, `owned_presentation_fixture` (ignored) | #37, #515, LOG-02 | Platform, Unix-shared | `presentation.rs`: `mod unix::local_datetime`, `utc_offset`, `columns` | same test | unit-sized |

### process.rs

`crates/climon2-platform/tests/process.rs`, `#![cfg(any(macos, linux))]`, 748 lines, 24 tests. On macOS 18 run: 10 Unix-shared, 8 macOS-only. 6 are Linux-only.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `macos_origin_is_the_hardware_uuid` | #133, ADR 0005; `#[cfg(target_os = "macos")]` | Platform, **macOS-only** | `origin/macos.rs`: `here` (`gethostuuid`); `origin.rs`: `current` | **only here** | unit-sized |
| `issue26_identity_uses_start_time_and_refuses_zero_or_pid_reuse` | #26 | Platform, **macOS-only** decides on macOS | `process/macos.rs`: `start_time`, `bsd_info`, `started_micros`, `missing_process`; `process.rs`: `unix::is_same_process`, `pid` | **only here** | unit-sized |
| `issue19_kill_session_kills_every_job_but_not_new_sessions`, `issue19_kill_session_only_signals_session_members_on_the_given_terminal`, `issue19_kill_session_never_enumerates_beyond_terminal_and_observed_groups`, `issue19_kill_session_reaches_the_leaders_group_without_later_observation`, `issue19_kill_session_spares_the_calling_process` | #19, #27 | Platform, **macOS-only** decides (with shared membership logic) | `process/macos.rs`: `listed_pids` (`proc_listpids`), `start_time`; `process.rs`: `unix::TerminalSession::new/observe/kill`, `members`, `in_session` | **only here** | unit-sized |
| `issue19_hangup_escalates_group_after_real_five_seconds` | #19 | Platform, Both halves: Unix-shared grace, **macOS-only** member listing | `process.rs`: `unix::hangup`, `end_hangup`; `process/macos.rs`: `listed_pids` | **only here**; `hangup.rs` covers the non-ignoring case | unit-sized |
| `issue19_waitpid_preserves_exit_and_real_signal_status`, `issue19_waitpid_refuses_non_child_instead_of_fabricating_exit_status`, `issue19_signal_group_signals_the_group_and_tolerates_a_nonexistent_one`, `issue19_terminal_must_be_a_character_device`, `issue15_bad_cwd_is_rejected_before_pty_can_fall_back`, `issue15_file_and_unsearchable_cwd_are_rejected`, `issue312_the_descriptor_limit_is_the_soft_limit`, `issue312_only_emfile_and_enfile_are_out_of_descriptors`, `issue312_an_immediate_exit_ends_with_its_code_and_flushes_nothing` | #19, #15, #312 | Platform, Unix-shared | `process.rs`: `unix::wait`, `try_wait`, `decode_status`, `signal_group`, `Terminal::from_path`, `validate_cwd`, `descriptor_limit`, `out_of_descriptors`, `exit_immediately` | same test; inline `only_real_process_groups_are_signal_targets` | unit-sized |
| `owned_process_fixture` (ignored) | - | fixture; has a `#[cfg(target_os = "linux")]` block | - | - | - |
| Linux only, not run on macOS: `linux_origin_is_the_machine_id_and_the_pid_namespace`, `linux_daemon_identity_does_not_depend_on_the_wall_clock_epoch`, `procfs_reaping::*` (2, `linux` + `x86_64`), `linux_identity_handles_arbitrary_name_bytes_and_uses_epoch_microseconds`, `issue645_kill_session_reaches_an_orphaned_job_that_is_not_the_leaders_descendant` | #133, #204, #645 | Platform, Linux-only | `process/linux.rs`, `origin/linux.rs` | - | unit-sized |

Notes:
- `process/macos.rs` has no inline tests. This file is its only unit-sized proof.
- Not proved in this file on macOS: `is_same_daemon` (the Linux twin test is Linux-only), `stable_start`, `controlling_device`. See the Summary table.
- #645 (an orphaned job) is asserted on Linux only. Nothing asserts it on macOS.

### production_runtime.rs

`crates/climon2-platform/tests/production_runtime.rs`, `#![cfg(unix)]`, 96 lines, 2 tests. On macOS 1 runs.

| Test | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `production_runtime_isolates_homes_and_authenticates_real_sockets` | #18 | Platform, Both halves: Unix-shared directory and socket; **macOS-only** peer UID | Shared: `runtime.rs`: `RuntimeDirectory::prepare`, `unix::bind`, `runtime_root`; `peer.rs`: `unix::accept`, `authenticate`. macOS: `peer/macos.rs`: `uid` (`getpeereid`) | `runtime.rs::issue18_home_is_created_then_canonicalized_and_socket_is_private_and_authenticated` asserts the same UID fact | unit-sized |
| `live_socket_and_directory_are_refreshed_before_tmp_cleanup` | `#[cfg(target_os = "linux")]`; not run on macOS | Platform, Linux-only | `runtime/linux.rs`: `SocketFreshness` | - | unit-sized |

Note: `runtime/macos.rs: SocketFreshness` is a no-op and has no test at all.

### pty.rs

`crates/climon2-platform/tests/pty.rs`, `#![cfg(unix)]`, 83 lines, 1 test, Platform, Unix-shared body, macOS kernel.

| Test | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `concurrent_processes_allocate_ptys_without_kernel_races` | #21.5, #38 | Platform, **Unix-shared body, macOS kernel** | `pty.rs`: `mod unix::allocation`, `locked`, `lock` (a per-user `flock`) | same test runs on Linux but cannot fail there: the race (`EREDRIVEOPEN`) is Darwin's. **Only the macOS run proves the lock works.** Inline `pty.rs` tests exist (3) | unit-sized |

### runtime.rs

`crates/climon2-platform/tests/runtime.rs`, `#![cfg(any(macos, linux))]`, 124 lines, 5 tests: 4 Unix-shared, 1 with a macOS-only half.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue18_private_directory_refuses_symlink_file_and_permissive_mode_without_repair`, `issue18_private_directory_refuses_existing_root_owned_directory_without_repair`, `issue311_a_private_file_is_new_owner_only_and_never_a_symlink`, `issue312_a_new_file_keeps_the_umask_and_never_replaces_a_file` | #18, #311, #312 | Platform, Unix-shared | `private.rs`: `private_directory`, `create_private_file`, `create_new_file` (Unix bodies) | same test | unit-sized |
| `issue18_home_is_created_then_canonicalized_and_socket_is_private_and_authenticated` | #18 | Platform, Both halves: Unix-shared socket mode and path budget; **macOS-only** peer UID | Shared: `runtime.rs`: `canonical_home`, `unix::bind`, `within_budget`; `peer.rs`: `unix::authenticate_uid`. macOS: `peer/macos.rs`: `uid` | **only here** and in `production_runtime.rs` | unit-sized |

### seam_handover.rs

`crates/climon2-platform/tests/seam_handover.rs`, `#![cfg(unix)]`, 292 lines, 6 tests: 2 Unix-shared, 4 through the macOS-only `listening`.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `the_program_a_command_runs_holds_the_listener_and_the_lock`, `a_value_that_names_no_listener_and_lock_is_refused` | #509 | Platform, Unix-shared | `handover.rs`: `Handover::pass`, `take` (parsing); `link_socket/unix.rs`: `into_socket`, `descriptor`; `home_lock/unix.rs` | same test; inline `handover.rs` tests (2) | unit-sized |
| `a_hand_over_taken_is_the_listener_and_the_lock_that_were_passed`, `every_listener_is_handed_over_with_the_lock`, `a_listener_taken_over_is_non_blocking` | #509 | Platform, Unix-shared; macOS-only passed through | `handover.rs`: `take`; `link_socket/unix.rs`: `check_handed`, `from_handed`. Passed through: `link_socket/macos.rs`: `listening` must say yes | same test | unit-sized |
| `a_value_that_names_something_else_is_refused_and_leaves_it_open` | #509, #1076 | Platform, **macOS-only** decides on macOS | `link_socket/macos.rs`: `listening` must say no for a descriptor that is no listener (`TCP_CONNECTION_INFO`) | inline `link_socket/unix.rs::only_a_listener_is_listening` (runs on macOS, calls the macOS body) | unit-sized |

### terminal.rs

`crates/climon2-platform/tests/terminal.rs`, `#![cfg(any(macos, linux))]`, 529 lines, 16 tests (1 ignored fixture): 12 Unix-shared, 1 macOS-only, 3 Unix-shared body with macOS kernel.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue20_real_pty_raw_mode_restores_on_drop_and_panic_without_screen_sequences`, `issue20_second_raw_mode_owner_is_refused`, `issue20_real_pty_size_and_zero_fallback`, `issue20_signals_coalesce_resize_and_report_exit_signal`, `issue19_daemon_ignores_hup_int_pipe_and_defers_term_in_owned_process`, `issue20_tty_requires_both_stdin_and_stdout_but_not_stderr`, `owned_terminal_fixture` (ignored) | #19, #20 | Platform, Unix-shared | `terminal.rs`: `mod unix::RawMode`, `size`, `Signals::client/daemon`, `require_ttys` | same test | unit-sized |
| `a_prompt_flushes_type_ahead_reads_bytes_singly_and_ends_on_signals`, `a_prompt_answers_with_a_recorded_signal_over_enter`, `a_prompt_keeps_ignored_signals_and_puts_back_each_disposition`, `a_prompt_reads_a_lost_terminal_as_gone`, `a_hang_up_anywhere_in_a_prompt_answers_gone` | #139 | Platform, Unix-shared | `terminal.rs`: `unix::Prompt`, `hung_up`, `read_terminal`, prompt signal handlers; `ask` (no `cfg`) | same test; inline `a_prompts_poll_ends_with_nothing_typed_and_a_later_key_is_read`, `only_eio_is_a_hang_up` | unit-sized |
| `a_program_on_a_terminal_it_found_non_blocking_delivers_its_whole_last_frame` | #1120 | Platform, **macOS-only** | `terminal/macos.rs`: `drain_unread` (`tcdrain`), called from `terminal.rs:283` `Nonblocking::drop`. On Linux the empty `drain_unread` at `terminal.rs:297` passes it | **only here** | unit-sized |
| `a_program_on_a_blocking_terminal_delivers_its_whole_last_frame` | #1120 | Platform, **Unix-shared body, macOS kernel** | `terminal.rs`: `unix::Nonblocking::drop` gives the flags back. Linux keeps unread output whatever the flags, so only macOS can fail it | same test on Linux cannot fail | unit-sized |
| `a_screen_output_waits_for_room_on_a_full_non_blocking_terminal` | #1032, #1118 | Platform, Unix-shared (macOS found the bug: its terminals hold about 1 KiB) | `terminal.rs`: `unix::ScreenOutput::room/write/flush` | same test (1 MiB overfills Linux too, so Linux does prove it) | unit-sized |
| `a_full_non_blocking_terminal_refuses_the_rest_of_a_plain_write` | #1032 | Platform fact of the kernel alone: no climon2 code is called (a reproduction) | none; `std` write on a full PTY | same test | unit-sized |

### waiting.rs

`crates/climon2-platform/tests/waiting.rs`, `#![cfg(any(macos, linux))]`, 67 lines, 3 tests, all Platform Unix-shared.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `issue310_one_wait_reports_each_ready_handle_until_the_timeout`, `issue310_a_hung_up_peer_is_ready`, `issue310_idle_slots_wait_out_the_timeout` | #310 | Platform, Unix-shared | `waiting.rs`: `mod unix::Watch`, `wait` (`poll`) | same test | unit-sized |

## Group 2: `crates/climon2-cli/tests/`

### attach.rs

`crates/climon2-cli/tests/attach.rs`, `#![cfg(any(macos, linux))]`, 374 lines, 9 tests: 8 Neutral, 1 Both.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `a_selector_must_match_exactly_one_live_session`, `a_session_without_attach_capabilities_is_refused`, `attach_needs_a_terminal`, `a_session_of_an_uninstalled_version_names_that_version`, `kill_selects_exactly_one_live_session`, `kill_refuses_an_older_session_without_capabilities`, `kill_of_an_uninstalled_version_names_that_version_and_ignores_config`, `attach_validates_only_the_client_configuration` | DSC-06 (CLI part), CFG-01 | Neutral (CLI selection, discovery, config) | - | same test | - |
| `a_session_cannot_attach_to_itself` | DSC-06 (CLI part), #681 | Both: Neutral refusal; Platform **macOS-only** "this process is inside the session" | `enclosing.rs`: `within`, `is_own`; `enclosing/unix.rs`: `is_on`, `started`; `process/macos.rs`: `controlling_device`, `stable_start` | `climon2-cli/tests/enclosing.rs::a_process_on_the_sessions_terminal_is_inside_it` (not in this group; not conditioned, so it runs on macOS). No test in `climon2-platform/tests/` | whole-product here; the fact is unit-sized |

### exec.rs

`crates/climon2-cli/tests/exec.rs`, `#![cfg(any(macos, linux))]`, 1663 lines, 35 tests: about 13 Neutral, about 12 Both with Unix-shared facts, 10 Both with a macOS-only fact. Clustered.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `invalid_exec_config_is_rejected_before_session_side_effects`, `invalid_home_and_filter_fail_with_only_actual_written_log_paths`, `log_filter_is_forwarded_to_companions_without_changing_command_environment`, `log_suffix_escapes_control_characters_in_the_actual_absolute_home`, `exec_restores_a_waiting_alternate_screen_without_application_redraw`, `packaged_client_can_detach_and_reattach_to_a_live_session`, `missing_client_after_ready_cleans_command_and_names_version_with_logs`, `kill_terminates_a_detached_session_silently_after_cleanup`, `attach_overwrites_an_inherited_kill_envelope`, `an_unconfirmed_kill_fails_at_the_deadline_and_reaps_only_its_helper`, `a_client_that_never_starts_is_stopped_at_the_backstop`, `a_config_edit_before_the_client_starts_changes_neither_client_nor_daemon` | CFG-01, DSC-06, LIM-01, ADR 0023, #17, #19, #25, #28, #470, #1260 | Neutral (config, logs, kill policy, restoration) | - | same test | - |
| `settings_ignore_only_darwins_pendin` | #465 | Neutral: it tests the test file's own `settings` helper on fixed strings | - | same test | - |
| `exec_rejects_non_tty_before_creating_a_session`, `exec_requires_both_stdin_and_stdout_ttys_but_not_stderr`, `packaged_exec_preserves_final_command_status`, `packaged_exec_preserves_runtime_argv_cwd_environment_and_initial_size`, `startup_failure_codes_and_signal_exit_are_preserved`, `resizing_outer_terminal_resizes_the_running_command`, `never_ready_daemon_is_killed_at_its_real_five_second_deadline`, `unexecutable_client_after_ready_cleans_daemon_and_command`, `cli_symlink_does_not_change_companion_resolution`, `zero_initial_terminal_size_falls_back_to_80_by_24`, `deleted_working_directory_is_startup_status_126`, `kill_while_attached_gives_the_client_the_signal_status` | #17, #19, #20, #29, #36 | Both: Neutral launch policy; Platform Unix-shared tty check, exec, wait status, `SIGWINCH`, readiness deadline | `climon2-cli/src/unix.rs`: `exec_client`, `stop_daemon`; `climon2-daemon/src/pty.rs`: `spawn`, `exec_command`, `launch_code`; `climon2-platform` `terminal.rs`: `unix::require_ttys`, `size`, `Signals`; `daemon.rs`: `unix::spawn`, `wait_ready`; `process.rs`: `unix::validate_cwd`, `wait` | same test; closer: `climon2-platform/tests/terminal.rs` (`issue20_*`), `daemon.rs` (`issue19_readiness_uses_real_five_second_absolute_deadline`), `process.rs` (`issue15_*`, `issue19_waitpid_*`) | whole-product |
| `nested_warning_uses_exact_ordinal_and_overflow_never_spawns`, `actual_nested_bash_session_increments_depth_and_sees_the_fixed_terminal_identity`, `a_nested_start_keeps_its_warning_on_screen_until_enter_and_ctrl_c_cancels_it`, `a_resize_while_the_prompt_waits_is_the_size_the_session_starts_at`, `neither_a_top_level_nor_a_deliberate_nested_start_warns_or_waits`, `a_nested_detached_start_warns_without_waiting_unless_deliberate`, `the_nested_prompt_shows_on_the_terminal_when_stderr_is_redirected`, `a_signal_while_the_prompt_waits_exits_with_its_status_and_restores_the_terminal`, `after_enter_sigterm_and_sighup_end_exec_while_the_session_starts`, `a_nested_start_from_a_deleted_working_directory_fails_before_the_prompt` | #29, #36, #139, #437, #465 | Both: Neutral nesting policy and prompt text; Platform Unix-shared prompt; Platform **macOS-only** "inside a session" | macOS: `process/macos.rs`: `controlling_device`, `stable_start` through `enclosing/unix.rs`. Shared: `terminal.rs`: `unix::Prompt`, prompt signals | `climon2-cli/tests/enclosing.rs` for the inside check; `climon2-platform/tests/terminal.rs` (`a_prompt_*`) for the prompt | whole-product |

Conditioned on `target_os` inside the file: `Layout::live_pids` picks `ps` flags per system (lines 160 to 163); a `const` assertion `libc::PENDIN == DARWIN_PENDIN` is `#[cfg(target_os = "macos")]` (line 1530). `a_signal_while_the_prompt_waits...` masks Darwin's `PENDIN` before it compares `stty -g`: that masking only matters on macOS.

### list.rs

`crates/climon2-cli/tests/list.rs`, `#![cfg(unix)]`, 988 lines, 23 tests. On macOS 22 run: 14 Neutral, 3 Both Unix-shared, 5 Both with a macOS-only fact. 1 is Linux-only.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `list_presentation_quotes_controls_and_fits_terminal_width`, `malformed_metadata_is_hidden_warned_and_never_deleted`, `failed_hello_retains_artifacts_under_a_single_two_second_deadline`, `stalled_partial_hello_does_not_block_past_the_discovery_deadline`, `frozen_probes_are_concurrent_and_sort_newest_first`, `list_shows_version_state_and_clients_only_when_advertised`, `list_names_each_session_and_prints_no_control_sequence`, `list_json_adds_the_name_color_and_note_or_null`, `list_names_sessions_from_the_hello_reply_alone`, `list_json_adds_the_state_object_or_null`, `malformed_hello_extensions_are_logged_and_the_session_stays_live`, `well_formed_hello_extensions_are_not_logged`, `list_quotes_only_the_arguments_that_need_it`, `list_args_that_exactly_fit_are_whole_and_one_cell_less_is_truncated` | #37, #600, DSC-06 (CLI part), ADR 0001 | Neutral | - | same test | - |
| `list_args_fit_the_real_stdout_terminal_width`, `list_created_column_uses_the_local_timezone` | #37, DSC-06 | Both: Neutral table; Platform Unix-shared width and local time | `presentation.rs`: `unix::columns`, `local_datetime` | `climon2-platform/tests/presentation.rs` (`issue37_*`) | unit-sized fact |
| `live_daemon_list_preserves_the_controlling_session_and_json_arguments` | #37, DSC-06 | Both: Neutral probe; Platform Unix-shared (a real daemon, the caller's controlling session) | `climon2-daemon/src/pty.rs`; `climon2-discovery` probe | same test | whole-product |
| `stale_cleanup_requires_connection_refusal_and_proven_dead_identity`, `already_missing_stale_socket_does_not_report_cleanup_failure`, `gone_pid_is_stale_but_wrong_or_malformed_hello_never_is`, `stale_metadata_cannot_unlink_a_regular_file_as_a_socket`, `every_probe_diagnostic_is_logged_once_with_its_errno` | #26, #37, #77, #133, DSC-06 | Both: Neutral discovery policy; Platform **macOS-only** "this daemon is the same one / is gone" | `process/macos.rs`: `is_same_daemon` (PID + start time), `start_time`. On Linux `process/linux.rs` decides by boot ID and start ticks | `climon2-platform/tests/process.rs::issue26_...` covers `start_time` and `is_same_process`; **`macos::is_same_daemon` itself has no closer test** | unit-sized fact |
| `uncertain_linux_daemon_identity_is_warned_and_metadata_is_retained` | DSC-06; `#[cfg(target_os = "linux")]`, not run on macOS | Both, Linux-only half | `process/linux.rs` | - | - |

### relay.rs

`crates/climon2-cli/tests/relay.rs`, `#![cfg(unix)]`, 158 lines, 4 tests: 1 Neutral, 3 Both Unix-shared.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `a_relay_usage_error_starts_nothing_and_touches_no_home` | CM5 | Neutral | - | same test | - |
| `relay_and_r_run_the_relay_of_the_clis_own_version_with_their_arguments`, `a_version_without_a_relay_fails_naming_the_version`, `monitor_pair_runs_the_versions_monitor_with_the_verb_and_the_address` | #499, #501, RLY-01, X1-2, CM6 | Both: Neutral argument hand-on; Platform Unix-shared hand-off by exec to a shell script | `climon2-cli/src/unix.rs` (the hand-off) | same test | whole-product (CLI plus a stand-in script) |

## Group 3: `crates/climon2-client/tests/`

### bridge.rs

`crates/climon2-client/tests/bridge.rs`, `#![cfg(any(macos, linux))]`, 2756 lines, 49 tests. On macOS 48 run: about 16 Neutral, about 32 Both with Unix-shared terminal facts, none decided by a macOS-only body. 1 is Linux-only. Judged at file level.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `hello_rejects_mismatched_session_protocol_version_and_unexpected_frames`, `hello_deadline_is_absolute_across_partial_reply`, `attach_refusal_or_unexpected_reply_fails_without_raw_mode`, `disconnect_before_attached_names_the_session`, `invalid_length_prefix_closes_immediately_without_a_type_byte`, `nonexistent_socket_and_bad_metadata_fail_without_touching_termios`, `a_missing_library_fails_attach_before_any_connection`, `log_filter_reaches_client_through_environment_without_cli_flags`, `attach_gives_the_library_its_own_log_beside_the_clients_session_log`, `concurrent_clients_on_one_session_each_write_their_own_log`, `attach_passes_exactly_the_published_limits_table`, `a_result_known_at_the_open_ends_the_client_with_that_status`, `a_signalled_command_ends_the_client_with_128_plus_the_signal`, `a_close_inside_a_frame_is_a_lost_connection`, `ordinary_attach_reports_viewing_and_acknowledges_once_ready_after_attach_and_takeover`, `a_lone_escape_goes_on_after_the_release_delay_and_otherwise_waits` | COM-01, LIB-02, STA-08, ADR 0001, #17, #25, #28, #328 | Neutral (wire, hello, logs, limits table). Unsure on the last one: it also exercises `terminal.rs: unix::LONE_ESCAPE` | - | same test | - |
| All other 32 tests that run on macOS (raw mode, restore, typed-ahead keys, placeholder, resize, detach, signals, blocked output and input, EOF and EIO, one-way and separate descriptors, read-ahead bound, idle sleep) | COM-01, #9, #19, #20, #25, section 1.7.1, 3.5, 6.3 | Both: Neutral bridge and client behaviour; Platform Unix-shared terminal facts | `climon2-platform` `terminal.rs`: `mod unix::RawMode`, `Bridged`, `Nonblocking`, `ScreenOutput`, `Signals::client`, `hung_up`; `waiting.rs`: `unix::wait`. The client crate has no Unix-only source of its own | same test; closer for the terminal half: `climon2-platform/tests/terminal.rs` (`issue20_*`, last-frame tests) | whole-product (client executable, client library, hand-written peer) |
| `input_consumed_by_another_reader_after_poll_is_not_a_hang_up` | COM-01, #20; `#[cfg(all(target_os = "linux", target_env = "gnu"))]`, not run on macOS | Both, Linux-only | - | - | - |

Conditioned on `target_os` inside the file: `WAS_WRITTEN` (Darwin's `FWASWRITTEN`, masked from compared flags), `one_way` and `reopen` (how the test reopens a terminal), `wait_received` (empty on macOS), `cpu_time`, and a Linux-only block inside `terminal_eof_or_eio_is_silent_status_129_and_closes_connection`. `Pty::assert_restored` masks `PENDIN`. All of these are test tooling, not product assertions.

Notes: `separate_stdin_and_stdout_descriptions_both_get_their_flags_back` and `one_way_descriptors_are_bridged_and_restored` are Unix-shared in code, but their docs say the shapes come from macOS (`c2 attach < /dev/tty`). No bridge test asserts the macOS drain of `terminal/macos.rs`; unsure whether any `Pty::finish` would catch its loss.

### termination.rs

`crates/climon2-client/tests/termination.rs`, `#![cfg(any(macos, linux))]`, 512 lines, 8 tests: 6 Neutral, 2 Both with a macOS-only body on the path.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `confirmed_termination_is_silent_success_whatever_the_command_status`, `the_library_logs_into_its_own_file_beside_the_clients_session_log`, `a_refused_partial_lost_or_unconfirmed_kill_is_a_failed_kill`, `a_silent_hello_fails_at_the_hello_deadline_without_sending_the_kill`, `kill_needs_daemon_wire_revision_1_and_never_sends_a_request_without_it`, `a_signal_while_waiting_for_confirmation_is_the_signal_status` | LIB-01, COM-01, COM-03, #100 | Neutral (the last one passes through Unix-shared signal handling) | - | same test | - |
| `the_library_beside_the_executable_is_used_whatever_current_cwd_and_search_paths` | LIB-01 | Both: Neutral exact-path rule; Platform macOS-only passed through (sets `DYLD_FALLBACK_LIBRARY_PATH`, which must not substitute) | `library.rs`: `unix::bootstrap`; `library/macos.rs`: `loaded_instead`, `image_of` | `climon2-platform/tests/library.rs::two_loads_of_one_version_share_one_library`, `library_substituted_through_dyld_library_path_...` | whole-product |
| `a_missing_wrong_release_or_faulty_library_fails_before_any_connection` | LIB-02 | Both: Neutral refusal text; Platform macOS-only on the no-bootstrap case | `library/macos.rs`: `loaded_instead` (null symbol), `images` | `climon2-platform/tests/library.rs::library_without_the_bootstrap_is_refused_and_stays_loaded` | whole-product |

### scaffold.rs

`crates/climon2-client/tests/scaffold.rs`, no `cfg`, 32 lines, 1 test, Neutral.

| Test | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `invocations_outside_the_frozen_contract_are_one_line_usage_failures_without_stdout` | ADR 0001 | Neutral | - | same test | - |

## Group 4: `crates/climon2-daemon/tests/lifecycle.rs`

`crates/climon2-daemon/tests/lifecycle.rs`, no `#![cfg]` but it imports `std::os::unix` unconditionally (unsure how the Windows run skips it; I found no `[[test]]` entry), 1763 lines, 16 tests of its own. It also declares `mod revision1;`, which compiles `tests/revision1/*.rs` (8444 lines, 150 tests) into the same test binary. Judged at file level.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `malformed_daemon_invocation_is_own_failure_with_no_stdout`, `repeated_unknown_zero_pid_and_relative_options_are_invalid_invocations`, `an_existing_session_file_fails_publication_and_is_left_in_place`, `issue133_a_daemon_refuses_a_home_another_host_owns`, `issue133_a_forced_daemon_uses_a_home_another_host_owns`, `a_daemon_that_cannot_use_its_starting_annotations_fails_its_startup`, `unsupervised_controlled_panic_ends_the_daemon_without_readiness`, `controlled_panic_is_captured_and_never_ready_ends_at_the_readiness_deadline`, `readiness_wait_evidence_is_in_daemon_log_time`, `fixture_child` (fixture) | #17, #25, #133, #158, #600, ADR 0014 | Neutral (about; the two panic tests also pass through `daemon.rs: unix::spawn`) | - | same test | - |
| `invalid_cwd_missing_command_and_unsafe_sessions_are_startup_failures`, `startup_failure_reports_cleans_up_and_exits_with_the_reported_code`, `startup_confirmation_decides_the_reported_launch_failure`, `an_unconfirmed_launch_fails_at_the_startup_deadline`, `exec_helper_confirms_launch_failure_codes_and_exits_with_them` | #15, #17, #29 | Both: Neutral startup protocol; Platform Unix-shared exec helper and 126/127 | `climon2-daemon/src/pty.rs`: `exec_command`, `launch_code`, `confirm_exec`, `ExecListener`; `process.rs`: `unix::validate_cwd` | same test | whole-product (daemon and its helper) |
| `issue133_a_daemon_records_its_origin` | #133, ADR 0005 | Both: Neutral "the daemon records its origin"; Platform **macOS-only** on macOS, as self-agreement only (daemon and test both call `origin::current`) | `origin/macos.rs`: `here` | `climon2-platform/tests/process.rs::macos_origin_is_the_hardware_uuid` (stronger: it checks against `ioreg`) | whole-product here; the fact is unit-sized |
| `revision1/*` : 150 tests in `annotations` 6, `clipboard` 5, `ending` 19, `interactive` 14, `kept` 4, `limits` 8, `notifications` 4, `passive` 14, `signals` 6, `startup` 7, `status` 12, `succession` 15, `terminal` 13, `termination` 15, `yielding` 8. On macOS 145 run | COM-01 to COM-06, CTL-01/04/05, HDL-01, STA-03/04/05, LIM-01/03, INP-03, TRM-02, DSC-04, #15, #18, #19, #20, #27, #29, #35, #103, #259, #1247, #1253 | Mostly Neutral (wire revision 1 contract of the real daemon). Both, Unix-shared, wherever the command's real PTY, signals or job control decide: `startup::the_daemon_ignores_hup_int_and_pipe_and_its_controller_goes_on`, `startup::long_paths_and_a_maximum_length_session_socket_serve_a_controller`, `startup::runtime_argv_cwd_and_inherited_environment_are_exact_not_display_metadata`, `ending::every_unexpected_departure_hangs_up_then_kills_after_the_real_grace`, `ending::natural_exit_kills_jobs_left_in_the_command_session`, `ending::losing_the_controller_kills_every_job_of_the_command_session_but_not_new_sessions`, `ending::the_final_drain_is_bounded_and_leaves_no_descendants`, `termination::command_final_follows_the_last_output_of_a_command_that_exits`, `terminal::a_resize_burst_is_one_pty_resize_to_the_last_size`, `terminal::saturation_backpressures_the_pty_without_blocking_probes_or_losing_bytes` | `climon2-daemon/src/pty.rs`: `Pty::spawn`, `hang_up`, `end_hangup`, `observe_jobs`, `resize`, `read_output`; `process.rs`: `unix::TerminalSession`; on macOS `process/macos.rs`: `listed_pids` | same test; closer for job kills: `climon2-platform/tests/process.rs` (`issue19_kill_session_*`), `hangup.rs` | whole-product |
| Linux only in `revision1`, not run on macOS: `ending::sigterm_after_the_exit_leaves_an_attached_client_the_last_output`, `ending::hanging_up_types_nothing_into_the_command_terminal` (linux + gnu), `termination::command_final_follows_the_commands_last_output`, `termination::a_kill_during_the_drain_lets_the_commands_last_output_through`, `termination::a_held_synchronized_update_reaches_a_derived_controller_before_command_final` | COM-03, COM-06, #1253 | Linux-only: the docs say the macOS kernel throws away a closed terminal's unread output after 0.6 s | - | - | - |

Notes:
- I did not read the 150 `revision1` tests one by one. I read the module headers, every doc comment in `startup`, `signals`, `terminal`, `termination` and `ending`, and every `target_os` line. The other modules are judged Neutral from their headers (contract layer over the socket). Unsure for single tests in them.
- `climon2-daemon/src/pty.rs` has no `target_os` line. Linux and macOS share all of it. But the macOS kernel treats a closed terminal, zombies and terminal detachment differently (`revision1/mod.rs: reapable` has two bodies for that reason). The macOS run of these tests is the only run of the real daemon's PTY handling on that kernel.

## Group 5

### climon2-monitor-tui/tests/pair.rs

`crates/climon2-monitor-tui/tests/pair.rs`, `#![cfg(unix)]`, 331 lines, 9 tests, all Neutral.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `other_arguments_are_a_usage_error`, `no_arguments_start_the_monitor`, `a_pin_that_is_not_8_digits_fails_before_any_dial`, `an_unreachable_relay_fails_with_125`, `forget_deletes_the_record_and_prints_nothing`, `forgetting_a_relay_nobody_names_fails_with_125`, `cmd_03_edit_disconnect_and_reconnect_change_the_record_silently`, `cmd_03_the_link_commands_fail_with_their_reasons`, `cmd_04_list_prints_the_remembered_relays` | CM6, CM7, CM8, CM10-11, CM16-19, CM21, CM23, CM24, PAIR-04, PAIR-10, STO-04, CMD-01, CMD-03, CMD-04, #501, #793 | Neutral (arguments, records, exit codes). `no_arguments_start_the_monitor` passes through `terminal.rs: unix::require_ttys` | - | same test | - |

### climon2-embed/tests/load.rs

`crates/climon2-embed/tests/load.rs`, `#![cfg(any(macos, linux))]`, 58 lines, 1 test, Both.

| Test | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `a_release_loads_with_its_calls_and_requirements_or_the_loaders_refusal` | LIB-02, #489 | Both: Neutral embed loader wrapper; Platform Unix-shared missing-library refusal; macOS-only passed through on the successful load | `library.rs`: `Loader::load`, `unix::bootstrap`, `unloadable`; `library/macos.rs`: `loaded_instead` | `climon2-platform/tests/library.rs::two_loads_of_one_version_share_one_library`, `missing_library_is_refused_...` | unit-sized |

### climon2-embed/tests/local.rs

`crates/climon2-embed/tests/local.rs`, no `cfg`, 1026 lines, 11 tests, all Neutral.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `a_monitoring_instance_runs_from_create_to_destroy_in_order`, `a_kill_only_instance_submits_its_kill_and_never_opens`, `a_relayed_instance_submits_nothing_first_and_passes_requests_on`, `a_refused_first_request_is_published_with_why_and_stops_the_instance`, `a_refused_create_stops_without_handles_and_destroys_nothing`, `a_failed_run_stops_with_why_and_what_its_report_says_of_its_workers`, `an_instance_is_never_destroyed_unreleased_and_a_failed_destroy_is_reported`, `joining_an_owner_waits_for_its_thread_to_end`, `failed_calls_are_reported_as_their_code_and_message`, `a_startup_carries_the_take_control_key_and_fails_without_its_log_directory`, `an_empty_log_filter_reaches_create_as_an_empty_buffer` | LIB-06, COM-05, DEL-01, STR-02, REC-01, EXT-02, ADR 0011, #117, #118, #489, #503 | Neutral (a fake library; the order of native calls) | - | same test | - |

### climon2-discovery/tests/discovery.rs

`crates/climon2-discovery/tests/discovery.rs`, no `cfg`, 1166 lines, 17 tests. On macOS 16 run: about 12 Neutral, 4 Both with a macOS fact. 1 is Linux-only.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `sessions_are_newest_created_first_with_ascending_session_id_ties`, `a_sessions_directory_that_cannot_be_listed_fails_the_pass`, `metadata_limits_accept_their_bound_and_reject_one_past_it`, `a_silent_daemon_is_uncertain_after_the_two_second_hello_deadline`, `incremental_passes_report_every_entry_once_in_bounded_batches`, `entries_rejected_unread_cost_the_batch_byte_budget_nothing`, `a_pass_continues_through_directory_changes_and_the_next_pass_reaches_what_it_missed`, `a_pass_deadline_reports_incomplete_progress_and_the_next_pass_continues_after_it`, `probes_are_bounded_by_the_scans_concurrency`, `probes_run_concurrently_up_to_the_bound`, `an_unlistable_sessions_directory_makes_the_pass_incomplete`, `a_pass_deadline_bounds_a_pass_that_finds_only_invalid_metadata` | DSC-01, DSC-03, DSC-04, #77 | Neutral | - | same test | - |
| `a_regular_file_at_the_socket_path_is_never_deleted` | DSC-04 | Both: Neutral "never deleted"; Platform fact with **a macOS-only assertion branch** (`cfg!(target_os = "linux")` else): macOS answers `ENOTSOCK`, so the outcome is `Uncertain(Unreachable)`, where Linux gives `Stale(Cleanup::Failed)` | Unix-shared code, macOS kernel: `connection.rs`: `connect`, `nobody_listening` | **only here** | unit-sized (discovery library plus a file) |
| `every_outcome_is_structured_and_no_pass_prints`, `independent_homes_each_discover_their_own_nested_and_controlled_sessions` | DSC-04, DSC-06 | Both: Neutral outcomes; Platform macOS-only "daemon gone / same daemon" on the path | `process/macos.rs`: `is_same_daemon`, `start_time` | `climon2-platform/tests/process.rs::issue26_...` (not `is_same_daemon`) | the second is whole-product (real daemons) |
| `a_session_another_host_created_is_never_proven_gone` | #133, ADR 0014, DSC-04 | Both: Neutral rule; macOS-only passed through (`origin::current`) | `origin/macos.rs`: `here` | `climon2-platform/tests/process.rs::macos_origin_is_the_hardware_uuid` | unit-sized |
| `linux_daemon_identity_alone_proves_a_session_stale` | DSC-04; `#[cfg(target_os = "linux")]`, not run on macOS | Both, Linux-only | `process/linux.rs` | - | - |

Unsure: I did not read every body of the 12 Neutral tests; some may save metadata with a dead identity and so pass through `is_same_daemon` too.

### climon2-relay/tests/home.rs

`crates/climon2-relay/tests/home.rs`, no `cfg`, 942 lines, 8 tests, all Neutral.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `home_04_the_relay_links_eight_monitors_of_a_hub_home_and_refuses_a_ninth`, `home_04_a_redial_supersedes_the_connection_an_on_path_proxy_holds_open`, `home_06_a_cut_a_hold_and_a_forget_reach_every_linked_monitor`, `home_06_a_new_pairing_and_a_stop_reach_every_linked_monitor`, `home_07_one_linked_monitor_reads_as_it_always_did`, `home_07_two_linked_monitors_are_counted_and_the_last_to_end_is_waited_for`, `home_07_eight_linked_monitors_are_counted_down_to_the_last`, `home_11_the_relays_log_tells_its_linked_monitors_apart` | HOME-04, HOME-06, HOME-07, HOME-11, #708, #713 | Neutral (relay admission and dashboard over TCP links). Passes through `link_socket/unix.rs: limit_unsent` with macOS's own `NOTSENT_LOWAT` constant | - | same test | - |

### climon2-relay/tests/records.rs

`crates/climon2-relay/tests/records.rs`, no file `cfg` (one `#[cfg(unix)]` item at line 239), 560 lines, 4 tests: 3 Neutral, 1 Both Unix-shared.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `log_04_unauthenticated_connections_are_counted_not_recorded`, `log_05_the_start_the_daily_record_and_the_stop_are_logged`, `log_07_a_hostile_hub_monitors_name_is_logged_and_shown_inert` | LOG-03, LOG-04, LOG-05, LOG-07, #515 | Neutral | - | same test | - |
| `log_02_the_events_pane_keeps_200_local_lines_and_the_log_stays_utc` | LOG-02; `#[cfg(unix)]` | Both: Neutral pane and log; Platform Unix-shared local time | `presentation.rs`: `unix::utc_offset` | `climon2-platform/tests/presentation.rs::the_offset_from_utc_is_the_subprocess_local_timezones_at_each_instant` | whole-product |

### climon2-relay/tests/relay.rs

`crates/climon2-relay/tests/relay.rs`, no file `cfg`, 1312 lines, 28 tests: about 21 Neutral, about 6 Both Unix-shared, 1 Both with a macOS-only fact.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
|---|---|---|---|---|---|
| `the_relay_listens_shows_the_bound_address_and_stops_from_its_menu`, `the_pair_key_shows_a_pin_and_the_address_to_pair_with`, `an_idle_relay_keeps_running_whatever_else_is_typed`, `the_relay_redraws_when_its_terminal_is_resized`, `the_relay_refuses_to_start_without_a_terminal`, `a_usage_error_is_2_and_touches_no_home`, `a_port_in_use_is_a_start_failure`, `a_relay_with_no_flag_listens_where_the_last_one_did`, `a_relay_says_that_addresses_it_could_not_read_are_left_alone`, `a_relay_listens_on_an_ipv4_and_an_ipv6_address_together`, `the_default_listen_address_is_loopback_7222`, `an_ipv6_literal_is_listened_on`, `bad_configuration_is_a_start_failure`, `a_clean_stop_names_no_log_and_the_log_records_the_run`, `lim_08_relay_limits_are_read_once_at_the_start_and_logged`, `lim_08_invalid_relay_limits_are_a_start_failure`, `sec_05_the_relay_holds_eight_unauthenticated_connections_and_no_more`, `rev_02_a_hub_monitor_sharing_no_link_revision_shows_incompatible`, `rly_04_an_unlinked_relay_shows_its_dashboard_and_boxes`, `pair_03_each_failed_attempt_is_reported_and_the_third_uses_it_up`, `sto_07_a_paired_hub_monitor_is_listed_then_forgotten_once_sure` | RLY-01 to RLY-05, LIM-08, SEC-05, REV-02, PAIR-02, PAIR-03, STO-07, #499, #501, #1279 | Neutral (about) | - | same test | - |
| `sigterm_stops_the_relay_with_143`, `a_hangup_signal_stops_the_relay_with_129`, `closed_terminal_input_stops_the_relay_with_129` | RLY-02 (the docs name RLY-02-W as the Windows form); each `#[cfg(unix)]` | Both: Neutral clean stop; Platform Unix-shared signals and terminal hang-up | `terminal.rs`: `unix::Signals`, `hung_up`, `Bridged` | `climon2-platform/tests/terminal.rs::issue20_signals_coalesce_resize_and_report_exit_signal`, `a_prompt_reads_a_lost_terminal_as_gone` | whole-product |
| `a_terminal_that_stops_reading_holds_the_relay_up_without_ending_it` | #1032; `#[cfg(unix)]` | Both: Neutral "relay carries on"; Platform Unix-shared screen output (found on macOS) | `terminal.rs`: `unix::ScreenOutput::room` | `climon2-platform/tests/terminal.rs::a_screen_output_waits_for_room_on_a_full_non_blocking_terminal` | whole-product |
| `a_second_relay_in_one_home_fails_naming_the_first_and_two_homes_run_two` | RLY-01 | Both: Neutral message; Platform Unix-shared home lock | `home_lock/unix.rs` | `climon2-platform/tests/seam_home_lock.rs` (not in this group) | whole-product |
| `rly_06_a_running_relay_has_no_control_surface_but_its_screen` | RLY-06 | Neutral on macOS. Its "only one socket" assertion is `#[cfg(target_os = "linux")]` (`/proc/<pid>/fd`), so macOS never checks it | - | same test (Linux asserts more) | - |
| `adv_03_the_relay_refuses_to_start_in_a_nested_session` | ADV-03 | Both: Neutral refusal; Platform **macOS-only** "inside a session" | `process/macos.rs`: `controlling_device`, `stable_start` through `enclosing/unix.rs` | `climon2-cli/tests/enclosing.rs` | whole-product |

## Summary

### Counts (tests that run on macOS)

| Group | Tests on macOS | Platform Unix-shared | Platform macOS-only decides | Neutral | Both, Unix-shared half | Both, macOS-only half | Linux-only (not run on macOS) |
|---|---|---|---|---|---|---|---|
| 1 platform tests | 99 | 73 (4 of them "Unix-shared body, macOS kernel" or passed-through only) | 26 | - | - | - | 8 |
| 2 CLI | 70 | - | - | 36 | 18 | 16 | 1 |
| 3 client | 57 | - | - | 23 | 32 | 2 | 1 |
| 4 daemon `lifecycle.rs` own tests | 16 | - | - | 10 | 5 | 1 | 0 |
| 4 daemon `revision1/*` (same binary) | 145 | - | - | most (not counted one by one) | at least 10 | 0 | 5 |
| 5 monitor, embed, discovery, relay | 77 | - | - | 64 | 7 | 6 | 1 |

The Group 1 macOS-only 26 are: `daemon.rs` 4, `library.rs` 3, `notifier.rs` 4, `process.rs` 8, `production_runtime.rs` 1, `runtime.rs` 1, `seam_handover.rs` 4, `terminal.rs` 1. Counts for groups 2 to 5 are approximate where the section says "about".

### macOS-only source → what proves it today

Files from `find crates/climon2-platform/src -name macos.rs`, then every `target_os = "macos"` line in `crates/*/src`.

| macOS-only source | Item | Proved on macOS by (group D unless said) | Inline unit tests in the file |
|---|---|---|---|
| `connection/macos.rs` | `quiet` (`SO_NOSIGPIPE`), `send` | `platform/tests/notifier.rs::issue312_a_send_to_a_closed_peer_fails_with_epipe` (proves `EPIPE`, cannot see the signal). The signal: `climon2-e2e/tests/passive_faults.rs::installed_library_never_raises_sigpipe_in_its_embedder` (other group, whole-product) | none |
| `descriptor_limit/macos.rs` | `kernel_most` | its inline test only. `platform/tests/descriptor_limit.rs` never reaches the bound | 1: `the_most_is_what_sysctl_reports` |
| `library/macos.rs` | `runs_here`, `ARCHITECTURE` | `platform/tests/library.rs::library_the_dynamic_loader_cannot_load_is_classified_by_the_loaders_checks` | none |
| `library/macos.rs` | `loaded_instead` (null symbol), `images`, `named_like` | `platform/tests/library.rs::library_substituted_through_dyld_library_path_is_refused_even_without_a_bootstrap` (macOS-only test), `library_without_the_bootstrap_is_refused_and_stays_loaded`; further: `climon2-client/tests/termination.rs::a_missing_wrong_release_or_faulty_library_fails_before_any_connection` | none |
| `library/macos.rs` | `loaded_instead` (symbol found), `image_of` | Only the "same file" answer: every successful load in `platform/tests/library.rs`, `embed/tests/load.rs`, `client/tests/termination.rs::the_library_beside_the_executable_is_used_...`. The "another file with a bootstrap" answer: not in group D; maybe `climon2-e2e/tests/library.rs` (unsure) | none |
| `link_socket/macos.rs` | `listening` (`TCP_CONNECTION_INFO`) | inline `link_socket/unix.rs::only_a_listener_is_listening`; `platform/tests/seam_handover.rs` (4 tests; `a_value_that_names_something_else_is_refused_and_leaves_it_open` needs the "no") | none in `macos.rs`; 1 in `link_socket/unix.rs` that calls it |
| `notifier/macos.rs` | `Notifier` (pipe), `nonblocking` | `platform/tests/notifier.rs` (3 tests) | none |
| `origin/macos.rs` | `here` (`gethostuuid`), `pid_namespace` | `platform/tests/process.rs::macos_origin_is_the_hardware_uuid` (macOS-only test). Further: `daemon/tests/lifecycle.rs::issue133_a_daemon_records_its_origin`, `discovery.rs::a_session_another_host_created_is_never_proven_gone`. `platform/tests/origin.rs` is Linux-only | none |
| `peer/macos.rs` | `uid` (`getpeereid`) | `platform/tests/runtime.rs::issue18_home_is_created_then_canonicalized_and_socket_is_private_and_authenticated`, `production_runtime.rs::production_runtime_isolates_homes_and_authenticates_real_sockets` | none |
| `process/macos.rs` | `start_time`, `bsd_info`, `started_micros`, `missing_process` | `platform/tests/process.rs::issue26_identity_uses_start_time_and_refuses_zero_or_pid_reuse` | none |
| `process/macos.rs` | `listed_pids` (`proc_listpids`) | `platform/tests/process.rs`: the five `issue19_kill_session_*` tests, `issue19_hangup_escalates_group_after_real_five_seconds`; `hangup.rs` | none |
| `process/macos.rs` | `before_fork` (libnotify) | `platform/tests/daemon.rs::issue19_daemon_spawn_survives_concurrent_libnotify_initialisation` (macOS-only test) | none |
| `process/macos.rs` | `is_same_daemon` | **No unit-sized test.** `cli/tests/list.rs` (5 tests), `discovery/tests/discovery.rs` (2 tests) | none |
| `process/macos.rs` | `controlling_device`, `stable_start` | **No test in `climon2-platform`.** `climon2-cli/tests/enclosing.rs` (other group, runs on every system); in group D: `cli/tests/attach.rs::a_session_cannot_attach_to_itself`, the 10 nested tests of `cli/tests/exec.rs`, `relay/tests/relay.rs::adv_03_...` | none |
| `process/macos.rs` | `linux_identity` (always `None`) | passed through by `cli/tests/list.rs` and `discovery.rs` helpers; nothing asserts it | none |
| `runtime/macos.rs` | `SocketFreshness` (no-op) | **nothing** (the only test of the type is Linux-only) | none |
| `terminal/macos.rs` | `drain_unread` (`tcdrain`) | `platform/tests/terminal.rs::a_program_on_a_terminal_it_found_non_blocking_delivers_its_whole_last_frame` | none |
| `daemon.rs:287` | macOS `close_all_on_exec` | `platform/tests/daemon.rs::issue158_a_daemon_holds_no_leaked_descriptor_of_its_starter` | none for it (`daemon.rs` has 4 inline tests of other things) |
| `descriptor_limit.rs:16,22` | `mod macos`, `use kernel_most` in `raised` | the `.min(kernel_most())` step: nothing against a real limit; inline `the_limit_rises_...` checks `target` with numbers | 3 in `descriptor_limit.rs` |
| `terminal.rs:44,291` | `mod macos`, `use drain_unread` in `Nonblocking::drop` | as `terminal/macos.rs` | 2 in `terminal.rs`, neither on this |
| `link_socket/unix.rs:25` | `NOTSENT_LOWAT = 0x201` | `platform/tests/seam_link_socket.rs::a_stream_with_a_limit_on_unsent_bytes_takes_little_more_than_its_peer_reads` (not in group D; no `cfg`, runs on macOS) | none on it |
| `link_socket/unix.rs:81,84` | `mod macos`, `use listening` | as `link_socket/macos.rs` | 1 |
| `connection.rs:8`, `library.rs:24`, `notifier.rs:7`, `origin.rs:34`, `peer.rs:17,37`, `process.rs:15,27,29`, `runtime.rs:30,33` | `mod` and `use` lines that pick the macOS file | as the file each picks | - |
| `climon2-monitor-tui/src/delete.rs:65` | `DELETE_KEY` = `"Del (fn+⌫)"` | **nothing** asserts the macOS text; grep for `fn+⌫` finds no test, and the crate's own tests build their expectation from the constant | n/a |
| `climon2-install/src/platform.rs:16` → `platform/macos.rs` | `exchange` (`renamex_np`, swap) | not in group D: `crates/climon2-install/tests/install.rs`, `lock.rs` (not read) | none in `macos.rs` |
| `climon2-fixtures`, `climon2-test-term`, `climon2-measure` (`stand_in.rs`, `bin/library.rs`, `bin/library/probe.rs`, `shell.rs`, `ownership.rs`, `sample.rs`, `harness/host/unix.rs`) | test and measuring tools, not shipped | - | - |

No `target_os = "macos"` line exists in the `src/` of `climon2-cli`, `climon2-client`, `climon2-daemon`, `climon2-relay`, `climon2-discovery`, `climon2-embed` or `climon2-core`. Outside `climon2-platform`, the only shipped ones are `climon2-monitor-tui/src/delete.rs:65` and `climon2-install/src/platform.rs:16`.

### Platform facts proved only here (no closer test)

These need a unit test (or must stay on the macOS runner) before the test that holds them can leave it. All are already unit-sized tests in `climon2-platform/tests/`, so the plan can keep them as each macOS file's own unit tests:

1. `daemon.rs:287` macOS `close_all_on_exec`: `daemon.rs::issue158_a_daemon_holds_no_leaked_descriptor_of_its_starter`.
2. `process/macos.rs: before_fork`: `daemon.rs::issue19_daemon_spawn_survives_concurrent_libnotify_initialisation`.
3. `library/macos.rs`: `library.rs` (3 tests named above).
4. `notifier/macos.rs` and `connection/macos.rs`: `notifier.rs` (4 tests).
5. `origin/macos.rs`: `process.rs::macos_origin_is_the_hardware_uuid`.
6. `process/macos.rs: start_time`, `listed_pids`: `process.rs` (7 tests), `hangup.rs`.
7. `peer/macos.rs: uid`: `runtime.rs`, `production_runtime.rs` (1 test each).
8. `terminal/macos.rs: drain_unread`: `terminal.rs::a_program_on_a_terminal_it_found_non_blocking_delivers_its_whole_last_frame`.

Facts with no unit-sized test anywhere, held only by acceptance tests in groups 2 to 5:

9. `process/macos.rs: is_same_daemon`: `cli/tests/list.rs` (5), `discovery/tests/discovery.rs` (2).
10. `process/macos.rs: controlling_device`, `stable_start`: `cli/tests/enclosing.rs` (other group), `attach.rs` (1), `exec.rs` (10), `relay/tests/relay.rs` (1).
11. The macOS answer to connecting to a regular file (`ENOTSOCK` → uncertain, not stale): only the `else` branch of `discovery.rs::a_regular_file_at_the_socket_path_is_never_deleted`.

Facts with no test at all: `runtime/macos.rs: SocketFreshness`; `descriptor_limit.rs` applying `kernel_most` to a real raise; `DELETE_KEY`'s macOS text; `#645` (orphaned job) on macOS.

### Unix-shared code that only the macOS kernel can fail

A `.unix.rs` file "mutated on Linux, unit-tested on macOS" covers these only if their tests stay in the macOS unit run:

- `pty.rs: unix::allocation` (the `flock` around `openpty`): `platform/tests/pty.rs::concurrent_processes_allocate_ptys_without_kernel_races`. On Linux a mutant that drops the lock survives.
- `terminal.rs: unix::Nonblocking::drop` restoring flags: `platform/tests/terminal.rs::a_program_on_a_blocking_terminal_delivers_its_whole_last_frame`. Same.
- `climon2-daemon/src/pty.rs` (outside the platform crate, shared by Linux and macOS): the 145 `revision1` tests and the `exec.rs` tests are its only run on the macOS kernel. Five `revision1` tests are already Linux-only because the macOS kernel discards a closed terminal's unread output.

### Neutral tests with no Linux counterpart

None. Every file in this group also runs on Linux, so each Neutral test is its own Linux counterpart.

### Could not decide

- `climon2-daemon/tests/lifecycle.rs` has no `#![cfg]` but imports `std::os::unix`. I could not see how the Windows run leaves it out.
- The 150 `revision1` tests, the 32 "other" `bridge.rs` tests and the Neutral lists of `exec.rs`, `discovery.rs` and `relay/tests/relay.rs` were judged from names, doc comments and `cfg` lines, not from every body. A single test in them may be Both where I wrote Neutral, or the reverse. None of them names a macOS-only body.
- Whether `climon2-e2e/tests/library.rs` and `passive_faults.rs` run on macOS today, and whether they cover `image_of` naming another file. They are not in this group.
- Whether any `bridge.rs` test would fail if `terminal/macos.rs: drain_unread` were removed.
