# Sort A: Windows CLI acceptance tests (first 15 files)

Judged from the Windows side. All files are under
`crates/climon2-cli/tests/`. Paths in tables are shortened: `plat/` is
`crates/climon2-platform/src/`, `plat-tests/` is `crates/climon2-platform/tests/`,
`e2e/` is `crates/climon2-e2e/tests/`, `cli/` is `crates/climon2-cli/`.

A fourth kind appears below, **Neither**: a function marked `#[test]` that
asserts nothing about the product (a harness self-test, a helper probe, or a
recording tool). The brief has no word for it.

Two facts hold for every file and are not repeated in each table:

- **Every test that makes a home with `links\`** (all monitor-link files:
  authority, commands, content, dialog, forget, gaps, hostile, limits, loss)
  runs the blanket check SEC-10 when its `Home` drops
  (`cli/tests/support/mod.rs: impl Drop for Home` →
  `climon2_test_term::blanket::check`). On Windows that asserts `links\` and
  every file in it carries the private descriptor. That is a Platform fact
  (`plat/key_storage/windows.rs`, `plat/private/windows.rs`). Closer tests
  exist: `plat-tests/key_storage_windows.rs` (`wlnk01_*`, `wlnk02_*`) and
  `plat-tests/private_windows.rs::a_created_file_carries_exactly_the_private_descriptor`.
  Unit-sized. I did not make each link test "Both" for this; it is one shared
  check.
- **`plat/daemon/windows.rs` has no closer test at all.** It has no inline
  tests, and `plat-tests/daemon.rs` is `#![cfg(any(macos, linux))]`. Every
  test here that starts a session passes through `daemon::spawn` and
  `wait_ready`; the tests that assert its facts are named in the tables.

---

### attach_deadline_windows.rs

`crates/climon2-cli/tests/attach_deadline_windows.rs`, `#![cfg(windows)]`, 258 lines, 1 test, **1 Both**.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `an_ordinary_session_nobody_attaches_to_within_five_seconds_ends` | #323 (also #133, #1247); no scenario ID | Both | Neutral half: the five-second window and the session ending (`climon2-daemon/src/control/open.rs: initial_deadline`, `session.rs: initial_deadline`); `exec` exits 125 once released. Platform half: (a) the command dies with the session (`plat/pty/windows.rs: Hosted::close/end`, session job); (b) `daemon_origin` equals `origin::current()` (`plat/origin/windows.rs: here`) | Neutral: `climon2-daemon/tests/revision1/ending.rs::an_unattached_session_ends_after_the_initial_deadline` (fake clock) and inline `control/shutdown.rs::the_initial_deadline_terminates_a_session_nobody_attached_to`. Platform (a): `plat-tests/pty_windows.rs::hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status`; (b): `plat-tests/process_windows.rs::the_origin_is_this_machines_machine_guid` | whole-product (real five seconds, CLI + daemon + two pseudoconsoles) |

Notes: uses real time (about ten seconds) and the `CLIMON2_CLI_HOLD` hook. It
differs from `qualification.md`, which lists it under the Windows-only
scenarios: the deadline is shared daemon policy and has a Linux contract test.

### authority_windows.rs

`crates/climon2-cli/tests/authority_windows.rs`, `#![cfg(windows)]`, 391 lines, 4 tests, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown` | AUTH-01, AUTH-06, REV-05; #550, #488 | Neutral | relay and monitor link code | `e2e/authority.rs::auth_01_a_remembered_hub_monitor_links_with_no_prompt_and_is_shown` | – |
| `auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason` | AUTH-02, AUTH-03, AUTH-04 | Neutral | same | `e2e/authority.rs::auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason` | – |
| `auth_05_a_disconnected_relay_stays_disconnected_until_reconnected` | AUTH-05 | Neutral | same | `e2e/authority.rs::auth_05_a_disconnected_relay_stays_disconnected_until_reconnected` | – |
| `home_07_a_session_several_monitors_open_is_marked_with_how_many` | HOME-07; #713 | Neutral | relay dashboard | `climon2-relay/tests/home.rs::home_07_two_linked_monitors_are_counted_and_the_last_to_end_is_waited_for` (and `home_07_one_…`, `home_07_eight_…`; that file has no `cfg`); with real sessions only as one line inside `e2e/shared_home.rs::home_01_two_monitors_of_one_home_each_drive_a_remote_session` | – |

### capture_content_windows.rs

`crates/climon2-cli/tests/capture_content_windows.rs`, `#![cfg(windows)]`, 519 lines, 1 test, **1 Neither (a tool)**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `capture` | #552, #488 (Fixtures); serves WLNK-06 | Neither | Returns at once unless `CLIMON2_CAPTURE_CONTENT` is set. It is the recording command for Windows content fixtures | Linux form is an example, not a test: `crates/climon2-e2e/examples/capture_content/main.rs` | whole-product when asked to record |

Notes: it must stay runnable on a Windows machine, by hand, to record
fixtures. It gives CI nothing.

### commands_windows.rs

