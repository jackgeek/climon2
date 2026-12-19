# Sort C: `climon2-platform` tests, the daemon, client-library and saved-file tests, judged from the Windows side

Read-only survey of `origin/main` at `b840585b` (detached `origin/main`).
Nothing was built or run. Test bodies were read in full for some files and by name, doc
comment and seam calls for the rest; "approx." marks what comes from a grep only.

How to read the tables:

- Source paths are relative to `crates/climon2-platform/src/` unless a crate is named.
- "inline" means a `#[cfg(test)]` test inside that source file.
- "only here" means no closer test asserts the fact.
- Size "unit (ConPTY)" means: the seam is called directly and no other climon2 program
  runs, but the test needs the pinned ConPTY host from `climon2-test-term` (a real console
  host). The brief lists "under a real console host" under whole-product; these are seam
  contract suites, which the brief makes unit-sized by definition. I kept them unit-sized
  and flag the console host so the planner can decide.
- Every file in group 1 re-executes its own test binary as a child for some tests. The
  helper `#[test]`s that only play a role in such a child are marked "role".

What Windows runs today (`xtask/src/quality.rs` `WINDOWS_SUITE`, and the same list in
`.github/workflows/check.yml`, job "Windows test / windows-2025", step "Test the platform
seams that build on Windows"): `climon2-platform --lib` plus 24 test files: the 17
`*_windows.rs` files of group 1, and `seam_key_storage`, `pairing_store`,
`seam_link_socket`, `seam_home_lock`, `seam_host_name`, `seam_clock`, `seam_randomness`.
The two lists agree. Then `climon2-daemon --test windows`, `climon2-client --test
library_windows`, and all of `climon2-monitor` (so `saved_windows.rs`).

**Windows does not run** `home.rs`, `logging.rs`, `owner.rs` (no file-level condition, not
in either list), nor `climon2-daemon/tests/lifecycle.rs` (does not build there).
The comment in `crates/climon2-platform/Cargo.toml` ("only the home tests run on Windows
so far") is out of date.

Difference from `docs/for-humans/windows/qualification.md`: none found. The document
treats `command_windows.rs`, `connection_windows.rs`, `private_windows.rs`,
`pty_windows.rs` and `terminal_windows.rs` as the platform's own part, and so do I. It
does not mention the gaps listed in the summary (seams with no Windows test at all).

---

## Group 1: `crates/climon2-platform/tests/*_windows.rs`

### command_windows.rs

`crates/climon2-platform/tests/command_windows.rs`, `#![cfg(windows)]`, 356 lines, 11 tests (1 role): all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `each_path_folder_is_searched_in_order_and_in_each_the_pathext_extensions_in_order`, `the_current_directory_and_relative_path_entries_are_never_searched`, `a_name_with_an_extension_is_tried_as_typed_first_and_one_without_never_is`, `a_folder_is_not_a_command`, `a_command_with_a_folder_is_found_from_the_working_directory_and_not_on_path`, `without_pathext_the_extensions_are_com_exe_bat_and_cmd`, `quoted_path_entries_are_searched_without_their_quotes` | #322 (doc: `WIN-07`) | Platform | `command/windows.rs: search` (private `extensions`, `split`, `folders`, `candidates`) | only here (no inline tests in the file) | unit |
| `a_missing_command_is_not_found_and_a_batch_argument_cmd_cannot_represent_is_refused` | #322 (doc: `WIN-07`) | Platform | `command/windows.rs: launch`, `Refusal`, private `is_batch`, `batch`, `batch_argument` | only here | unit |
| `a_batch_files_arguments_round_trip_with_the_standard_librarys_escaping` | #322 | Platform | `command/windows.rs: launch`, `batch`, `batch_argument`, `batch_unit`, `needs_quotes`; run through `pty/windows.rs: open`, `Opened::start` | only here | unit (ConPTY; runs `cmd.exe` and this binary as a child) |
| `a_program_is_started_by_its_resolved_path_and_sees_its_first_argument_as_typed` | #322 | Platform | `command/windows.rs: launch`, `Launch::application`, `Launch::line`; `pty/windows.rs: Opened::start`, `command_line` | quoting alone: inline `pty/windows.rs: arguments_are_quoted_as_the_c_runtime_parses_them`; "first argument as typed" only here | unit (ConPTY; runs `powershell`) |
| `climon2_echo_arguments` | none | role | none: writes its arguments for the round-trip test | n/a | n/a |

Untested here (approx.): nothing public; `system_folder` (private) only indirectly.

### connection_windows.rs

`crates/climon2-platform/tests/connection_windows.rs`, `#![cfg(windows)]`, 219 lines, 9 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_bound_socket_accepts_a_connection_that_carries_bytes_both_ways` | #316 | Platform | `runtime/windows.rs: bind`, `SocketListener::accept`, `into_stream`; `connection.rs: connect` (shared code over `socket2`) | only here (`runtime_windows.rs: a_session_socket_binds_and_connects_in_the_real_runtime_directory` repeats bind and connect) | unit |
| `a_connection_waits_for_real_readiness_until_the_deadline` | #316, "as #19 on Unix" | Platform | `connection.rs: wait` (shared) over `waiting/windows.rs: wait`, `Watch::stream` (`WSAPoll`) | partly inline: `waiting/windows.rs: a_ready_socket_is_reported_beside_an_idle_slot`, `a_timeout_with_a_fraction_of_a_millisecond_is_waited_out` | unit |
| `one_wait_reports_each_ready_socket_until_the_timeout` | #316, "as #310 on Unix" | Platform | `waiting/windows.rs: wait`, `Watch::new`, `Watch::stream`, `Watch::ready`, `Watch::readable` | partly inline, as above | unit |
| `a_hung_up_peer_is_ready`, `a_listener_is_readable_once_a_connection_is_pending` | #316 | Platform | `waiting/windows.rs: wait`, `Watch::readable`, `Watch::ready` | only here (approx.: no inline test names a hang-up or a pending connection) | unit |
| `a_missing_or_stale_socket_is_refused_and_says_nobody_listens` | #316, quality.md "Facts only CI can show" | Platform | `connection.rs: connect`, `nobody_listening` (shared code; the fact is which Winsock code Windows gives: `WSAECONNREFUSED`, `WSAENETDOWN`) | only here | unit |
| `a_live_socket_file_can_be_deleted_and_then_refuses_new_connections`, `binding_over_a_stale_socket_file_fails_until_it_is_deleted` | #316, same | Platform | `runtime/windows.rs: bind` (`WSAEADDRINUSE`), and Windows's own AF_UNIX file rules | only here | unit |
| `a_send_carries_bytes_and_one_to_a_closed_peer_fails` | #318 | Platform | `connection/windows.rs: send`, `quiet` | only here | unit |

Note: `connect`, `wait` and `nobody_listening` have no platform condition, but each
assertion here is about what Windows sockets do, so the tests stay Platform.
Untested here (approx.): `runtime/windows.rs: SocketListener::set_nonblocking`;
`peer/windows.rs: accept`, `authenticate` (no test names the `peer` seam on Windows).

### cross_account_windows.rs

`crates/climon2-platform/tests/cross_account_windows.rs`, `#![cfg(windows)]`, 209 lines, 1 test: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_second_account_is_denied_the_runtime_directory_logs_and_metadata` | #316, `SEC-07-W`, ADR 0013 | Platform | `private/windows.rs: private_directory`, `create_new_file` (as `create_private_file`); through `runtime.rs: RuntimeDirectory::prepare` + `runtime/windows.rs: bind`, `logging.rs: LogFile::session`, `key_storage.rs: KeyStore::open`/`store` + `key_storage/windows.rs` | only here: `private_windows.rs` reads the descriptor as text, this is the only test where another account is really refused | unit, but needs a second local account (`CLIMON2_SECOND_ACCOUNT`, `CLIMON2_SECOND_ACCOUNT_PASSWORD`), which only the CI job creates; skipped elsewhere, fails on CI without it |

### handoff_windows.rs

`crates/climon2-platform/tests/handoff_windows.rs`, `#![cfg(windows)]`, 227 lines, 6 tests (1 role): all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_waiter_exits_with_the_childs_full_status` | #321 (lifecycle.md "Hand-offs") | Platform | `handoff/windows.rs: replace`, private `exit` | only here (no inline tests) | unit (ConPTY) |
| `a_child_that_cannot_start_is_the_reason_returned` | #321 | Platform | `handoff/windows.rs: replace` | only here | unit (ConPTY) |
| `ctrl_c_and_ctrl_break_reach_the_child_not_the_waiter` | #321 | Platform | `handoff/windows.rs: wait_through_console_events` (through `replace`), private `console_event` | only here | unit (ConPTY) |
| `on_close_the_waiter_exits_with_the_childs_status`, `on_close_the_waiter_gives_up_after_three_seconds` | #321 | Platform | `handoff/windows.rs: console_event` (`CLOSE_WAIT`, `HANGUP` 129), `exit` | only here | unit (ConPTY); the second waits a real three seconds |
| `climon2_handoff_role` | none | role | none | n/a | n/a |

Untested here (approx.): `wait_through_console_events` is never called on its own (the
CLI calls it directly in `climon2-cli/src/windows.rs`).

### handover_windows.rs

`crates/climon2-platform/tests/handover_windows.rs`, `#![cfg(windows)]`, 185 lines, 3 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_new_relay_takes_the_listener_and_the_lock_and_its_status_passes_through` | `REV-08-W`, #551, ADR 0013 decision 5 | Platform | `handover/windows.rs: Handover::new`, `replace`, `take`, `into_parts`, `VARIABLE`; `home_lock/windows.rs: into_file`, `from_handed`; `link_socket/windows.rs: into_socket`, `from_handed` | partly inline: `handover/windows.rs: a_new_relay_inherits_the_handed_handles_and_each_set_standard_one_once`, `a_value_is_the_handles_in_decimal`, `the_environment_is_this_processs_with_the_commands_over_it`. The port staying open, the lock staying held and the 32-bit status passing through are only here | unit (two copies of the test binary; no console host) |
| `a_value_that_names_no_two_handles_is_refused` | #551 | Platform | `handover/windows.rs: Handover::take` (value parsing) | partly inline: `a_value_names_listeners_and_a_lock_that_are_not_zero` | unit |
| `a_value_that_names_something_else_is_refused_and_leaves_it_open` | #551 | Platform | `handover/windows.rs: Handover::take`; `home_lock/windows.rs: check_handed`; `link_socket/windows.rs: check_handed` | inline: `home_lock/windows.rs: only_an_open_of_the_held_lock_file_is_a_handed_lock`; `link_socket/windows.rs: only_a_listening_socket_is_taken_as_a_handed_listener`, `a_handle_that_is_no_socket_is_no_listener`. "Named twice" and "stays open" only here | unit |

Note: the Unix twin `seam_handover.rs` is `#![cfg(unix)]`. The hand-over seam has no
suite shared by all platforms: `handover.rs` (Unix, `pass`) and `handover/windows.rs`
(`replace`) have different interfaces.

### home_lock_windows.rs

`crates/climon2-platform/tests/home_lock_windows.rs`, `#![cfg(windows)]`, 146 lines, 3 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_lock_file_without_the_private_descriptor_is_refused_and_kept` | ADR 0013 (file header: `WLNK-07`) | Platform | `home_lock/windows.rs` (open path), `private/windows.rs: has_private_descriptor` | only here | unit |
| `a_folder_where_the_lock_file_belongs_is_an_error` | `WLNK-07` header | Platform | `home_lock/windows.rs` (open path) | only here | unit |
| `wlnk07_only_the_holder_has_the_lock_until_it_is_terminated` | `WLNK-07` (Contract) | Platform | `home_lock.rs: take`, `Held::note`; `home_lock/windows.rs` (share-mode lock, handle not inherited, freed on `TerminateProcess`) | partly inline: `home_lock/windows.rs: only_a_sharing_violation_means_another_holder`. A child not holding it, and release on termination, only here | unit (three copies of the test binary) |

Untested here (approx.): `home_lock.rs: shared`, `Shared`, `open`, `Opened::take`,
`Held::names`, `Held::remove` are covered only by the inline tests of `home_lock.rs`
(which run on Windows through `--lib`).

### home_windows.rs

`crates/climon2-platform/tests/home_windows.rs`, `#![cfg(windows)]`, 107 lines, 2 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `issue313_the_profile_names_the_climon2_home_on_windows` | #313 | Platform | `home.rs: named` + `home/windows.rs: USER_HOME` (`USERPROFILE`) | only here. The "must be absolute" rule is `climon2-core`'s `HomeLayout::resolve` (shared) | unit (child of the test binary) |
| `issue313_local_application_data_names_the_default_executable_home_on_windows` | #313 | Platform | `home.rs: default_executable_home` + `home/windows.rs: EXECUTABLE_HOME_BASE`, `EXECUTABLE_HOME` | only here | unit (child) |

Untested here (approx.): `home.rs: canonical`, `executable_layout`. Their tests are the
unconditioned ones in `home.rs`, which Windows does not run.

### key_storage_windows.rs

`crates/climon2-platform/tests/key_storage_windows.rs`, `#![cfg(windows)]`, 399 lines, 16 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `wlnk01_a_links_folder_with_the_inherited_descriptor_is_refused_and_left_alone`, `wlnk01_a_links_folder_with_an_extra_entry_is_refused_and_left_alone`, `wlnk01_a_links_junction_is_refused_and_its_target_left_alone` | `WLNK-01`, ADR 0013 | Platform | `key_storage.rs: KeyStore::open` → `private/windows.rs: private_directory` | `private_windows.rs: a_folder_with_the_inherited_descriptor_is_refused_and_left_unrepaired`, `a_folder_with_an_extra_ace_is_refused_and_left_unrepaired`, `a_junction_or_directory_link_standing_in_for_a_folder_is_refused` assert the same facts at the private seam | unit |
| `wlnk01_a_links_folder_administrators_own_is_refused_and_left_alone` | `WLNK-01` | Platform | `private/windows.rs: private_directory` (owner check) | only here | unit (changes an owner with `icacls`; unsure whether that needs elevation) |
| `wlnk02_a_key_file_that_is_a_reparse_point_is_damaged`, `wlnk02_a_folder_where_a_key_file_belongs_is_damaged`, `wlnk02_an_empty_key_file_is_damaged` | `WLNK-02` | Platform | `key_storage/windows.rs` (open and checks), `key_storage.rs: KeyStore::load` | inline `key_storage/windows.rs: a_folder_or_a_reparse_point_is_not_a_key_file`; shared suite `seam_key_storage.rs: a_link_where_a_key_file_belongs_is_damaged`, `a_folder_where_a_key_file_belongs_is_damaged`, `an_empty_file_is_damaged`. The junction case is only here | unit |
| `wlnk02_a_key_file_someone_else_owns_or_can_reach_is_damaged`, `wlnk02_a_key_file_made_by_hand_in_links_is_damaged` | `WLNK-02` | Platform | `key_storage/windows.rs`; `private/windows.rs: has_private_descriptor` | shared suite `seam_key_storage.rs: a_file_others_can_reach_is_damaged`; another owner and the inherited entry only here | unit |
| `wlnk02_a_replace_while_climon2_reads_the_file_succeeds` | `WLNK-02`, ADR 0013 decision 4 | Platform | `key_storage/windows.rs` (rename on the writing handle), `private/windows.rs: create_renamable_file` | partly inline: `key_storage/windows.rs: the_new_file_is_renamed_on_the_handle_that_wrote_it` | unit |
| `wlnk02_a_replace_while_another_program_holds_the_file_fails_after_its_retry`, `wlnk02_a_replace_a_holder_refuses_is_given_up_after_a_second_on_the_retrys_clock`, `wlnk02_a_replace_goes_through_once_the_holder_lets_go_within_the_retry` | `WLNK-02`, ADR 0013 decision 4, #798 | Platform | `key_storage/retry.rs: replace_written`, `retry`, `held`; `key_storage/hook.rs`; `key_storage/windows.rs` | the retry rule itself: inline `key_storage/retry.rs: a_replace_waits_a_second_for_a_holder_and_for_nothing_else`, `a_retry_on_a_clock_stood_still_keeps_the_second` (on a fake clock; `retry.rs` is `cfg(any(windows, test))`, so these run on Linux too). That a real Windows holder gives one of the retried codes is only here | unit |
| `wlnk02_a_read_while_another_program_holds_the_file_is_unreadable_after_its_retry`, `wlnk02_a_read_a_holder_refuses_is_given_up_after_a_second_on_the_retrys_clock`, `wlnk02_a_read_succeeds_once_the_holder_lets_go_within_the_retry` | `WLNK-02`, #778 items 1 and 2, ADR 0013 decision 3 | Platform | `key_storage/retry.rs: read`, `retry`, `held`; `key_storage/windows.rs` | inline `key_storage/retry.rs: a_read_refused_for_less_than_a_second_succeeds`, `a_read_refused_for_longer_than_a_second_fails_with_its_own_error` (fake clock, run on Linux too). A real lock violation being "unreadable, never damage" only here | unit |

Note: `key_storage/retry.rs` is the one Windows-only body whose unit tests already run
on every platform.

### link_socket_windows.rs

`crates/climon2-platform/tests/link_socket_windows.rs`, `#![cfg(windows)]`, 78 lines, 2 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `wlnk03_no_other_socket_binds_a_listening_relays_address` | `WLNK-03` (Contract), ADR 0013, #545 | Platform | `link_socket/windows.rs` (exclusive address use, via `link_socket.rs: listen`) | partly inline: `link_socket/windows.rs: a_listener_holds_its_port_exclusively`, `a_refused_option_is_the_sockets_error`. A second socket refused under each option, while dials still arrive, only here | unit (loopback) |
| `wlnk03_a_port_another_socket_holds_is_a_start_failure` | `WLNK-03` | Platform | `link_socket/windows.rs`, `link_socket.rs: listen` | shared suite `seam_link_socket.rs: two_listeners_cannot_share_an_address` (two climon2 listeners; here the holder is a plain socket) | unit |

### native_path_windows.rs

`crates/climon2-platform/tests/native_path_windows.rs`, `#![cfg(windows)]`, 83 lines, 4 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_path_crosses_as_utf16le_code_units_with_unpaired_surrogates_kept`, `drive_letter_unc_and_verbatim_paths_are_accepted`, `relative_paths_nul_odd_lengths_and_other_encodings_are_refused`, `a_path_holds_at_most_32767_code_units` | #318, native revision 1 `cm1_path` | Platform | `native_path/windows.rs: ENCODING`, `encode`, `decode`; through `native_path.rs: NativePath::new`, `NativePath::native`, `parse` (shared; the "other encodings" check is in `parse`) | only here (no inline tests) | unit (pure functions, no system call) |

Untested here (approx.): `RULE` (the message text).

### notifier_windows.rs

`crates/climon2-platform/tests/notifier_windows.rs`, `#![cfg(windows)]`, 115 lines, 6 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_notification_descriptor_is_a_manual_reset_event_in_the_int32_output`, `the_notification_event_is_not_inherited` | #318, ADR 0008 | Platform | `notifier/windows.rs: Notifier::new`, `descriptor`, `set` | only here (no inline tests) | unit |
| `a_wait_on_the_notification_descriptor_ends_when_it_is_raised_or_at_the_timeout`, `a_wait_on_what_is_not_a_notification_descriptor_fails` | #318 | Platform | `notifier/windows.rs: wait_raised`; `waiting/windows.rs: Watch::event`, `wait` | the event wait: inline `waiting/windows.rs: a_clear_event_waits_out_the_timeout`, `an_event_signalled_later_ends_the_wait`, `a_wait_on_no_event_fails_with_the_windows_error`; `wait_raised` itself only here | unit |
| `a_waker_wakes_a_socket_wait_from_a_raise_until_cleared`, `a_waker_never_blocks` | #318 | Platform | `notifier/windows.rs: Notifier::waker`, `Waker::raise`, `clear`, `watch` | only here | unit |

Untested here (approx.): `watch_raised` (the client calls it in
`climon2-client/src/attachment.rs`), `Notifier::watch` is called once, `DESCRIPTORS`.

### presentation_windows.rs

`crates/climon2-platform/tests/presentation_windows.rs`, `#![cfg(windows)]`, 43 lines, 2 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_creation_time_is_shown_in_the_systems_local_time` | #316 | Platform | `presentation/windows.rs: local_datetime` | only here (inline `an_instant_the_system_cannot_convert_has_no_offset` covers `utc_offset` only) | unit (runs `powershell` for .NET's answer) |
| `redirected_output_is_80_columns_wide` | #316 | Platform | `presentation/windows.rs: columns` (no console) | the console case: inline `the_width_is_the_visible_windows_inclusive_column_span`; the fallback only here | unit |

### private_windows.rs

`crates/climon2-platform/tests/private_windows.rs`, `#![cfg(windows)]`, 283 lines, 13 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_dangling_file_link_at_the_final_name_is_refused_and_nothing_appears_at_its_target`, `an_existing_file_is_refused_and_kept`, `a_name_holding_a_nul_is_refused_and_nothing_is_created_at_its_prefix`, `a_created_file_carries_exactly_the_private_descriptor` | #339, ADR 0003 "Private files and folders" | Platform | `private/windows.rs: create_new_file` (also exported as `create_private_file`) | only here (no inline tests in the file) | unit (reads descriptors with `powershell` `Get-Acl`) |
| `a_created_file_can_be_held_without_delete_sharing` | ADR 0013 decision 4, #1277 | Platform | `private/windows.rs: create_new_file` (no delete access) | only here | unit |
| `a_prepared_folder_carries_exactly_the_private_descriptor_and_preparing_again_keeps_it`, `a_folder_whose_parent_is_missing_is_not_prepared`, `a_folder_with_the_inherited_descriptor_is_refused_and_left_unrepaired`, `a_folder_with_an_extra_ace_is_refused_and_left_unrepaired`, `a_file_standing_in_for_a_folder_is_refused`, `a_junction_or_directory_link_standing_in_for_a_folder_is_refused` | #339 | Platform | `private/windows.rs: private_directory` | only here (`key_storage_windows.rs` `wlnk01_*` and `runtime_windows.rs` repeat three of them through other seams) | unit (the directory-link case needs the symlink privilege or developer mode; unsure how it behaves without) |
| `a_general_log_is_a_private_file_in_private_folders` | #339 | Platform | `logging.rs: LogFile::general` over `private/windows.rs` | only here on Windows (`logging.rs` tests do not run there) | unit |
| `a_junction_or_directory_link_standing_in_for_logs_is_refused_and_pruning_leaves_its_target_alone` | #339 | Platform | `logging.rs: LogFile::general`, `prune` over `private/windows.rs: private_directory` | only here | unit |

Untested here (approx.): `open_plain_file` (no Windows test anywhere in these files:
its users are `owner.rs` and `logging/writer.rs`, whose tests Windows does not run),
`create_renamable_file` and `has_private_descriptor` (reached only through the key store
and the home lock).

### process_windows.rs

`crates/climon2-platform/tests/process_windows.rs`, `#![cfg(windows)]`, 384 lines, 9 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_live_process_has_its_creation_time_as_epoch_microseconds` | #316 (lifecycle.md "Identity and liveness") | Platform | `process/windows.rs: start_time` | only here (no inline tests) | unit |
| `a_daemon_is_the_same_only_with_its_pid_and_its_creation_time`, `a_gone_process_is_not_the_same_daemon`, `an_exited_process_whose_handle_is_held_is_not_the_same_daemon`, `a_process_the_caller_may_not_open_is_never_taken_for_a_gone_one` | #316 | Platform | `process/windows.rs: is_same_daemon`, `is_same_process`, `start_time` | only here | unit (the last one drops `SeDebugPrivilege` on its thread and starts a process with an empty DACL) |
| `running_out_of_sockets_or_handles_is_out_of_descriptors` | #318 | Platform | `process/windows.rs: out_of_descriptors` | only here | unit (pure) |
| `the_descriptor_limit_is_the_per_process_handle_table` | #327 | Platform | `process/windows.rs: descriptor_limit` | only here | unit (pure) |
| `the_origin_is_this_machines_machine_guid` | #133, ADR 0005 | Platform | `origin/windows.rs: here`, `pid_namespace` (via `origin.rs: current`) | only here | unit (runs `reg query`) |
| `exit_immediately_ends_the_process_with_its_status` | #327 | Platform | `process/windows.rs: exit_immediately` | only here | unit (child of the test binary) |

Untested here (approx.): `process/windows.rs: exit`, `linux_identity` (always `None`);
`descriptor_limit/windows.rs: raise` (a no-op).

### pty_windows.rs

`crates/climon2-platform/tests/pty_windows.rs`, `#![cfg(windows)]`, 415 lines, 12 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `output_ends_with_a_broken_pipe_and_the_leader_reports_its_full_status` | #317 | Platform | `pty/windows.rs: Hosted::read`, `output_ended`, `Hosted::try_wait`, `Hosted::pid` | `output_ended` alone: inline `only_a_broken_pipe_ends_the_output`; the rest only here | unit (ConPTY) |
| `the_leaders_end_is_known_while_a_background_process_keeps_the_console` | #317 | Platform | `pty/windows.rs: Hosted::try_wait` (leader handle) | only here | unit (ConPTY) |
| `the_session_variables_are_set_before_the_command_starts` | #317 | Platform | `pty/windows.rs: Opened::start` (environment block) | only here | unit (ConPTY) |
| `input_and_a_resize_reach_the_command` | #317 | Platform | `pty/windows.rs: Hosted::write`, `resize`, `finish` | only here; **the only test of `Hosted::finish`** | unit (ConPTY) |
| `ctrl_c_interrupts_the_command_though_this_process_ignored_it` | #317 | Platform | `pty/windows.rs: Opened::start` (clears the inherited ignore flag) | only here | unit (ConPTY; changes this process's Ctrl+C handling) |
| `hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status` | #317 | Platform | `pty/windows.rs: Hosted::close`, `end`, `try_wait`, `write` after close | only here | unit (ConPTY) |
| `the_session_job_allows_breakaway_and_kills_what_is_left_on_close` | #317 (doc: nested sessions, `WIN-03` context) | Platform | `pty/windows.rs: Opened::start` (session job object: breakaway allowed, kill on close) | only here | unit (ConPTY, a job object, `powershell`) |
| `the_bundled_conpty_loads_only_beside_open_console` | #317 (doc: `WIN-06` is the CLI's test) | Platform | `pty/windows.rs: ConPty::load` | only here | unit (the pinned ConPTY files) |
| `a_command_that_cannot_start_fails_to_start` | #317 | Platform | `pty/windows.rs: Opened::start` (error 267) | only here | unit (ConPTY) |
| `the_start_up_negotiation_never_reaches_the_output` | #325, `WIN-08` | Platform | `pty/windows.rs: pump_output`, `StartUp::filter` | inline `the_start_up_negotiation_is_dropped_and_the_output_after_it_kept` (the filter on bytes); against the real ConPTY only here | unit (ConPTY) |
| `the_answer_to_a_commands_device_attributes_request_reaches_it` | #328 | Platform | `pty/windows.rs` input thread (answers the pseudoconsole's own device attributes request first) | only here | unit (ConPTY, `powershell`) |
| `after_a_hang_up_a_program_writing_on_the_close_ends_with_its_own_status` | #328 | Platform | `pty/windows.rs: Hosted::close`, output thread discarding, `wait_readable`, `end` | only here | unit (ConPTY; sleeps one real second) |

Untested here (approx.): `Hosted::send_break` and `break_console` (their only tests are
`climon2-daemon/tests/windows.rs`, through the daemon binary), and the type `Opened` by
name.

### runtime_windows.rs

`crates/climon2-platform/tests/runtime_windows.rs`, `#![cfg(windows)]`, 393 lines, 10 tests: all Platform (one carries a small Neutral part).

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_runtime_directory_is_the_home_hash_in_c2_under_local_app_data_and_private`, `a_relative_local_app_data_is_refused` | #316, ADR 0003 "Runtime directory" | Platform | `runtime/windows.rs: runtime_root`; `runtime.rs: RuntimeDirectory::prepare`, `canonical_home`; `private/windows.rs: private_directory` | only here (no inline tests) | unit (child of the test binary) |
| `an_unsafe_runtime_directory_is_refused_and_left_unrepaired` | #316 | Platform | `runtime.rs: RuntimeDirectory::prepare` → `private/windows.rs: private_directory` | `private_windows.rs: a_folder_with_the_inherited_descriptor_is_refused_and_left_unrepaired` asserts the descriptor fact; the runtime error wording only here | unit (child) |
| `a_socket_path_over_107_bytes_is_refused_and_fails_with_125` | #316, #422 | Platform (the `125` is Neutral) | `climon2-core/src/layout/windows.rs: SOCKET_PATH_MAX` (107); `runtime.rs: RuntimeDirectory::socket_path`; `runtime/windows.rs: runtime_root`, `bind`. `Failure::from(error).code == 125` is `climon2-core`'s mapping | only here for Windows's 107 | unit (child) |
| `bind_admits_a_107_byte_path_and_refuses_108_bytes` | #316 | Platform | `runtime.rs: within_budget`; `runtime/windows.rs: bind` | only here | unit |
| `a_session_socket_binds_and_connects_in_the_real_runtime_directory` | #316, quality.md "Facts only CI can show" | Platform | `runtime.rs: RuntimeDirectory::prepare`; `runtime/windows.rs: bind`, `SocketListener::accept`; `connection.rs: connect` | only here on the real profile folder | unit (uses the real `%LOCALAPPDATA%`) |
| `a_stale_socket_or_a_missing_path_may_be_removed_as_a_socket`, `anything_but_a_socket_file_is_refused_as_a_stale_socket` | #316, ADR 0003 "Stale sockets" | Platform | `runtime/windows.rs: validate_stale_socket`, private `open_itself`, `require_socket` | only here | unit |
| `a_chosen_folder_is_created_private_and_used_again`, `an_unsafe_chosen_folder_is_refused_and_left_as_it_is` | #134 | Platform | `runtime.rs: RuntimeDirectory::configured`, private `chosen` (shared) → `private/windows.rs: private_directory` | only here on Windows; Unix twin `chosen_runtime.rs` | unit |

Untested here (approx.): `runtime/windows.rs: SocketFreshness` (a no-op),
`SocketListener::set_nonblocking`.

### terminal_windows.rs

`crates/climon2-platform/tests/terminal_windows.rs`, `#![cfg(windows)]`, 553 lines, 11 tests (1 role): all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `raw_mode_sets_the_agreed_modes_and_utf8_and_restores_them` | #321 (lifecycle.md "Client console") | Platform | `terminal/windows.rs: RawModeGuard::new` and its drop, `input` | the flag arithmetic: inline `raw_modes_change_only_the_agreed_flags`; the code pages, "already owned" and the restore on a real console only here | unit (ConPTY) |
| `a_panic_in_raw_mode_restores_the_console` | #321 | Platform | `terminal/windows.rs: install_panic_hook`, `RawModeGuard` | only here | unit (ConPTY) |
| `only_key_down_characters_arrive_as_utf8` | #321 (doc: `WIN-04` is the CLI's) | Platform | `terminal/windows.rs: Bridged::new`, `watch_input`, its `Read` | the translation: inline `only_key_down_characters_are_typed_once_per_repeat`, `a_surrogate_pair_split_across_reads_is_one_character`, `the_key_up_record_that_accompanies_ctrl_break_types_nothing`; real console records only here | unit (ConPTY) |
| `a_resize_is_seen_with_the_new_window_size` | #321 | Platform | `terminal/windows.rs: Signals::client`, `take_resize`, `Bridged::size`, `size` | inline `a_window_size_record_is_a_resize`, `an_extent_counts_both_ends`, `a_resize_is_taken_once`; end to end only here | unit (ConPTY) |
| `queued_output_is_written_whole_before_the_bridge_ends` | #321 | Platform | `terminal/windows.rs: Bridged` output side, `watch_output`, its `Write` and drop | only here | unit (ConPTY) |
| `a_terminal_needs_console_input_and_output` | #321 (doc: `WIN-05` is the CLI's) | Platform | `terminal/windows.rs: require_ttys`, `input` | only here | unit (ConPTY, children with redirected handles) |
| `ctrl_break_is_a_break_and_ctrl_c_is_an_interrupt` | #326 (doc: `WIN-09` is the CLI's) | Platform | `terminal/windows.rs: Signals::client`, `take_break`, `termination_signal` | inline `a_break_is_taken_once`, `console_events_stand_for_unix_signals`; real events only here | unit (ConPTY) |
| `a_closed_console_is_a_hang_up_the_program_outlives` | #321 | Platform | `terminal/windows.rs: Signals::client`, `termination_signal` (129), the handler routine | partly inline: `console_events_stand_for_unix_signals`; outliving the close only here | unit (ConPTY) |
| `a_prompt_discards_type_ahead_takes_keys_singly_and_ends_restored_on_ctrl_break` | #139, #326 | Platform | `terminal/windows.rs: Prompt::new`, `show`, `read_input`, its drop | partly inline: `a_prompt_ends_with_129_on_a_close_and_0xc000013a_on_ctrl_break`; the type-ahead discard and the restore only here | unit (ConPTY; sleeps real time) |
| `a_hang_up_opening_a_prompt_answers_gone` | #139 | Platform | `terminal.rs: ask` (shared) + `terminal/windows.rs: hung_up` | inline `terminal/windows.rs: only_a_broken_pipe_or_invalid_handle_is_a_hang_up`, `a_prompt_reads_a_hang_up_as_gone_and_returns_other_failures`: **fully repeated inline**. Unix twin `terminal.rs: a_hang_up_anywhere_in_a_prompt_answers_gone` | unit (pure; no console needed) |
| `climon2_console_role` | none | role | none | n/a | n/a |

Untested here (approx.): `screen_output`, `ScreenOutput`, `Signals::daemon`,
`LONE_ESCAPE`, `Prompt::answer` by name; `end_on_interrupt` has inline tests only.

### Windows seams with no test file in group 1

These Windows bodies have no test in `crates/climon2-platform/tests/` that Windows runs
(approx., from a grep of each seam's name):

| Source | Public items | What tests it on Windows today |
| --- | --- | --- |
| `daemon/windows.rs` (279 lines) | `spawn`, `PendingDaemon::id`, `wait_ready`, `stop`, `from_inherited` | no inline test, no platform test; only the CLI's Windows end-to-end tests (`exec_windows.rs` and others) |
| `logging/windows.rs` | `LogFile::capture_stderr`, `StderrCapture` | its test is `logging.rs: daemon_stderr_and_panics_are_captured`, which Windows does not run |
| `enclosing/windows.rs` | via `enclosing.rs: current`, `within`, `terminal` | inline tests only (3) |
| `library/windows.rs` | via `library.rs: Loader::load` | inline tests (3) and `climon2-client/tests/library_windows.rs` |
| `patience/windows.rs` | via `patience.rs: Patience::attempt` | inline tests (2) and `climon2-monitor/tests/saved_windows.rs` |
| `waiting/windows.rs` | `Watch`, `wait` | inline tests (12), `connection_windows.rs`, `notifier_windows.rs` |
| `peer/windows.rs` | `accept`, `authenticate` | none by name |
| `descriptor_limit/windows.rs` | `raise` (no-op) | none |
| `host_name/windows.rs` | `get` | `seam_host_name.rs` |

---

## Group 2: files in `crates/climon2-platform/tests/` with no file-level condition

### home.rs

`crates/climon2-platform/tests/home.rs`, no `#![cfg]`, 167 lines, 5 tests: mixed: 3 Platform (Unix-only by inner `cfg`), 2 Neutral. **Windows does not run this file.**

Inner conditions: `#[cfg(unix)]` on `issue155_the_environment_names_the_climon2_home`,
`issue313_the_environment_names_the_default_executable_home` and
`issue155_the_canonical_climon2_home_is_created_and_resolved`. Not a contract suite: the
Windows contract is the separate `home_windows.rs`.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `issue155_the_environment_names_the_climon2_home`, `issue313_the_environment_names_the_default_executable_home` | #155, #313 | Platform (Unix body; absent on Windows) | `home.rs: named`, `default_executable_home` + inline `mod native` (`HOME`, `.local/share/climon2`) | Windows twin: `home_windows.rs` | unit |
| `issue155_the_canonical_climon2_home_is_created_and_resolved` | #155 | Platform (Unix-only test: needs a symlink) | `home.rs: canonical` → `runtime.rs: canonical_home` (shared code) | on Windows: none (`runtime_windows.rs` only calls `canonical_home` as a helper) | unit |
| `issue155_an_executable_finds_its_layout_from_its_own_path`, `issue155_an_executable_outside_a_version_folder_has_no_layout` | #155 | Neutral (unsure: `canonicalize` gives verbatim paths on Windows, never tried there) | `home.rs: executable_layout` (no condition) + `climon2-core`'s `ExecutableLayout::from_binary_path` | Linux counterpart: itself, on Linux | unit |

### logging.rs

`crates/climon2-platform/tests/logging.rs`, no `#![cfg]`, 463 lines, 15 tests: mixed. **Windows does not run this file** (it has `cfg(windows)` arms, so it was written to build there; not verified).

Inner conditions:
- `assert_mode`: `#[cfg(unix)]` checks the mode bits; `#[cfg(windows)]` checks nothing.
- `TICK`: 1 ns on Unix, 100 ns on Windows.
- `general_logs_are_named_and_headed_by_their_roles`: `cfg!(target_os = "linux")` decides whether the header must hold ` boot=` and ` pid_namespace=`.
- `#[cfg(target_os = "linux")]` on `a_log_from_another_pid_namespace_is_kept_until_the_machine_restarts`.
- `#[cfg(unix)]` on `a_process_keeps_the_logs_it_wrote_before_exec_until_it_ends`, `dangling_metadata_entry_is_not_absence_of_metadata`, `logging_refuses_symlinked_directories_and_files`.

Not a contract suite: the assertions differ by platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `client_log_name_is_the_utc_second_and_pid`, `library_log_name_is_the_utc_second_and_pid`, `each_monitor_library_instance_logs_apart_by_its_generation`, `session_role_log_is_never_reopened` | #25, #100, #116 | Neutral (file creation passes through `private`) | `logging.rs: client_log_name`, `library_log_name`, `library_log`, `LogFile::session` | Linux counterpart: itself, on Linux | unit |
| `diagnostic_roles_have_private_files_and_required_headers`, `general_logs_are_named_and_headed_by_their_roles` | #25, #74, #482 | Both: names and headers Neutral; file modes (`cfg(unix)`) and the Linux-only header fields Platform | `logging.rs: LogFile::session`/`general`/`monitor`; `private.rs` Unix body; `process/linux.rs` identity for ` boot=`/` pid_namespace=` | Linux counterpart: itself. On Windows the private half is `private_windows.rs: a_general_log_is_a_private_file_in_private_folders` | unit |
| `pruning_retains_live_recent_and_unknown_artifacts`, `general_logs_are_pruned_only_after_exactly_seven_days`, `a_running_process_keeps_its_logs_however_long_they_are_quiet`, `a_log_is_kept_for_its_pid_alone_and_pruned_by_age_without_one` | #25, #74, #482 | Both: the retention rule Neutral; "is that pid still the same process" Platform | `logging.rs: prune`, `logging/writer.rs`; liveness through `process.rs: start_time`/`is_same_process` (per-platform body) | Linux counterpart: itself. On Windows: none for pruning by liveness | unit |
| `a_log_from_another_pid_namespace_is_kept_until_the_machine_restarts` | #482 | Platform (Linux-only) | `process/linux.rs`, `origin/linux.rs` | n/a on Windows | unit |
| `a_process_keeps_the_logs_it_wrote_before_exec_until_it_ends`, `dangling_metadata_entry_is_not_absence_of_metadata`, `logging_refuses_symlinked_directories_and_files` | #482, #25, #26 | Platform (Unix-only tests) | `logging.rs: prune`, `private.rs` Unix body (no-follow) | Windows twin for the link case: `private_windows.rs: a_junction_or_directory_link_standing_in_for_logs_is_refused_and_pruning_leaves_its_target_alone` | unit |
| `daemon_stderr_and_panics_are_captured` | #25 | Platform | `logging/unix.rs` on Unix; `logging/windows.rs: capture_stderr`, `StderrCapture` on Windows | **on Windows: no test runs** | unit |

### owner.rs

`crates/climon2-platform/tests/owner.rs`, no `#![cfg]`, 324 lines, 12 tests: mostly Neutral. **Windows does not run this file.**

Inner conditions: `#[cfg(unix)]` block in
`issue133_the_first_check_claims_the_home_and_its_host_passes` (mode `0o600`);
`#[cfg(unix)]`/`#[cfg(windows)]` pairs choosing `symlink` or `symlink_file` in
`issue133_a_linked_owner_record_is_refused` and
`issue133_release_removes_the_record_so_the_next_check_claims_afresh`. Close to a
contract suite ("origins are injected, so each case runs on every platform"), but one
assertion is Unix-only and Windows never runs it.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `issue133_another_machine_or_pid_namespace_is_refused`, `issue133_an_unreadable_origin_claims_nothing_and_cannot_pass_an_owner`, `issue133_a_concurrent_first_claim_has_one_owner`, `issue133_a_bad_owner_record_is_refused_and_left_alone`, `issue133_a_home_that_cannot_be_claimed_is_used_unclaimed`, `issue133_read_names_the_owner_without_claiming`, `issue133_a_claim_without_links_creates_the_record_in_place`, `issue133_a_leftover_temporary_record_does_not_block_a_claim` | #133, ADR 0014 | Neutral | `owner.rs` (no condition): `check_as`, `check_linking`, `read`, `release`; files pass through `private` | Linux counterpart: itself, on Linux | unit |
| `issue133_the_first_check_claims_the_home_and_its_host_passes` | #133 | Both: the claim Neutral; mode `0o600` Platform (Unix, `cfg(unix)`) | `owner.rs: check_as`; `private.rs` Unix `create_private_file` | Linux counterpart: itself | unit |
| `issue133_a_linked_owner_record_is_refused`, `issue133_release_removes_the_record_so_the_next_check_claims_afresh` | #133 | Both: the rule Neutral; "a link is never followed" Platform | `owner.rs: check_as`, `release`; `private.rs`/`private/windows.rs: open_plain_file` | Linux counterpart: itself. **On Windows `open_plain_file` has no test** | unit (Windows arm needs the symlink privilege) |
| `issue133_check_claims_a_home_for_this_host` | #133 | Both: the claim Neutral; reading this host's origin Platform | `owner.rs: check`; `origin.rs: current` and the platform body | Linux counterpart: itself. Windows origin: `process_windows.rs: the_origin_is_this_machines_machine_guid` | unit |

### pairing_store.rs

`crates/climon2-platform/tests/pairing_store.rs`, no `#![cfg]`, 332 lines, 6 tests: all Platform by the contract-suite rule, each with a Neutral half. Windows runs it.

Inner conditions: none in the file. The per-platform set-up is in
`tests/support/key_files.rs` (`cfg(unix)`/`cfg(windows)`) and `tests/support/unreadable.rs`.
**True contract suite**: one set of assertions for every platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `sto01_links_holds_the_three_files_as_plain_owner_only_files`, `sto01_the_next_process_reads_what_was_stored`, `sto01_a_killed_writers_temporary_file_is_never_a_record` | `STO-01` (Contract, Fault) | Both: record fields and rules Neutral; plain owner-only files and what a leftover file reads as Platform | Neutral: `climon2-core/src/pairing.rs`. Platform on Windows: `key_storage.rs: KeyStore::open`/`store`/`load` over `key_storage/windows.rs`, `private/windows.rs` | Neutral half: `climon2-core/tests/pairing.rs: sto01_*` (runs on Linux). Platform half: `seam_key_storage.rs`, `key_storage_windows.rs` | unit |
| `sto02_each_damaged_store_file_is_an_error`, `sto02_each_unreadable_store_file_is_an_error_that_is_not_damage`, `sto02_a_removed_identity_is_made_again_only_at_a_relays_start` | `STO-02` (Contract), #787 | Both, as above | as above | Neutral half: `climon2-core/tests/pairing.rs: sto02_key_files_that_cannot_be_used_are_an_error`, `sto02_an_unreadable_store_keeps_the_systems_error_and_is_never_damage`, `sto02_a_missing_relay_identity_is_created_on_the_relays_start`, `sto02_only_a_relays_start_creates_the_identity`. Platform half: `seam_key_storage.rs: a_file_others_can_reach_is_damaged`, `a_file_that_cannot_be_opened_is_unreadable_never_damaged_or_absent` | unit |

Unsure: I did not read every body, so the split per test is by doc comment.

### seam_clock.rs

`crates/climon2-platform/tests/seam_clock.rs`, no `#![cfg]`, 74 lines, 4 tests: contract suite, but **there is no platform body**. Windows runs it.

Inner conditions: none. True contract suite by its header (`ONE-03`).

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `monotonic_time_advances_by_at_least_the_time_slept`, `monotonic_time_never_goes_back_across_threads`, `wall_time_counts_from_the_unix_epoch`, `wall_time_keeps_pace_with_monotonic_time` | `ONE-03` | Platform by the contract-suite rule; in effect Neutral | `clock.rs: monotonic`, `wall`: no `cfg`, only `std::time::Instant` and `SystemTime` | Linux counterpart: itself, on Linux | unit (sleeps 50 ms of real time, twice) |

### seam_home_lock.rs

`crates/climon2-platform/tests/seam_home_lock.rs`, no `#![cfg]`, 141 lines, 8 tests: all Platform. Windows runs it.

Inner conditions: none in the file; `tests/support/key_files.rs` differs by platform.
**True contract suite.**

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_first_taker_holds_the_lock_in_an_owner_only_file`, `a_second_taker_is_told_what_the_holder_noted`, `the_lock_is_free_once_its_holder_lets_go`, `a_lock_file_is_never_opened_through_a_link`, `a_lock_in_a_missing_folder_is_an_error`, `a_note_that_is_not_text_reads_as_no_note` | #499 | Platform | `home_lock.rs: take`, `Held::note`, `Taken`; on Windows `home_lock/windows.rs` | inline `home_lock.rs` tests cover `open`, `shared`, `remove`, `names` (other items); `home_lock/windows.rs` inline covers the sharing-violation rule. Mostly only here | unit |
| `a_waiting_taker_holds_the_lock_once_its_holder_lets_go`, `a_waiting_taker_never_opens_a_link_or_a_missing_folder` | #513 | Platform | `home_lock.rs: wait`; on Windows `home_lock/windows.rs` | only here | unit |

### seam_host_name.rs

`crates/climon2-platform/tests/seam_host_name.rs`, no `#![cfg]`, 15 lines, 1 test: all Platform. Windows runs it.

Inner conditions: none. **True contract suite** (one assertion: equals what `hostname` prints).

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_host_name_is_the_systems` | #501, #545 (P22, CM25) | Platform | `host_name.rs: get`; on Windows `host_name/windows.rs: get` (`GetComputerNameExW`) | only here | unit (runs `hostname`) |

### seam_key_storage.rs

`crates/climon2-platform/tests/seam_key_storage.rs`, no `#![cfg]`, 371 lines, 19 tests: all Platform. Windows runs it.

Inner conditions: none in the file; `tests/support/key_files.rs` and `unreadable.rs`
differ by platform. **True contract suite.**

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `opening_creates_an_owner_only_folder`, `opening_refuses_a_folder_others_can_reach_and_leaves_it_alone`, `a_reopened_folder_still_holds_what_was_stored`, `a_store_names_its_folder` | `ONE-03`, #513 | Platform | `key_storage.rs: KeyStore::open`, `directory`; on Windows `private/windows.rs: private_directory` | `private_windows.rs` (folder cases), `key_storage_windows.rs: wlnk01_*` | unit |
| `stored_contents_load_back_from_an_owner_only_file`, `a_file_never_stored_is_absent_not_an_error`, `storing_again_replaces_the_contents_and_leaves_nothing_else_behind`, `storing_replaces_a_file_others_could_read_with_an_owner_only_one`, `storing_replaces_a_link_and_never_writes_through_it`, `a_reader_racing_a_writer_only_ever_sees_a_whole_stored_value`, `a_write_that_cannot_be_published_fails_and_leaves_the_folder_as_it_was`, `empty_contents_are_refused_and_the_stored_value_stays`, `only_a_plain_file_name_names_a_key_file` | `ONE-03` | Platform | `key_storage.rs: KeyStore::store`, `load`; on Windows `key_storage/windows.rs`, `key_storage/retry.rs: replace_written` | partly inline: `key_storage/windows.rs: the_new_file_is_renamed_on_the_handle_that_wrote_it`, `the_fallback_move_replaces_an_existing_file`. The racing reader only here | unit |
| `an_empty_file_is_damaged`, `a_file_others_can_reach_is_damaged`, `a_link_where_a_key_file_belongs_is_damaged`, `a_dangling_link_where_a_key_file_belongs_is_damaged_not_absent`, `a_folder_where_a_key_file_belongs_is_damaged` | `ONE-03` | Platform | `key_storage.rs: KeyStore::load`; on Windows `key_storage/windows.rs` | inline `key_storage/windows.rs: a_folder_or_a_reparse_point_is_not_a_key_file`; `key_storage_windows.rs: wlnk02_*` repeat them with Windows detail | unit |
| `a_file_that_cannot_be_opened_is_unreadable_never_damaged_or_absent` | #778 item 1 | Platform | `key_storage.rs: KeyStore::load`; on Windows `key_storage/retry.rs: read` | `key_storage_windows.rs: wlnk02_a_read_while_another_program_holds_the_file_is_unreadable_after_its_retry` | unit |

### seam_link_socket.rs

`crates/climon2-platform/tests/seam_link_socket.rs`, no `#![cfg]`, 810 lines, 36 tests: all Platform. Windows runs it.

Inner conditions:
- `#[cfg(unix)] fn unread` (helper, `FIONREAD`).
- In `a_stream_with_a_limit_on_unsent_bytes_takes_little_more_than_its_peer_reads`: a `#[cfg(unix)]` block asserts `unsent < 64 KiB`; a `#[cfg(windows)]` block asserts `taken < 1 MiB`. **This one test asserts different things per platform.**
- `tests/support/silent_listener.rs` makes the silent listener each platform's way.

**True contract suite for 35 of 36 tests.**

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_listener_on_port_zero_reports_the_port_it_was_given`, `bytes_cross_in_both_directions`, `a_megabyte_crosses_whole_and_in_order`, `a_read_takes_what_has_arrived_without_waiting_for_a_full_buffer`, `each_end_knows_the_others_address`, `a_listener_accepts_connections_in_the_order_they_were_made`, `a_closed_peer_reads_as_the_end_of_the_stream`, `the_seam_carries_ipv6_when_the_host_has_it`, `two_listeners_cannot_share_an_address`, `a_connection_to_any_of_several_listeners_is_accepted` | `ONE-03` | Platform | `link_socket.rs: listen`, `dial`, `LinkListener::local_address`/`accept`/`accept_any`, `LinkStream::peer_address`/`read`/`write_all` (shared code) over `link_socket/windows.rs` | `two_listeners…`: inline `link_socket/windows.rs: a_listener_holds_its_port_exclusively`; the rest only here | unit (loopback) |
| `the_listeners_end_honours_a_read_deadline`, `the_diallers_end_honours_a_read_deadline`, `a_stream_still_reads_after_a_deadline_expired`, `a_read_deadline_is_measured_from_each_read`, `a_listener_honours_an_accept_deadline_and_still_accepts_afterwards`, `an_accept_returns_as_soon_as_a_connection_arrives`, `an_accept_that_finds_its_connection_gone_still_gives_up_by_its_deadline`, `a_dial_to_a_port_nobody_listens_on_is_refused`, `a_dial_honours_a_connect_deadline`, `short_reads_of_trickling_bytes_expire_or_give_bytes_and_lose_nothing` | `ONE-03` | Platform | `link_socket.rs` deadlines (shared) over the platform body | partly inline: `link_socket.rs: a_wait_that_ends_early_waits_out_the_rest_of_its_deadline`, `a_read_that_times_out_arms_no_receive_timeout`, `reading_now_what_has_not_arrived_is_an_expired_wait` | unit (real 200 ms deadlines) |
| `a_dial_by_name_resolves_the_host_and_reaches_the_listener`, `a_dial_by_name_to_a_port_nobody_listens_on_is_refused`, `a_dial_by_name_without_a_port_or_with_an_unknown_host_fails`, `a_dial_by_name_takes_a_bracketed_ipv6_literal_when_the_host_has_it` | `ONE-03` | Platform | `link_socket.rs: dial_named` | only here | unit (uses the system resolver) |
| `a_bounded_write_sends_what_the_connection_takes`, `a_bounded_write_to_a_peer_that_reads_nothing_takes_nothing_by_its_deadline`, `a_bounded_write_longer_than_the_connection_holds_never_waits_for_its_peer`, `a_stream_waits_for_whole_writes_again_after_a_bounded_write`, `an_accepted_stream_waits_for_whole_writes`, `writes_that_give_up_lose_and_repeat_nothing`, `one_write_to_a_limited_stream_takes_no_more_than_the_limit`, `a_stream_waits_until_it_can_send_or_read` | `ONE-03` | Platform | `link_socket.rs: LinkStream::write_some`, `write_all`, `limit_unsent`, `wait_to_send_or_read` | partly inline: `link_socket.rs: a_write_that_finds_no_room_took_nothing`, `a_read_leaves_the_stream_waiting_for_what_it_writes_whole`, `a_write_that_does_not_wait_leaves_the_stream_waiting_for_what_it_writes_whole` | unit |
| `a_stream_with_a_limit_on_unsent_bytes_takes_little_more_than_its_peer_reads` | `ONE-03`, #548, #1091 | Platform, **per-platform assertion** | `link_socket.rs: LinkStream::limit_unsent`; `link_socket/unix.rs`, `link_socket/macos.rs`, `link_socket/windows.rs` (no limit on Windows) | only here | unit |
| `a_stream_dropped_with_unread_bytes_still_delivers_what_it_sent`, `a_stream_dropped_while_its_peer_sends_still_delivers_what_it_sent`, `a_stream_that_never_wrote_closes_at_once` | `ONE-03` | Platform | `link_socket.rs`: `LinkStream`'s drop (discarding) | inline `link_socket.rs: a_dropped_stream_that_wrote_waits_for_a_silent_peer`, `discarding_goes_on_while_the_peer_sends`, `discarding_ends_once_the_peer_ends` | unit (real sleeps) |

### seam_randomness.rs

`crates/climon2-platform/tests/seam_randomness.rs`, no `#![cfg]`, 93 lines, 7 tests: contract suite, but **there is no platform body**. Windows runs it.

Inner conditions: none. True contract suite by its header (`ONE-03`).

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `every_fill_is_different`, `a_fill_writes_the_whole_buffer`, `an_empty_buffer_is_filled_without_error`, `every_bit_takes_both_values`, `bytes_are_spread_evenly`, `every_number_is_different`, `every_bit_of_a_number_takes_both_values` | `ONE-03` | Platform by the contract-suite rule; in effect Neutral | `randomness.rs: fill`, `u64`: no `cfg`, only the `getrandom` crate | Linux counterpart: itself, on Linux | unit |

---

## Group 3: `crates/climon2-daemon/tests/`

### windows.rs

`crates/climon2-daemon/tests/windows.rs`, `#![cfg(windows)]`, 84 lines, 4 tests: mixed: 1 Neutral, 3 Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `an_invalid_invocation_is_the_daemons_own_failure` | #317 | Neutral | `climon2-daemon/src/lib.rs: run_session`, `src/args.rs` (no condition) | Exit 125: `climon2-daemon/tests/lifecycle.rs::malformed_daemon_invocation_is_own_failure_with_no_stdout` and `::repeated_unknown_zero_pid_and_relative_options_are_invalid_invocations`. The exact stderr text `climon2: error: invalid daemon invocation\n`: **no Linux counterpart** for the real daemon (only `climon2-second-release/tests/daemon.rs` asserts it, for the fixture release) | one program (the daemon binary) |
| `there_is_no_exec_helper` | #317 | Platform | `climon2-daemon/src/pty/windows.rs: exec_command` (returns 125) | only here | one program; could be a unit test of `exec_command` |
| `the_break_helper_gives_the_named_console_ctrl_break` | #326 (doc: `WIN-09` is the CLI's) | Platform | `climon2-daemon/src/pty/windows.rs: break_command`; `climon2-platform/src/pty/windows.rs: break_console` | only here: `pty_windows.rs` never calls `break_console` or `Hosted::send_break`. `WIN-09` in `climon2-cli/tests/packaged_windows.rs` is the whole-product form | unit-sized in substance (one helper process with no console, attached to a console the pinned ConPTY hosts); today it needs the daemon binary |
| `the_break_helper_needs_a_console_process` | #326 | Platform | `climon2-daemon/src/pty/windows.rs: break_command` (argument check); `climon2-platform/src/pty/windows.rs: break_console` (`AttachConsole` failing) | only here | as above, no console host needed |

Note: `climon2-daemon/src/pty/windows.rs` has no inline tests. This file also serves to
build the daemon binary that the CLI's `exec` tests start (comment in `WINDOWS_SUITE`).

### lifecycle.rs

`crates/climon2-daemon/tests/lifecycle.rs`, no `#![cfg]`, 1763 lines, 16 tests of its own (1 `#[ignore]` fixture), plus `mod revision1` (16 files, 150 tests, not surveyed here).

**It does not build on Windows and does not run there.** It imports
`std::os::unix::{fs::PermissionsExt, net::UnixStream}` with no condition, uses `libc`
signals and Unix fixtures, and `revision1/mod.rs` imports `std::os::unix::net::UnixStream`
too. `WINDOWS_SUITE` and the CI job name only `--test windows` for this crate, so cargo
never compiles `lifecycle` on Windows. From the Windows side nothing here can be lost.

Inner conditions:
- `lifecycle.rs:597` `#[cfg(all(target_os = "linux", target_env = "gnu"))] fn holds` (helper).
- `lifecycle.rs:1211`, `:1233` `#[cfg(feature = "test-hooks")]` on `unsupervised_controlled_panic_ends_the_daemon_without_readiness` and `controlled_panic_is_captured_and_never_ready_ends_at_the_readiness_deadline`.
- In `revision1/`: `mod.rs:296` `cfg(target_os = "linux")` and `:306` `cfg(not(target_os = "linux"))`; `ending.rs:239` `cfg(target_os = "linux")`, `:502` `cfg(all(target_os = "linux", target_env = "gnu"))`; `termination.rs:430`, `:463`, `:630` `cfg(target_os = "linux")`; `startup.rs:229` `cfg(feature = "test-hooks")`.

The verdicts below are light (names and doc comments only; the macOS-side survey should
own this file). Marked unsure where the name does not settle it.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `malformed_daemon_invocation_is_own_failure_with_no_stdout`, `repeated_unknown_zero_pid_and_relative_options_are_invalid_invocations` | #17 | Neutral | `climon2-daemon/src/lib.rs`, `src/args.rs` | itself (runs on Linux) | one program |
| `issue133_a_daemon_records_its_origin` | #133, ADR 0005 | Both: recording Neutral; the origin's value Platform | `climon2-daemon/src/startup.rs`; `climon2-platform` `origin` body | itself; `origin.rs` (Linux) in platform tests | one program |
| `invalid_cwd_missing_command_and_unsafe_sessions_are_startup_failures`, `startup_failure_reports_cleans_up_and_exits_with_the_reported_code`, `an_existing_session_file_fails_publication_and_is_left_in_place`, `a_daemon_that_cannot_use_its_starting_annotations_fails_its_startup` | #15, #17, #600 | unsure: mostly Neutral daemon policy, reached through Unix `daemon::spawn` and the Unix PTY | `climon2-daemon/src/startup.rs`; `climon2-daemon/src/pty.rs` | itself | one program plus fixture |
| `issue133_a_daemon_refuses_a_home_another_host_owns`, `issue133_a_forced_daemon_uses_a_home_another_host_owns` | #133, ADR 0014 | Neutral | `climon2-daemon/src/startup.rs`; `climon2-platform/src/owner.rs` (no condition) | itself | one program |
| `startup_confirmation_decides_the_reported_launch_failure`, `an_unconfirmed_launch_fails_at_the_startup_deadline`, `exec_helper_confirms_launch_failure_codes_and_exits_with_them` | #15, #29 | Platform (Unix): the exec helper and the startup socket exist only on Unix | `climon2-daemon/src/pty.rs: exec_command` and the startup marker protocol | only here (unsure) | one program plus fixture |
| `unsupervised_controlled_panic_ends_the_daemon_without_readiness`, `controlled_panic_is_captured_and_never_ready_ends_at_the_readiness_deadline` | #25, #19 | unsure: Neutral policy with a Platform part (stderr capture, `logging/unix.rs`) | `climon2-daemon/src/lib.rs`; `climon2-platform` `daemon.rs` `mod unix`, `logging/unix.rs` | itself | one program; needs `test-hooks` |
| `readiness_wait_evidence_is_in_daemon_log_time` | #158 | Neutral (a test of the test harness's own time format) | `lifecycle.rs: utc` | itself | unit |
| `fixture_child` | none | role (`#[ignore]`) | none | n/a | n/a |

---

## Group 4: `crates/climon2-client/tests/library_windows.rs`

`crates/climon2-client/tests/library_windows.rs`, `#![cfg(windows)]`, 400 lines, 8 tests: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_library_exports_only_the_bootstrap`, `the_library_links_the_c_runtime_statically_and_imports_only_system_dlls` | #318 (library embedding, "Windows") | Platform | not a source item: how `climon2_client.dll` is built and linked (the client crate's `cdylib` and its link settings). Read from the PE file | only here | needs the built `climon2_client.dll` beside the test; no program runs. Not expressible as a `climon2-platform` unit test: it is a fact about the artifact |
| `the_library_loads_by_its_exact_path_and_stays_loaded`, `two_libraries_of_one_name_load_as_two_modules` | #318 | Platform | `climon2-platform/src/library/windows.rs: bootstrap`, `loaded_instead`; `library.rs: Loader::load` | partly inline: `library/windows.rs: a_module_from_the_requested_file_is_accepted`. Two modules of one name only here | unit in kind (calls `library::Loader` directly), but needs the real DLL, which only `climon2-client` builds |
| `a_missing_library_is_refused_as_missing`, `a_file_that_is_no_x86_64_dll_is_refused_as_another_architecture` | #318 | Platform | `library/windows.rs: unloadable`, `machine`, `field` | only here | unit (the first needs no DLL; the second reads `SysWOW64\version.dll` and a truncated copy of the built DLL) |
| `a_file_that_is_no_image_is_refused_without_a_hard_error_dialog` | #318 | Platform | `library/windows.rs: without_dialogs` | partly inline: `a_load_shows_no_dialog_and_leaves_the_threads_mode_as_it_was` | unit (child of the test binary) |
| `a_dependency_resolves_only_beside_the_library_or_in_system32` | #318 | Platform | `library/windows.rs: SEARCH` flags in `bootstrap`; `unloadable` (`MissingDependency`) | only here | unit in kind; needs the built DLL (patched); changes this process's working directory and `PATH` |
| `a_library_without_the_bootstrap_is_refused_and_stays_loaded` | #318 | Platform | `library/windows.rs: bootstrap` (`MissingSymbol`, never freed) | only here on Windows. Unix twin: `climon2-platform/tests/library.rs: library_without_the_bootstrap_is_refused_and_stays_loaded` | unit in kind; needs the built DLL (patched) |

Notes:
- This is the Windows contract suite of the `library` seam. It lives in the client crate
  only because it needs `climon2_client.dll`. The Unix suite (`climon2-platform/tests/library.rs`)
  uses fixture libraries from `climon2-fixtures`, which build only on Unix. Moving this
  file into `climon2-platform` needs a fixture DLL, or the client DLL as a build input.
- `SubstitutedImage` (DLL redirection): only the inline test
  `a_module_from_another_file_than_the_one_requested_is_named`; no test here.
- The file also serves to build the client binary and DLL for the CLI's tests (comment in
  `WINDOWS_SUITE`).

---

## Group 5: `crates/climon2-monitor/tests/saved_windows.rs`

`crates/climon2-monitor/tests/saved_windows.rs`, `#![cfg(windows)]`, 109 lines, 4 tests: all Both.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_start_waits_for_a_holder_and_reads_the_file` | #1259 (saved-files.md "Reading") | Both. Platform: a held file is tried again until the holder lets go. Neutral: `saved::open` reads through one `Patience` and the file is not marked unread | Platform: `climon2-platform/src/patience/windows.rs` → `key_storage/retry.rs: shared`, `held`. Neutral: `climon2-monitor/src/saved.rs: open`, `read` | Platform half: inline `patience/windows.rs: a_holder_that_lets_go_is_waited_out`. Neutral half: **no Linux counterpart** (no other test calls `unread()`; on Unix nothing can hold a file) | unit (monitor library + platform seam, real files, fake clock) |
| `a_start_waits_one_second_for_all_its_files_and_never_replaces_them` | #1259 | Both. Platform: two held files share one second. Neutral: a file left unread is never replaced by that run | Platform: `key_storage/retry.rs: shared`. Neutral: `saved.rs: open` (`unread`), `SavedFile::save` refusing when unread | Platform half: inline `patience/windows.rs: two_held_files_share_one_second`, `key_storage/retry.rs: several_files_share_one_second`. Neutral half: **no Linux counterpart** | unit |
| `a_save_waits_for_a_holder` | #1259 ("Writing") | Both. Platform: a refused read and a refused replace are both waited out. Neutral: a save wraps its read and its replace in one `Patience` | Platform: `key_storage/retry.rs: shared`. Neutral: `saved.rs` save path, `replace`, `replace_changed` | Platform half: inline `patience/windows.rs: a_holder_that_lets_go_is_waited_out` (read and rename). Neutral half: no Linux counterpart for the wiring; the replace rules themselves are `saved.rs` inline `set06_*`, `set07_*` | unit |
| `a_save_that_is_refused_for_a_second_leaves_the_file` | #1259 | Both. Platform: the retry gives up after one second. Neutral: the file is left as it was and no temporary file stays; read and replace share the second | as above | Platform half: inline `key_storage/retry.rs: a_replace_waits_a_second_for_a_holder_and_for_nothing_else`, `a_retry_on_a_clock_stood_still_keeps_the_second`. Neutral half: close to `saved.rs` inline `set06_a_failed_replacement_leaves_no_backup`, `set07_a_change_that_cannot_be_made_leaves_the_file` (injected failure, run on Linux); the shared second has no Linux counterpart | unit |

Note: the Neutral halves cannot be triggered on Unix with real files, because the Unix
`patience` body tries once and nothing holds a file. A Linux test would need a seam to
inject a refusing attempt into `saved::open`; none exists today.

---

## Summary

### Counts

| Group | Tests | Runs on Windows today | Platform | Neutral | Both | Role / other |
| --- | --- | --- | --- | --- | --- | --- |
| 1. `*_windows.rs` (17 files) | 120 | all | 117 | 0 | 0 | 3 role |
| 2. unconditioned, run on Windows (`pairing_store`, `seam_clock`, `seam_home_lock`, `seam_host_name`, `seam_key_storage`, `seam_link_socket`, `seam_randomness`) | 81 | all | 64 (+11 Platform by rule with no platform body: clock 4, randomness 7) | 0 | 6 (`pairing_store`) | 0 |
| 2. unconditioned, **not** run on Windows (`home`, `logging`, `owner`) | 32 | none | 8 | 14 | 10 | 0 |
| 3. `climon2-daemon/tests/windows.rs` | 4 | all | 3 | 1 | 0 | 0 |
| 3. `climon2-daemon/tests/lifecycle.rs` | 16 own (+150 in `revision1/`, not surveyed) | none: does not build | light verdicts only | | | 1 role |
| 4. `climon2-client/tests/library_windows.rs` | 8 | all | 8 | 0 | 0 | 0 |
| 5. `climon2-monitor/tests/saved_windows.rs` | 4 | all | 0 | 0 | 4 | 0 |

Every test that runs on Windows in this group is unit-sized: none needs a second climon2
program. Exceptions in what they need:
`handoff_windows.rs`, `terminal_windows.rs`, `pty_windows.rs`, two tests of
`command_windows.rs` and one of the daemon's `windows.rs` need the pinned ConPTY host;
`cross_account_windows.rs` needs CI's second account; `library_windows.rs` needs the built
`climon2_client.dll`; the daemon's `windows.rs` needs the daemon binary.

### Platform facts proved only here (no closer test)

Group 1 is already where the plan wants these tests (seam suites in `climon2-platform`),
so "only here" there means "this suite is the unit test": it must stay on the Windows
runner. The facts that are **outside** `climon2-platform` and have no closer test, and so
need a new unit test before their file can leave the runner:

1. `climon2-daemon/tests/windows.rs`: `the_break_helper_gives_the_named_console_ctrl_break` and `the_break_helper_needs_a_console_process`: the only tests of `climon2-platform/src/pty/windows.rs: break_console` (and nothing tests `Hosted::send_break`). Also `there_is_no_exec_helper` for `climon2-daemon/src/pty/windows.rs: exec_command`.
2. `climon2-client/tests/library_windows.rs`: everything but the dialog case and the "same file accepted" case is only here: exact-path load and stay loaded, two modules of one name, missing library, wrong architecture, dependency search order, missing bootstrap. Plus the two artifact facts (exports, static C runtime), which are about the built DLL.
3. `climon2-monitor/tests/saved_windows.rs`: the Platform halves all have inline twins in `patience/windows.rs` and `key_storage/retry.rs`. Nothing Platform is only here.

Windows bodies in `climon2-platform` with **no Windows test at all** in these files
(these need a unit test whatever happens to the acceptance tests):

- `daemon/windows.rs` (`spawn`, `PendingDaemon`, `wait_ready`, `stop`, `from_inherited`): 279 lines, no inline test, no platform test. Only the CLI's end-to-end tests reach it.
- `logging/windows.rs: capture_stderr`: its test (`logging.rs: daemon_stderr_and_panics_are_captured`) is not run on Windows.
- `private/windows.rs: open_plain_file`: reached only by `owner.rs` and log pruning, whose tests are not run on Windows.
- `pty/windows.rs: Hosted::send_break`, `break_console` (see 1).
- `handoff/windows.rs: wait_through_console_events` called on its own (the CLI's use).
- `notifier/windows.rs: watch_raised`; `peer/windows.rs: accept`, `authenticate`; `terminal/windows.rs: screen_output`, `Signals::daemon`; `runtime/windows.rs: SocketListener::set_nonblocking`.
- `home.rs: canonical`, `executable_layout` on Windows (their tests in `home.rs` are not run there).
- Log pruning by process liveness on Windows (`logging.rs: prune` over `process/windows.rs: start_time`): `logging.rs` is not run there.

Within group 1, facts with a single test and no inline twin that are easy to miss:
`pty/windows.rs: Hosted::finish` (one test), the session job's breakaway and kill-on-close
(one test), the second-account denial (`cross_account_windows.rs`, CI only),
`process/windows.rs: exit_immediately`, `origin/windows.rs: here`.

One test is fully repeated inline and could go:
`terminal_windows.rs: a_hang_up_opening_a_prompt_answers_gone`.

### Neutral tests with no Linux counterpart

- `climon2-daemon/tests/windows.rs: an_invalid_invocation_is_the_daemons_own_failure`: the exit status 125 has Linux counterparts; the exact stderr line `climon2: error: invalid daemon invocation` for the real daemon has none.
- `climon2-monitor/tests/saved_windows.rs`, Neutral halves of all four tests: `saved::open` marking a file unread, a save refusing an unread file, and one `Patience` shared across a start's files and across a save's read and replace. No Linux test asserts them, and none can with real files today.

### Contract suites (group 2)

- True contract suites, one set of assertions for every platform: `pairing_store.rs`, `seam_home_lock.rs`, `seam_host_name.rs`, `seam_key_storage.rs`, `seam_clock.rs`, `seam_randomness.rs`, and `seam_link_socket.rs` except one test.
- `seam_link_socket.rs: a_stream_with_a_limit_on_unsent_bytes_takes_little_more_than_its_peer_reads` asserts a different bound under `cfg(unix)` and `cfg(windows)`.
- `seam_clock.rs` and `seam_randomness.rs` exercise no platform body: `clock.rs` and `randomness.rs` have no `cfg` and call only `std` and `getrandom`. After the move there is no `.windows.rs` file for them, so by the plan's rule they would run on Linux only. Whether Windows should still run them (they test the operating system's clock and generator through a dependency) is a decision for the owner.
- `home.rs`, `logging.rs` and `owner.rs` are not contract suites: each has assertions or whole tests under `cfg(unix)` or `cfg(target_os = "linux")`, and Windows does not run them.

### Could not decide

- Size of the ConPTY-hosted seam suites: the brief's two rules pull apart ("seam contract suite is unit-sized by definition" and "under a real console host is whole-product"). I marked them "unit (ConPTY)".
- `lifecycle.rs`: verdicts are light, and the 150 tests under `revision1/` were not surveyed. It never runs on Windows, so it does not affect the Windows plan.
- `home.rs`'s two unconditioned tests: Neutral by source, but never run on Windows, where `canonicalize` returns verbatim paths; unsure whether they would pass.
- Whether `logging.rs` and `owner.rs` build on Windows: they carry `cfg(windows)` arms, but nothing compiles them there, so unverified.
- `pairing_store.rs`: the Neutral/Platform split per test is from doc comments, not from a full read of each body.
- "Untested here" lists come from grepping item names against the test files. Short names (`new`, `read`, `wait`, `set`) cannot be matched that way, so those lists may miss or overstate.