`crates/climon2-cli/tests/commands_windows.rs`, `#![cfg(windows)]`, 842 lines, 8 tests, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `cmd_03_each_command_changes_the_store_and_the_running_monitor_acts` | CMD-01, CMD-03, STO-06, DLG-03; #550 | Neutral | monitor store and commands | `e2e/commands.rs`, same name | – |
| `sto_06_a_relay_paired_while_a_monitor_runs_is_dialled`, `sto_06_every_running_monitor_acts_on_each_command` | STO-06; #705 | Neutral | same | `e2e/commands.rs`, same names | – |
| `sto_05_every_monitor_has_the_full_dialog_and_follows_each_change`, `sto_05_a_form_writes_only_what_changed_and_a_forgotten_relay_is_refused` | STO-05; #705, #792 | Neutral | same | `e2e/commands.rs`, same names | – |
| `cmd_04_list_gives_a_row_for_each_running_monitor` | CMD-04, STO-07; #709, #780 | Neutral | same | `e2e/commands.rs`, same name | – |
| `pair_09_the_command_takes_a_free_suffix_and_checks_before_dialling`, `pair_09_a_full_relay_refuses_with_a_reason_the_command_gives` | PAIR-09 | Neutral | same | `e2e/commands.rs`, same names | – |

Notes: `cmd_04` suspends a monitor with the test's own Windows calls
(`support/processes.rs: suspend`), and `pair_09_a_full_relay…` writes the
relay's store in place so that it keeps its private descriptor. Both are test
set-up, not assertions.

### content_windows.rs

`crates/climon2-cli/tests/content_windows.rs`, `#![cfg(windows)]`, 269 lines, 5 tests, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `wlnk_06_a_recorded_sessions_paths_and_titles_are_shown_as_inert_text`, `wlnk_06_a_recorded_full_screen_program_takes_clicks_pastes_and_redraws`, `wlnk_06_a_recorded_sessions_reports_raise_attention`, `wlnk_06_a_recorded_clipboard_copy_never_writes_the_hub_monitors_clipboard`, `wlnk_06_a_recorded_sessions_end_shows_its_status` | WLNK-06; #552, #488, #855 | Neutral | monitor rendering of replayed records | `e2e/content.rs`: the same five names without the `wlnk_06_` prefix | – |

Notes: each test replays the fixtures recorded on every platform. The Linux
twin replays the Windows recordings too, so the "Windows relay content shown
correctly" half survives on Linux. What only this file gives is a *Windows hub
monitor* showing them, which `qualification.md` names as the only automated
evidence that the platforms work together. The planner should decide that
loss knowingly; the code under test is shared.

### dialog_windows.rs

`crates/climon2-cli/tests/dialog_windows.rs`, `#![cfg(windows)]`, 212 lines, 1 test, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `pair_09_the_dialog_pairs_names_and_pairs_again` | PAIR-01, PAIR-04, PAIR-09; #550, #474 | Neutral | monitor links dialog | `e2e/links_dialog.rs::pair_09_the_dialog_pairs_names_and_pairs_again` | – |

### exec_windows.rs

`crates/climon2-cli/tests/exec_windows.rs`, `#![cfg(windows)]`, 1392 lines, 24 tests, **mixed: 2 Neutral, 6 Platform, 12 Both, 4 Neither**.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_kept_session_runs_detached_until_its_command_exits_with_its_full_status` | #317 | Both | Neutral: listed as `detached`, gone when the command exits. Platform: (a) daemon in no job (`plat/daemon/windows.rs: spawn`, `flags`, `resume`); (b) status logged at full width `0xc000013a` (`climon2-daemon/src/pty/windows.rs: exited`, `plat/pty/windows.rs: Hosted::try_wait`) | Neutral: `e2e/kept.rs::installed_detached_exec_from_a_script_prints_only_the_guid_and_starts_at_80x24`. (a) **only here**. (b) status value: `plat-tests/pty_windows.rs::output_ends_with_a_broken_pipe_and_the_leader_reports_its_full_status`; the daemon's log line **only here** | whole-product |
| `homes_that_choose_one_folder_reach_and_clean_up_only_their_own_sessions` | #134 | Neutral | discovery reclaims only its own home's sessions; passes through `plat/runtime/windows.rs` and `plat/process/windows.rs` | `e2e/runtime_directory.rs::installed_sessions_stay_reachable_before_and_after_the_folder_changes`, `::installed_homes_that_share_a_folder_never_touch_each_others_sockets` | – |
| `exec_exits_125_when_the_chosen_folder_is_not_private` | #134 | Both | Neutral: 125, message, nothing started. Platform: a hand-made folder is unsafe (`plat/private/windows.rs: check_directory`, `require_private`; `plat/runtime/windows.rs`) | Neutral: `e2e/runtime_directory.rs::installed_commands_refuse_an_unsafe_or_too_long_folder_with_125`. Platform: `plat-tests/runtime_windows.rs::an_unsafe_chosen_folder_is_refused_and_left_as_it_is` | unit-sized |
| `dropping_an_install_ends_every_process_still_running_from_it` | none | Neither | the test file's own `Install` clean-up | – | – |
| `a_session_starts_with_the_annotations_exec_is_given` | #600 | Neutral | CLI and daemon annotations | `cli/tests/exec/annotations.rs::a_detached_start_has_its_annotations_once_its_id_is_printed`, `::a_bad_annotation_is_refused_before_anything_starts` | – |
| `the_command_sees_the_terminal_identity_and_its_session_at_the_fallback_size` | #317 | Both | Neutral: the identity values and 80x24 fallback (`climon2-core session::TERMINAL_IDENTITY`). Platform: the variables are put in the command's environment over inherited ones (`climon2-daemon/src/pty/windows.rs: environment`, `plat/pty/windows.rs: Opened::start`), and the pseudoconsole has that size (`pty::open`) | Neutral: `cli/tests/exec.rs::actual_nested_bash_session_increments_depth_and_sees_the_fixed_terminal_identity`, `e2e/kept.rs::installed_detached_exec_from_a_script_prints_only_the_guid_and_starts_at_80x24`. Platform mechanism: `plat-tests/pty_windows.rs::the_session_variables_are_set_before_the_command_starts`, `::input_and_a_resize_reach_the_command`; the daemon's `environment` list **only here** | unit-sized for the mechanism; the daemon's list needs the daemon |
| `exec_exits_125_when_a_bundled_conpty_file_is_missing` | WIN-06 | Both | Platform: the load fails without either file (`plat/pty/windows.rs: ConPty::load`). Glue: that failure is the daemon's own, so 125, no session, no daemon (`climon2-daemon/src/pty/windows.rs: pseudoconsole`, then shared `startup.rs`) | Platform: `plat-tests/pty_windows.rs::the_bundled_conpty_loads_only_beside_open_console`. The 125 mapping in `climon2-daemon/src/pty/windows.rs` **only here**. No Linux twin (Unix has no bundled file); nearest is `cli/tests/exec.rs::startup_failure_codes_and_signal_exit_are_preserved` | unit-sized (load); the 125 needs CLI + daemon |
| `a_command_resolves_through_path_and_pathext_in_order` | WIN-07; #322 | Platform | `plat/command/windows.rs: launch`, `search`, `extensions`, `folders`; called from `climon2-daemon/src/pty/windows.rs: resolved` | `plat-tests/command_windows.rs::each_path_folder_is_searched_in_order_and_in_each_the_pathext_extensions_in_order` | unit-sized |
| `a_missing_command_is_status_127_even_in_the_working_directory` | WIN-07; #322 | Both | Platform: not found, working directory never searched (`plat/command/windows.rs`); `NotFound` → 127 (`climon2-daemon/src/pty/windows.rs: launch_status`). Neutral: 127 with "command not found" reaches `exec` | Platform: `plat-tests/command_windows.rs::the_current_directory_and_relative_path_entries_are_never_searched`, `::a_missing_command_is_not_found_and_a_batch_argument_cmd_cannot_represent_is_refused`; `launch_status` **only here**. Neutral: `cli/tests/exec.rs::startup_failure_codes_and_signal_exit_are_preserved`, `e2e/kept.rs::installed_detached_creation_failures_keep_exec_statuses_and_diagnostics` | unit-sized |
| `a_command_that_cannot_start_is_status_126` | #322 | Both | Platform: `CreateProcessW` refuses a file that is no program (`plat/pty/windows.rs: Opened::start`); start failure → 126 (`climon2-daemon/src/pty/windows.rs: Pty::spawn`). Neutral: 126 with "command cannot be executed" | Platform: `plat-tests/pty_windows.rs::a_command_that_cannot_start_fails_to_start` (a missing directory, not a bad image); the 126 mapping **only here**. Neutral: same two Linux tests as the row above | unit-sized |
| `a_batch_argument_cmd_cannot_represent_exits_2_before_anything_starts` | WIN-07; #322 | Platform | `plat/command/windows.rs: batch`, `batch_argument` (`Refusal::Unrepresentable`); exit 2 before the home is touched (`cli/src/windows.rs: representable`, `logged_run`) | Refusal: `plat-tests/command_windows.rs::a_missing_command_is_not_found_and_a_batch_argument_cmd_cannot_represent_is_refused`. Exit 2 and "no home created" in `cli/src/windows.rs` **only here** | unit-sized (the CLI half needs only the CLI binary) |
| `exec_from_a_working_directory_over_260_characters_exits_126` | WIN-11; #322 | Both | Platform: `CreateProcessW` refuses the long directory (`plat/pty/windows.rs: Opened::start`), mapped to 126 (`climon2-daemon/src/pty/windows.rs: Pty::spawn`). Neutral: 126 reported, no session, daemon stopped | Platform: **only here** (the platform test uses a missing directory). Neutral: `cli/tests/exec.rs::deleted_working_directory_is_startup_status_126` | unit-sized (`pty::open(..).start` with a long directory) |
| `a_cli_in_a_job_that_allows_breakaway_starts_its_daemon_outside_every_job` | #317; the job shapes of WIN-03 (the test names no ID) | Platform | `plat/daemon/windows.rs: spawn`, `in_job`, `flags` (`CREATE_BREAKAWAY_FROM_JOB`) | **only here** | whole-product (job object) |
| `a_daemon_that_cannot_leave_the_clis_job_is_ended_and_exec_exits_125` | #317; WIN-03 shapes (no ID named) | Platform | `plat/daemon/windows.rs: refused`, `resume` (a daemon still in a job is ended) | **only here** | whole-product (job object, nested jobs) |
| `kill_hangs_up_waits_the_full_grace_ends_the_job_and_exits_0_once_cleaned_up` | #318 | Both | Neutral: kill exits 0, silent, after clean-up; the five-second grace (`climon2-core protocol::HANGUP_GRACE`). Platform: closing the pseudoconsole spares a hidden-console child and the job's end gives it `0xC000013A` (`plat/pty/windows.rs: Hosted::close`, `end`) | Neutral: `cli/tests/exec.rs::kill_terminates_a_detached_session_silently_after_cleanup`. Platform: `plat-tests/pty_windows.rs::hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status`, `::the_session_job_allows_breakaway_and_kills_what_is_left_on_close` (it proves the child ends, not its status) | whole-product for kill; the job fact is unit-sized |
| `the_store_build_of_pwsh_runs_in_the_session_job_and_ends_with_kill` | #393 | Platform | `plat/pty/windows.rs: Opened::start` (starts suspended, joins the job) | **only here**; and it prints `SKIP` on CI, where the Store build is missing | unit-sized (needs the Store `pwsh` installed) |
| `exec_attach_and_the_client_need_a_console` | #321 | Both | Platform: no console handles is "no terminal" (`plat/terminal/windows.rs: require_ttys`). Neutral: 125 and the message, before anything starts (`cli/src/exec.rs`, `attach.rs`, client) | Platform: `plat-tests/terminal_windows.rs::a_terminal_needs_console_input_and_output`. Neutral: `cli/tests/exec.rs::exec_rejects_non_tty_before_creating_a_session`, `cli/tests/attach.rs::attach_needs_a_terminal` | unit-sized |
| `ctrl_c_during_kill_interrupts_the_client_and_kill_exits_with_its_status` | #321, #450 | Platform | `cli/src/windows.rs: kill` → `plat/handoff/windows.rs: wait_through_console_events`; the client ends 130 on the console's Ctrl+C (`plat/terminal/windows.rs: end_on_interrupt`) | Handoff: `plat-tests/handoff_windows.rs::ctrl_c_and_ctrl_break_reach_the_child_not_the_waiter`; 130: inline `terminal/windows.rs::ending_on_an_interrupt_adds_the_handler`. That `kill` waits this way (`cli/src/windows.rs`) **only here** | whole-product |
| `an_ordinary_exec_that_cannot_start_its_client_stops_its_daemon` | #321 | Both | Neutral: 125, "needs climon2 X, which is not installed". Platform: the daemon and its command are ended (`cli/src/windows.rs: stop_daemon` → `plat/daemon/windows.rs: stop`, `end`) | Neutral: `cli/tests/exec.rs::missing_client_after_ready_cleans_command_and_names_version_with_logs`. Platform: **only here** | whole-product |
| `a_nested_start_waits_on_screen_for_enter_and_ctrl_c_cancels_it` | #139 | Both | Neutral: the warning, nothing starts before Enter, Ctrl+C exits 130, `--nested` skips it (`cli/src/exec.rs`). Platform: the prompt reads keys from the console (`plat/terminal/windows.rs: Prompt`) | Neutral: `cli/tests/exec.rs::a_nested_start_keeps_its_warning_on_screen_until_enter_and_ctrl_c_cancels_it`, `::neither_a_top_level_nor_a_deliberate_nested_start_warns_or_waits`. Platform: `plat-tests/terminal_windows.rs::a_prompt_discards_type_ahead_takes_keys_singly_and_ends_restored_on_ctrl_break` | whole-product |
| `a_resize_while_the_prompt_waits_is_the_size_the_session_starts_at` | #437, #1175 | Both | Neutral: the size is read when Enter answers (`cli/src/exec.rs`). Platform: the console window's size is what is read (`plat/terminal/windows.rs: size`, `window_size`) | Neutral: `cli/tests/exec.rs::a_resize_while_the_prompt_waits_is_the_size_the_session_starts_at`. Platform: `plat-tests/terminal_windows.rs::a_resize_is_seen_with_the_new_window_size` | whole-product |
| `the_tests_start_exec_outside_the_session_they_run_in` | #437 | Neither | the harness (`climon2_test_term::Outside`, `outside_any_session`) | – | – |
| `a_nested_session_is_released_only_once_its_client_has_attached` | #437, #1175 | Neither | the file's own helper `release_the_only_session` | – | – |
| `climon2_console_size_probe` | none | Neither | a probe that `console_size` runs; does nothing as an ordinary test | – | – |

Notes:
- WIN-10 is not in this file. It is
  `packaged_windows.rs::full_width_statuses_pass_through_the_client_the_cli_and_the_launcher`
  (another group). Only `CONTROL_C_EXIT` at full width is checked here, in the
  first test's log line.
- `climon2-daemon/src/pty/windows.rs` has no inline tests, and
  `climon2-daemon/tests/windows.rs` covers only the helper arguments. Its
  status mappings (127, 126, 125), its `environment` list and its full-width
  log line are asserted only in this file (and maybe in other groups' files).
- `qualification.md` calls WIN-06, WIN-07 and WIN-11 Windows-only scenarios at
  the Contract layer. My verdict differs in part: the platform fact of WIN-06
  and of the first half of WIN-07 already has a unit test in
  `climon2-platform`; what is left only here is the thin mapping in
  `climon2-daemon/src/pty/windows.rs` and `cli/src/windows.rs`.

### forget_windows.rs

`crates/climon2-cli/tests/forget_windows.rs`, `#![cfg(windows)]`, 296 lines, 5 tests, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `sto_03_a_forgotten_hub_monitor_stops_redialling_and_pairs_again_with_a_pin`, `sto_03_a_hub_monitor_forgotten_offline_learns_it_on_its_next_dial` | STO-03, PAIR-09; #550 | Neutral | relay and monitor stores | `e2e/forget.rs`, same names | – |
| `sto_04_forgetting_a_linked_relay_closes_its_link_and_the_relay_drops_it`, `sto_04_a_relay_forgotten_while_unreachable_keeps_a_stale_entry` | STO-04 | Neutral | same | `e2e/forget.rs`, same names | – |
| `sec_09_a_stolen_invitation_pairs_once_and_a_forgotten_thief_links_nothing` | SEC-09 | Neutral | same | `e2e/forget.rs`, same name | – |

### fullscreen_windows.rs

`crates/climon2-cli/tests/fullscreen_windows.rs`, `#![cfg(windows)]`, 328 lines, 5 tests, **mixed: 4 Both, 1 Platform**.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `vim_enters_edits_detaches_reattaches_resizes_and_quits_under_windows_terminal`, `…_under_vs_code` | #328; Windows form of "real vim edits and saves" | Both | Neutral: detach, reattach with the screen restored, resize reaches the app, main screen returns. Platform: a lone Escape goes on after 50 ms (`plat/terminal/windows.rs: LONE_ESCAPE`); keys and resize through the client's console under each host model (`plat/terminal/windows.rs: Bridged`) | Neutral: `e2e/packaged.rs::installed_real_vim_edits_and_saves`, `e2e/continuity.rs::installed_alternate_screen_is_reattached_and_quitting_shows_normal_content`. Platform: the delay's logic is `climon2-client/src/bridge.rs` inline `a_held_escape_goes_on_alone_once_it_waited_with_no_byte_after_it` and `climon2-client/tests/bridge.rs::a_lone_escape_goes_on_after_the_release_delay_and_otherwise_waits`; that Windows's value is 50 ms and lets vim leave insert mode **only here** | whole-product (real app, console host, both models) |
| `edit_enters_edits_detaches_reattaches_resizes_and_quits_under_windows_terminal`, `…_under_vs_code` | #328; Windows form of "real `less` navigates and resizes" | Both | Neutral: as above. Platform: Edit starts only because the daemon answers the pseudoconsole's first device attributes request (`plat/pty/windows.rs`) | Neutral: `e2e/packaged.rs::installed_real_less_navigates_and_resizes`. Platform: `plat-tests/pty_windows.rs::the_answer_to_a_commands_device_attributes_request_reaches_it` | whole-product |
| `kill_ends_an_apps_attached_client_with_the_apps_close_status` | WIN-02; #328 | Platform | vim's own `0x1` and Edit's `0xC000013A` after a hang-up (`plat/pty/windows.rs: Hosted::close`, `end`, the output thread dropping what it reads after the close), passed on at full width (`plat/handoff/windows.rs: replace`) | `plat-tests/pty_windows.rs::after_a_hang_up_a_program_writing_on_the_close_ends_with_its_own_status`, `::hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status`; `plat-tests/handoff_windows.rs::the_waiter_exits_with_the_childs_full_status`. With the real vim and Edit: only here | whole-product (real apps, launcher + CLI + client + daemon) |

Notes: needs the pinned vim and Edit downloads (`climon2_test_term::App`).
Agrees with `qualification.md`, which calls detach and restoration "shared
restoration code" and keeps these as the Windows forms.

### gaps_windows.rs

`crates/climon2-cli/tests/gaps_windows.rs`, `#![cfg(windows)]`, 416 lines, 4 tests, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `loss_06_only_the_selected_session_nobody_took_is_taken_back`, `loss_06_a_session_not_controlled_at_the_drop_recovers_passively` | LOSS-06; #550 | Neutral | monitor and relay | `e2e/loss.rs`, same names | – |
| `loss_08_an_address_edit_by_command_dials_at_once` | LOSS-08, CMD-02 | Neutral | monitor redial | `e2e/commands.rs`, same name | – |
| `loss_08_an_address_edit_and_reconnect_dial_at_once` | LOSS-08; #477 | Neutral | monitor redial | `e2e/links_dialog.rs`, same name; also `climon2-monitor/tests/redial.rs::loss_08_reconnect_and_an_address_edit_dial_at_once` | – |

### hostile_windows.rs

`crates/climon2-cli/tests/hostile_windows.rs`, `#![cfg(windows)]`, 332 lines, 3 tests, **mixed: 2 Neutral, 1 Neither**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `hos_02_a_relay_that_breaks_the_protocol_loses_only_its_own_link` | HOS-02; #550 | Neutral | monitor link code | `e2e/hostile.rs`, same name | – |
| `hos_04_a_hostile_relay_reaches_no_session_but_its_own` | HOS-04 | Neutral | same | `e2e/hostile.rs`, same name | – |
| `an_unexpected_host_request_fails_naming_its_sender` | #814 (the check of HOS-01) | Neither | the Windows test support's own check (`cli/tests/support/requests.rs: untouched`, `Baseline`) | none; the check is used by `monitor_links_windows.rs::hos_01_…` (another group) | – |

Notes: the third test must move with whatever keeps
`support/requests.rs`; it has no product behaviour of its own.

### host_models_windows.rs

`crates/climon2-cli/tests/host_models_windows.rs`, `#![cfg(windows)]`, 481 lines, 10 tests, **mixed: 6 Platform, 4 Both**.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_key_table_arrives_in_the_session_as_the_expected_bytes_under_windows_terminal`, `…_under_vs_code` | WIN-04; #325 | Platform | client console input (`plat/terminal/windows.rs: Bridged`, key records to bytes, raw modes) and the session's pseudoconsole (`plat/pty/windows.rs: Hosted::write`) | Partly: `plat-tests/terminal_windows.rs::only_key_down_characters_arrive_as_utf8` and inline `only_key_down_characters_are_typed_once_per_repeat` (Windows Terminal model only, not the key table). The table end to end, and anything under the VS Code model: **only here** | whole-product (two console hosts in a chain) |
| `focus_reports_reach_a_session_once_it_asks_for_them_under_windows_terminal`, `…_under_vs_code` | #325; no ID | Platform | focus arrives as typed `CSI I`/`CSI O` bytes in VT input mode and is passed on (`plat/terminal/windows.rs: Bridged`); the daemon's pseudoconsole delivers it only after the session asked | **only here** (inline `a_traced_record_says_what_it_is` only names a focus record). unsure: how much of "only once asked" is shared client or daemon code; the nearest Linux tests are `climon2-daemon/tests/revision1/interactive.rs::focus_reaches_the_application_once_per_change_and_resynchronizes_on_new_readiness` | whole-product |
| `a_session_negotiates_nothing_with_the_host_and_follows_its_size_under_windows_terminal`, `…_under_vs_code` | WIN-08; #325, #1109 | Platform | ConPTY's start-up sequences are dropped from the session's output (`plat/pty/windows.rs`, start-up negotiation filter); the host's resize is seen (`plat/terminal/windows.rs: Signals::take_resize`, `size`) and applied (`Hosted::resize`) | `plat-tests/pty_windows.rs::the_start_up_negotiation_never_reaches_the_output` and inline `the_start_up_negotiation_is_dropped_and_the_output_after_it_kept`; `plat-tests/terminal_windows.rs::a_resize_is_seen_with_the_new_window_size`; `plat-tests/pty_windows.rs::input_and_a_resize_reach_the_command`. Seen at the host, under each model: only here | whole-product; each fact is unit-sized and has its unit test |
| `exec_and_attach_refuse_a_redirected_stdin_or_stdout` | WIN-05; #325 | Both | Platform: a piped stdin or a file stdout is no console (`plat/terminal/windows.rs: require_ttys`). Neutral: 125 and the message, no session | Platform: `plat-tests/terminal_windows.rs::a_terminal_needs_console_input_and_output`. Neutral: `cli/tests/exec.rs::exec_requires_both_stdin_and_stdout_ttys_but_not_stderr`, `cli/tests/attach.rs::attach_needs_a_terminal` | unit-sized |
| `closing_a_vs_code_host_hangs_up_its_ordinary_session` | #325; VS Code subset of WIN-01 (no ID named) | Both | Platform: the VS Code model's close reaches the client as a hang-up (`plat/terminal/windows.rs`, console close event; `plat/handoff/windows.rs`). Neutral: the leave policy ends an ordinary session | Platform: `plat-tests/terminal_windows.rs::a_closed_console_is_a_hang_up_the_program_outlives` (Windows Terminal model); `plat-tests/handoff_windows.rs::on_close_the_waiter_exits_with_the_childs_status`. Neutral: `e2e/packaged.rs::killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing` | whole-product |
| `a_kept_session_outlives_a_closed_vs_code_host_and_reattaches_restored` | #325 | Both | Platform: as above. Neutral: a kept session survives its client and reattaches restored | Platform: as above. Neutral: `e2e/kept.rs::installed_kept_session_survives_zero_clients_a_killed_client_and_a_detach` | whole-product |
| `a_vs_code_hosted_client_detaches_and_ends_when_its_session_is_killed` | #325 | Both | Platform: the prefix and `d` typed as plain VT under the VS Code model. Neutral: detach leaves the session, kill ends the client | Neutral: `e2e/continuity.rs::installed_kill_ends_detached_and_attached_sessions`, `cli/tests/exec.rs::packaged_client_can_detach_and_reattach_to_a_live_session`. Platform under the VS Code model: only here | whole-product |

Notes: `climon2-platform`'s own terminal tests all run under the harness's
Windows Terminal model (`plat-tests/terminal_windows.rs`, header). The VS Code
model (creation flags 0, plain VT keys, its close order) reaches the client's
console code only through acceptance tests: this file, `fullscreen_windows.rs`
and other groups' files. Agrees with `qualification.md`.

### limits_windows.rs

`crates/climon2-cli/tests/limits_windows.rs`, `#![cfg(windows)]`, 524 lines, 7 tests, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `lim_07_remote_sessions_count_against_the_hub_monitors_own_limits`, `lim_10_a_flooding_remote_session_never_stalls_the_link` | LIM-07, LIM-10, ADV-06; #550 | Neutral | monitor limits | `e2e/streams.rs`, same names | – |
| `lim_09_a_full_relay_is_awaited_and_admits_once_it_has_room` | LIM-09 | Neutral | relay limits | `e2e/relay_limits.rs`, same name | – |
| `lim_11_a_slow_reading_hub_monitor_hears_a_stream_fell_behind_promptly` | LIM-11; #659, #548 | Neutral | relay stall rule. The Windows bound is weaker than Linux's because `plat/link_socket/windows.rs: limit_unsent` does nothing; the test asserts no Windows fact | `e2e/relay_limits.rs`, same name (stricter: it also proves the unsent limit, which `plat-tests/seam_link_socket.rs::a_stream_with_a_limit_on_unsent_bytes_takes_little_more_than_its_peer_reads` proves per platform) | – |
| `lim_11_a_stream_without_credit_is_left_and_its_session_runs_on` | LIM-11 | Neutral | relay | `e2e/relay_limits.rs`, same name | – |
| `adv_06_a_relay_with_more_sessions_than_it_may_advertise_says_so` | ADV-06 | Neutral | relay | `e2e/relay_limits.rs`, same name | – |
| `adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private` | ADV-02 | Neutral | `climon2-relay/src/advertise.rs` | **no Linux counterpart at the Pair layer.** Unit level: `climon2-relay/src/advertise.rs` inline `adv_02_a_session_carries_its_listing_and_nothing_of_the_machine`; Link layer: `climon2-link/tests/advertisement.rs::adv_02_an_advertisement_has_the_published_layout`, `::adv_02_session_fields_cross_as_bytes` | – |

### list_windows.rs

`crates/climon2-cli/tests/list_windows.rs`, `#![cfg(windows)]`, 224 lines, 6 tests, **mixed: 1 Neutral, 5 Both**.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `list_with_no_sessions_says_so` | #316 | Neutral | `cli/src/list.rs` | table text: `cli/tests/list.rs::list_presentation_quotes_controls_and_fits_terminal_width`, `::every_probe_diagnostic_is_logged_once_with_its_errno`; `[]` for `--json`: `cli/tests/owner.rs::issue133_the_first_command_claims_the_home_for_this_host` (no `cfg`) | – |
| `list_reclaims_a_stale_session_whose_daemon_is_gone` | #316 | Both | Neutral: the reclaim rule (`climon2-discovery`). Platform: an exited process is not the same daemon (`plat/process/windows.rs: is_same_daemon`, `start_time`); a closed listener's socket file refuses (`plat/connection/windows.rs`) and may be removed as a socket (`plat/runtime/windows.rs: validate_stale_socket`) | Neutral: `cli/tests/list.rs::stale_cleanup_requires_connection_refusal_and_proven_dead_identity`, `::gone_pid_is_stale_but_wrong_or_malformed_hello_never_is`. Platform: `plat-tests/process_windows.rs::a_gone_process_is_not_the_same_daemon`, `plat-tests/connection_windows.rs::a_missing_or_stale_socket_is_refused_and_says_nobody_listens`, `plat-tests/runtime_windows.rs::a_stale_socket_or_a_missing_path_may_be_removed_as_a_socket` | unit-sized |
| `list_keeps_a_session_created_on_another_machine` | #133, ADR 0014 | Both | Neutral: another origin is never proven gone (`climon2-discovery`). Platform: this machine's origin (`plat/origin/windows.rs: here`) | Neutral: `climon2-discovery/tests/discovery.rs::a_session_another_host_created_is_never_proven_gone`. Platform: `plat-tests/process_windows.rs::the_origin_is_this_machines_machine_guid` | unit-sized |
| `list_keeps_a_refusing_session_whose_daemon_still_runs` | #316 | Both | Neutral: refusal alone proves nothing. Platform: a live PID with its creation time is the same daemon (`plat/process/windows.rs`) | Neutral: `cli/tests/list.rs::stale_cleanup_requires_connection_refusal_and_proven_dead_identity`. Platform: `plat-tests/process_windows.rs::a_daemon_is_the_same_only_with_its_pid_and_its_creation_time` | unit-sized |
| `list_leaves_a_stale_session_whose_socket_path_is_not_a_socket` | #316 | Both | Neutral: nothing is removed when the socket check refuses. Platform: a plain file is not a socket (`plat/runtime/windows.rs: validate_stale_socket`, `require_socket`) | Neutral: `cli/tests/list.rs::stale_metadata_cannot_unlink_a_regular_file_as_a_socket`, `climon2-discovery/tests/discovery.rs::a_regular_file_at_the_socket_path_is_never_deleted`. Platform: `plat-tests/runtime_windows.rs::anything_but_a_socket_file_is_refused_as_a_stale_socket` | unit-sized |
| `list_shows_a_live_session_to_the_consoles_width` | #316; "as DSC-06 on Unix" | Both | Neutral: the row is cut to the width, with `…`; the hello over the socket. Platform: the width is the real console's 120 columns (`plat/presentation/windows.rs: columns`, `window_width`); creation time is local (`local_datetime`); AF_UNIX listener and hello (`plat/runtime/windows.rs: bind`, `plat/connection/windows.rs`) | Neutral: `cli/tests/list.rs::list_args_fit_the_real_stdout_terminal_width`, `::list_created_column_uses_the_local_timezone`, `::live_daemon_list_preserves_the_controlling_session_and_json_arguments`. Platform: local time `plat-tests/presentation_windows.rs::a_creation_time_is_shown_in_the_systems_local_time`; socket `plat-tests/connection_windows.rs::a_bound_socket_accepts_a_connection_that_carries_bytes_both_ways`. **`columns()` on a real console is only here**: the closer tests prove the redirected 80 (`redirected_output_is_80_columns_wide`) and the arithmetic (inline `the_width_is_the_visible_windows_inclusive_column_span`) | unit-sized (a test binary hosted in a pseudoconsole, as `terminal_windows.rs` does) |

Notes: this file starts only the CLI, against metadata and sockets the test
makes with `climon2_platform::{process, runtime, origin, presentation}`. It is
the cheapest file here to retire: one new unit test for `columns()`.
`qualification.md` does not mention it.

### loss_windows.rs

`crates/climon2-cli/tests/loss_windows.rs`, `#![cfg(windows)]`, 878 lines, 6 tests, **all Neutral**.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end` | LOSS-01, LOSS-05, LOSS-09; #550 | Neutral | link liveness, on hook clocks | `e2e/loss.rs`, same name | – |
| `loss_02_every_ending_leaves_each_session_to_its_succession` | LOSS-02 | Neutral | relay leave rules | `e2e/loss.rs`, same name | – |
| `loss_04_a_killed_relay_ends_only_the_ordinary_session_it_alone_held` | LOSS-04 | Neutral | daemon leave policy; the relay is ended with `TerminateProcess` by the test | `e2e/loss.rs`, same name | – |
| `loss_07_a_lost_relay_is_redialled_by_the_backoff_until_it_returns`, `loss_07_a_refusing_relay_is_redialled_every_60_seconds` | LOSS-07 | Neutral | monitor redial | `e2e/loss.rs`, same names | – |
| `loss_09_a_new_connection_supersedes_a_half_dead_one` | LOSS-09 | Neutral | relay | `e2e/loss.rs`, same name | – |

Notes: `loss_07_a_lost_relay…` allows three seconds more per gap because
Windows itself is slow to refuse a loopback connection. That is the operating
system, not climon2 code. The Linux file has one more test,
`loss_01_units_sent_before_the_cut_and_heard_late_move_the_silence_on`, with no
Windows form.

---

## Summary

### Counts (90 `#[test]` functions in 15 files)

| Kind | Count | Where |
| --- | --- | --- |
| Neutral | 45 | authority 4, commands 8, content 5, dialog 1, exec 2, forget 5, gaps 4, hostile 2, limits 7, list 1, loss 6 |
| Platform | 13 | exec 6, fullscreen 1, host_models 6 |
| Both | 26 | attach_deadline 1, exec 12, fullscreen 4, host_models 4, list 5 |
| Neither (harness self-test, probe or tool) | 6 | capture_content 1, exec 4, hostile 1 |

Nine of the fifteen files (the monitor-link ones) hold no Platform assertion
of their own beyond the shared SEC-10 blanket check, which has unit tests.

### Platform facts proved only here (need a new unit test first)

1. `crates/climon2-platform/src/daemon/windows.rs`, the whole file. No inline
   test, no `climon2-platform/tests` test. Asserted only by:
   - daemon outside every job when the starter's job allows breakaway
     (`exec_windows::a_kept_session_…`, `::a_cli_in_a_job_that_allows_breakaway_…`);
   - a daemon still in a job is ended and refused with "cannot leave the job"
     (`exec_windows::a_daemon_that_cannot_leave_the_clis_job_…`);
   - `stop` ends a ready daemon and its command
     (`exec_windows::an_ordinary_exec_that_cannot_start_its_client_stops_its_daemon`).
   These need a job object, so they are whole-product by the brief's rule; a
   contract test would have to build the jobs itself.
2. `crates/climon2-daemon/src/pty/windows.rs` (no inline tests): `launch_status`
   (not found → 127), start failure → 126, missing ConPTY → the daemon's own
   failure (125), `environment` (terminal identity and session ID over
   inherited values), and the full-width `command exited status=` log line.
3. `CreateProcessW` refusing a working directory over 260 characters
   (WIN-11). The platform test only uses a missing directory.
4. `crates/climon2-cli/src/windows.rs`: `representable` (exit 2 before the
   home is touched, second half of WIN-07) and `kill` waiting through console
   events (Ctrl+C during `kill` gives 130).
5. `plat/pty/windows.rs`: a Store-build `pwsh` starts suspended and joins the
   session job (#393). Only here, and the test is skipped on CI.
6. `plat/presentation/windows.rs: columns` on a real console (120 columns).
   Only `list_windows::list_shows_a_live_session_to_the_consoles_width`.
7. `plat/terminal/windows.rs` under the **VS Code host model**: plain VT keys,
   its close, detach keys. The platform crate's tests use only the Windows
   Terminal model. Also the full WIN-04 key table under either model, and
   focus reports arriving as typed bytes.
8. `plat/terminal/windows.rs: LONE_ESCAPE` being 50 ms on Windows and that
   being enough for vim (fullscreen vim tests). The delay's logic has unit
   tests in `climon2-client`; the Windows constant does not.
9. Minor: the hidden-console child's exit status `0xC000013A` when the session
   job ends (`exec_windows::kill_hangs_up_…`). The platform test proves the
   child ends, not its status.

### Neutral tests with no Linux counterpart

- `limits_windows::adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private`:
  no Pair-layer run on Linux. The same fact has a unit test
  (`climon2-relay/src/advertise.rs`) and Link-layer tests.
- `authority_windows::home_07_…`: counterpart exists at the Relay layer
  (`climon2-relay/tests/home.rs`), but with real sessions it is only one
  assertion inside `e2e/shared_home.rs::home_01_…`. Weak, not missing.
- Every `content_windows` test has a Linux twin, but the twin cannot show a
  *Windows* hub monitor. If that matters as cross-platform evidence
  (`qualification.md`, "No scenario pairs Windows with macOS or Linux"), it is
  lost with this file.
- The six Neither tests have no Linux form and need none, except that
  `hostile_windows::an_unexpected_host_request_fails_naming_its_sender` is the
  only test of `cli/tests/support/requests.rs`.

### Where my verdict differs from qualification.md

- It lists the five-second attach deadline with the Windows-only scenarios.
  The deadline is shared daemon code with a Linux fake-clock test; only the
  command dying with the session job is Windows's own, and that has a unit
  test.
- It treats WIN-06 and WIN-07 as Contract scenarios proved by `exec_windows.rs`.
  Their platform facts are already proved in `climon2-platform/tests`
  (`pty_windows.rs`, `command_windows.rs`); only the thin status mappings are
  left to the acceptance tests.
- It requires every Relay and Pair monitor-link scenario on Windows. Judged by
  the brief's rule, all 43 of those tests in my group are Neutral, with Linux
  twins of the same name (one exception, ADV-02 at the Pair layer).
- It does not mention `list_windows.rs`.

### Could not decide

- unsure: `focus_reports_reach_a_session_once_it_asks_for_them_*`. I marked it
  Platform. The "not before it asks" half may be decided by shared daemon or
  client code, or by ConPTY itself; I did not trace it.
- unsure: the three VS Code close and detach tests in `host_models_windows.rs`
  are marked Both. Their neutral halves have Linux twins, but the Linux twins
  kill the client with a signal; none closes a terminal host.
- unsure: `homes_that_choose_one_folder_…` is marked Neutral. Its clean-up
  step also depends on `plat/runtime/windows.rs` and `plat/process/windows.rs`
  doing their part, which their unit tests prove.
- I did not read the bodies of the 43 monitor-link tests line by line. I
  checked their headers, doc comments, a search for Windows-specific
  assertions, and that each Linux twin exists by name.
