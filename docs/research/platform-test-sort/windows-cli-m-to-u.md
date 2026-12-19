# Sort B: Windows acceptance tests in `crates/climon2-cli/tests/` (judged from the Windows side)

Checkout: `origin/main` at `b840585b`. Read only; nothing was built or run.

Short names used in the tables:

- `plat/…` = `crates/climon2-platform/src/…`; `plat-tests/…` = `crates/climon2-platform/tests/…`.
- `e2e/…` = `crates/climon2-e2e/tests/…` (all `#![cfg(any(target_os = "macos", target_os = "linux"))]`).
- "inline" = a `#[cfg(test)]` test inside the named source file.
- "helper" = a `#[test]` that is not a scenario (a role the binary plays when a test starts a copy of itself, or a test of the file's own helper).

Things true of every `_windows` file here, not repeated in the tables:

- Each scenario runs again outside every job (`climon2_test_term::rerun_outside` / `support::pair::outside`). That is harness, not product.
- Every exit status read through `c2.exe` passes three Windows spawn-and-wait hops: the launcher (`crates/climon2-launcher/src/handoff/windows.rs`, a native file **not in the brief's list**), the CLI (`plat/handoff/windows.rs: replace`, `crates/climon2-cli/src/windows.rs`) and the client or monitor (`plat/process/windows.rs: exit`). Closer test of the CLI hop: `plat-tests/handoff_windows.rs`.
- Every link test's `support::Home` runs the blanket checks when dropped (SEC-10; `climon2-test-term/src/blanket.rs`, with a `#[cfg(windows)] mod descriptor`). So each Relay or Pair test also asserts, silently, that `links\` carries the private descriptor. That is a Platform fact (`plat/key_storage/windows.rs`, `plat/private/windows.rs`); closer tests: `plat-tests/key_storage_windows.rs`, `plat-tests/seam_key_storage.rs`, `plat-tests/cross_account_windows.rs`. I did not turn each such test into "Both" for it.
- Tests "under both host models" send keys in each model's encoding; decoding them is `plat/terminal/windows.rs: Keys::feed, typed`. Where a row is Neutral, that decoding is only passed through (its own scenario is `WIN-04` in `host_models_windows.rs`, another group's file).

---

### monitor_links_windows.rs

`crates/climon2-cli/tests/monitor_links_windows.rs`, `#![cfg(windows)]`, 1104 lines, **19 tests** (16 come from the `under_both_models!` macro; only 5 literal `#[test]` lines). Verdict: mixed: 17 Neutral, 2 Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130_under_{windows_terminal,vs_code}` | PAIR-09 (Monitor layer), #549 | Platform | `plat/terminal/windows.rs: end_on_interrupt, interrupted` (called from `climon2-monitor-tui/src/pair/mod.rs: typed_pin`); then the waiters' hops | Inline `ending_on_an_interrupt_adds_the_handler`, `an_interrupt_handler_leaves_every_other_event_alone` check registration only. A real Ctrl+C ending a process with 130: **only here** (and `pair_07` below). No Linux test: on Unix it is the default SIGINT. | unit-sized (one program on a pseudoconsole) |
| `sel_04_local_and_relayed_sessions_share_one_list_under_*` (2) | SEL-04, DRW-06 | Neutral | – | `e2e/remote.rs::adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine` (SEL-04 at Pair); `climon2-monitor/tests/remote.rs`; `e2e/monitor.rs::drw_06_the_search_filters_by_status_and_title_in_row_order` | – |
| `sel_05_to_sel_07_each_down_relay_says_why_under_*` (2) | SEL-05, SEL-06, SEL-07, #199 | Neutral | – | `e2e/link_state.rs::sel_05_to_sel_07_each_down_relay_says_why_in_its_rows_strip_and_chrome` | – |
| `sel_08_a_relay_keeps_its_suggested_name_until_renamed_under_*` (2) | SEL-08 | Neutral | – | `e2e/link_state.rs::sel_08_a_relay_keeps_its_suggested_name_until_renamed_and_never_hears_the_choice` | – |
| `sel_09_the_sessions_drawer_has_no_link_actions_under_*` (2) | SEL-09, KEY-04, #851, #853 | Neutral | – | `e2e/link_state.rs::sel_09_the_sessions_drawer_has_no_link_actions` | – |
| `dlg_01_the_dialog_lists_every_relay_in_its_state_under_*` (2) | DLG-01, #474, #853 | Neutral | – | `e2e/links_dialog.rs::dlg_01_the_dialog_lists_every_relay_in_its_state` | – |
| `dlg_02_one_form_edits_a_relay_and_forget_asks_first_under_*` (2) | DLG-02, #474 | Neutral | – | `e2e/links_dialog.rs::dlg_02_one_form_edits_a_relay_and_forget_asks_first` | – |
| `hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text_under_*` (2) | HOS-01, LOG-07 (Monitor), #1090, #1173 | Neutral | – | `e2e/hostile.rs::hos_01_a_hostile_relays_text_reaches_the_hub_monitor_as_inert_text` | – |
| `pair_10_the_pin_comes_only_from_the_prompt_or_stdin_on_windows` | PAIR-10 (Contract) | Neutral | – | `e2e/pair.rs::pair_10_the_pin_comes_only_from_the_prompt_or_stdin`; `climon2-core/tests/inputs.rs::issue501_monitor_pair_takes_one_address_and_no_pin` | – |
| `pair_10_a_console_is_prompted_and_echoes_the_typing_under_windows_terminal` | PAIR-10 (Contract) | Neutral (unsure) | The prompt is `climon2-monitor-tui/src/pair/mod.rs: read_pin` (no condition). The echo is the console's own line input; no climon2 platform code makes it. | `e2e/pair.rs::pair_01_c2_monitor_pair_pairs_and_then_links` (types the PIN at the echoing prompt); inline tests of `read_pin` | – |
| `cmd_01_each_verb_works_by_name_and_by_shortcut_on_windows` | CMD-01 (Contract) | Neutral | – | `climon2-core/tests/inputs.rs::issue513_every_monitor_verb_has_a_one_letter_shortcut`; `e2e/commands.rs::cmd_03_each_command_changes_the_store_and_the_running_monitor_acts` | – |

Notes: unsure about the echo row: if "the console echoes" is to stay a checked Windows fact, nothing closer asserts it.

---

### monitor_windows.rs

`crates/climon2-cli/tests/monitor_windows.rs`, `#![cfg(windows)]`, 792 lines, **11 tests**. Verdict: mixed: 3 Neutral, 8 Both.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `the_monitor_needs_a_console_and_a_missing_one_names_its_version` | CMD-01 (Contract), spec #73, #327 | Both | Platform half ("needs a terminal" with no console handles): `plat/terminal/windows.rs: require_ttys, console`. Neutral half (missing executable names its version, 125, logs): `climon2-cli/src/sibling.rs`. | Platform: `plat-tests/terminal_windows.rs::a_terminal_needs_console_input_and_output`. Neutral: `e2e/monitor.rs::missing_installed_monitor_fails_naming_its_version`, `installed_monitor_refuses_a_non_terminal_stdin_or_stdout`, `installed_monitor_and_m_open_the_same_monitor` | unit-sized |
| `opens_lists_switches_and_types_only_into_the_selected_session_under_{windows_terminal,vs_code}` | WINM-13, WINM-14, WINM-16 (exit) | Both | Platform: keys read as console records and Ctrl+C arriving as `0x03` (`plat/terminal/windows.rs: raw_input, Keys::feed, typed`); the shell's screen and console given back (`SavedConsole::restore`); status 0 through the hops. Neutral: listing, selecting, routing input, sessions left running. | Platform: `plat-tests/terminal_windows.rs::only_key_down_characters_arrive_as_utf8`, `raw_mode_sets_the_agreed_modes_and_utf8_and_restores_them`; inline `raw_modes_change_only_the_agreed_flags`. Neutral: `e2e/monitor.rs::installed_monitor_and_m_open_the_same_monitor`, `typed_bytes_reach_the_selected_session_exactly_however_reads_split`, `exit_leaves_every_client_and_records_each_kind_of_evidence_alone` | platform half unit-sized |
| `a_host_that_stops_reading_recovers_once_it_reads_again_under_windows_terminal` | LIM-06 (Monitor), #285, #1170 | Both | Platform: the console's writer thread and its room (`plat/terminal/windows.rs: Bridged::queue, write_console, ScreenOutput`). Neutral intent: the monitor never waits in a write. | Platform: `plat-tests/terminal_windows.rs::queued_output_is_written_whole_before_the_bridge_ends` covers the queue, not a host that reads nothing: **only here**. Neutral: `e2e/monitor.rs::a_host_that_stops_reading_stalls_only_its_own_output` | unit-sized in principle (`Bridged` on a pseudoconsole whose host stops reading) |
| `resizing_redraws_the_monitor_and_resizes_the_selected_session_under_{windows_terminal,vs_code}` | WINM-16 (resize) | Both | Platform: a window-size record is the resize, and the size is the window's (`plat/terminal/windows.rs: resized, window_size, Bridged::size`). Neutral: redraw and session resize. | Platform: `plat-tests/terminal_windows.rs::a_resize_is_seen_with_the_new_window_size`; inline `a_window_size_record_is_a_resize`. Neutral: `e2e/monitor.rs::resizing_the_host_redraws_the_monitor_at_the_new_size`, `host_resizes_reach_only_the_selected_controller` | unit-sized |
| `attention_toasts_ring_the_bell_tell_the_host_and_prefix_j_jumps_under_{windows_terminal,vs_code}` | WINM-15, NOT-04 | Neutral | – | `e2e/monitor.rs::prefix_j_jumps_to_the_newest_connected_attention_and_acknowledges_it_once_ready`, `the_host_hears_the_attention_state_once_per_change_and_the_clear_on_exit`, `toasts_announce_each_episode_and_final_once_and_queue_three_then_more` | – |
| `closing_the_console_ends_the_monitor_and_leaves_sessions_running_under_{windows_terminal,vs_code}` | lifecycle.md "Client console", #327 | Both | Platform: the close event ends the monitor and the two waiters (`plat/terminal/windows.rs: console_event, Signals::termination_signal`; `plat/handoff/windows.rs: console_event`; launcher `handoff/windows.rs`). Neutral: sessions run on. | Platform: `plat-tests/terminal_windows.rs::a_closed_console_is_a_hang_up_the_program_outlives`; `plat-tests/handoff_windows.rs::on_close_the_waiter_exits_with_the_childs_status`, `on_close_the_waiter_gives_up_after_three_seconds`. Neutral: `e2e/monitor.rs::signals_release_the_host_with_signal_style_status`, `a_hung_up_host_input_releases_the_host_before_its_diagnostic` | whole-product (three programs on one closing console) |
| `a_stalled_library_load_says_loading_slowly_and_never_holds_up_the_monitor` | Library embedding, "Loading and instance lifetime" | Neutral | – (the oplock is the test's way to stall `plat/library/windows.rs`'s load; what is asserted is the monitor's own) | `e2e/monitor.rs::a_stalled_release_load_is_reported_and_never_holds_up_the_monitor` | – |

Notes: the test uses `climon2_platform::process::is_same_daemon` itself. The stalled-load test says the top row's `library loading slowly` does not show on Windows and leaves it unasserted (an open point in the product, per its doc comment).

---

### packaged_windows.rs

`crates/climon2-cli/tests/packaged_windows.rs`, `#![cfg(windows)]`, 917 lines, **12 tests**. Verdict: mixed: 5 Platform, 7 Both.

**The smoke test is `pwsh_from_pwsh_detaches_lists_reattaches_restored_and_exits_seven`** (line 324, #321). It is the only test in the file with no scenario ID. The other eleven are WIN-03 (3), the nested and self-attach forms (2), WIN-02 (1), WIN-01 (3), WIN-10 (1) and WIN-09 (1).

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `pwsh_from_pwsh_detaches_lists_reattaches_restored_and_exits_seven` | Windows smoke test, #321 | Both | Every Windows body on the path of exec, detach, list, attach and exit; no single fact. Neutral: the scenario's intent. | Neutral: `e2e/packaged.rs::installer_built_bash_smoke_lists_one_session_and_preserves_exit_seven` | whole-product (the one that stays) |
| `from_a_job_that_allows_breakaway_exec_starts_a_session_that_survives_the_host` | WIN-03, #324 | Platform | `plat/daemon/windows.rs: spawn, flags, in_job` (breakaway); test checks the daemon is in no job | **only here** in terms of the platform crate (no inline test in `daemon/windows.rs`, no `daemon_windows.rs`; `plat-tests/daemon.rs` is Unix-only) | unit-sized (`daemon::spawn` from a process in a job; the harness has the job shapes) |
| `from_a_job_that_refuses_breakaway_exec_exits_125`, `through_start_process_wait_from_each_powershell_exec_exits_125` | WIN-03, #324 | Platform | `plat/daemon/windows.rs: refused` ("cannot leave the job"), `in_job` | **only here**, plus another acceptance test: `climon2-cli/tests/exec_windows.rs::a_daemon_that_cannot_leave_the_clis_job_is_ended_and_exec_exits_125` | unit-sized for the refusal; `Start-Process -Wait` putting `c2` in such a job is a host fact, whole-product |
| `nested_pwsh_sessions_are_both_listed_leave_the_outer_job_and_route_exit_status` | Windows form of nested bash, #139, #324 | Both | Platform: the inner daemon is in no job (`plat/pty/windows.rs: session_job` allows breakaway; `plat/daemon/windows.rs: flags`). Neutral: nesting warning, depth 2, each status to its own shell. | Platform: `plat-tests/pty_windows.rs::the_session_job_allows_breakaway_and_kills_what_is_left_on_close`. Neutral: `e2e/packaged.rs::installed_nested_bash_sessions_are_both_listed_and_route_exit_status` | whole-product |
| `a_session_attaching_to_itself_is_refused_with_125_and_carries_on` | Windows form of self-attach, #681 | Both | Platform: which console is the session's (`plat/enclosing/windows.rs: is_on, attached, children`). Neutral: the refusal and its text (`climon2-cli/src/attach.rs`). | Platform: no test in the platform crate asserts `is_on` on a real console; the nearest is `climon2-cli/tests/enclosing.rs` (below). Neutral: `e2e/continuity.rs::installed_self_attach_is_refused_without_disturbing_the_session` | platform half unit-sized |
| `kill_ends_every_attached_client_with_the_shells_close_status` | WIN-02, #323 | Both | Platform: a hang-up closes the pseudoconsole and the leader's own status is reported (`plat/pty/windows.rs: Hosted::close, end, exit_code`); `0xC000013A` unchanged through the hops. The status each real shell ends with is measured here. Neutral: kill ends every attached client. | Platform: `plat-tests/pty_windows.rs::hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status`; `plat-tests/handoff_windows.rs::the_waiter_exits_with_the_childs_full_status`. Per-shell status (`pwsh`, `powershell`, `cmd.exe`): **only here** and `shells_windows.rs`. Neutral: `e2e/continuity.rs::installed_kill_ends_detached_and_attached_sessions` | whole-product (real shells) |
| `closing_the_host_ends_the_client_with_129_and_the_ordinary_session_with_it`, `closing_the_host_of_a_kept_sessions_client_leaves_the_session_running`, `a_detached_session_survives_its_host_closing_and_reattaches` | WIN-01 (Windows Terminal model), #323 | Both | Platform: the close event makes the client exit 129 (`plat/terminal/windows.rs: console_event, signal`); the detached daemon has no console to lose (`plat/daemon/windows.rs: flags`). Neutral: the daemon's leave policy; reattach restores. | Platform: `plat-tests/terminal_windows.rs::a_closed_console_is_a_hang_up_the_program_outlives`; inline `console_events_stand_for_unix_signals`. Neutral: `e2e/continuity.rs::installed_client_releases_the_host_on_every_ending`, `installed_session_detaches_and_reattaches_on_an_occupied_host`; `e2e/packaged.rs::killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing` | whole-product |
| `full_width_statuses_pass_through_the_client_the_cli_and_the_launcher` | WIN-10, #322 | Platform | `plat/pty/windows.rs: exit_code`; `plat/process/windows.rs: exit`; `plat/handoff/windows.rs: replace, exit`; launcher `handoff/windows.rs: hand_off, exit` | Each hop: `plat-tests/pty_windows.rs::output_ends_with_a_broken_pipe_and_the_leader_reports_its_full_status`, `plat-tests/handoff_windows.rs::the_waiter_exits_with_the_childs_full_status`, `plat-tests/process_windows.rs::exit_immediately_ends_the_process_with_its_status`. The chain as a whole: only here | whole-product (four programs); each hop unit-sized |
| `ctrl_break_reaches_the_program_in_the_session_and_the_shell_survives` | WIN-09, #326 | Platform | `plat/terminal/windows.rs: console_event` (the break flag), `typed` (the key-up record types nothing); `plat/pty/windows.rs: send_break, break_console`; `crates/climon2-daemon/src/pty/windows.rs: send_break, break_command` | `plat-tests/terminal_windows.rs::ctrl_break_is_a_break_and_ctrl_c_is_an_interrupt`; inline `the_key_up_record_that_accompanies_ctrl_break_types_nothing`; `climon2-daemon/tests/windows.rs::the_break_helper_gives_the_named_console_ctrl_break`. Client to daemon to helper end to end: only here | whole-product |

Notes: the file has its own `Package` and `Home` (not `support`). It takes the zip from `CLIMON2_E2E_ARCHIVE`, else lays out this build's binaries. Tests call `climon2_platform::process::is_same_daemon`. `closing_the_host_of_a_kept_…` and `a_detached_session_survives_…` each sleep 8 s of real time (`PAST_GRACE`).

---

### pair_windows.rs

`crates/climon2-cli/tests/pair_windows.rs`, `#![cfg(windows)]`, 521 lines, **9 tests**. Verdict: mixed: 6 Neutral, 2 Both, 1 helper.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `climon2_interrupter` | – | helper | Sends a console event when the binary is run as the interrupter; asserts nothing as a test | – | – |
| `pair_01_c2_monitor_pair_pairs_and_then_links` | PAIR-01 (Pair) | Neutral | – | `e2e/pair.rs::pair_01_c2_monitor_pair_pairs_and_then_links` | – |
| `pair_04_each_failure_is_named_with_125`, `pair_04_an_edited_share_fails_the_pairing` | PAIR-04, #1178 | Neutral | – | `e2e/pair.rs::pair_04_each_failure_is_named_with_125`, `pair_04_an_edited_share_fails_the_pairing` | – |
| `pair_07_a_hub_monitor_stopped_before_its_first_link_is_kept_by_the_relay` | PAIR-07 (Pair, Fault) | Both | Platform: Ctrl+C ends `c2 m p` with 130 (`plat/terminal/windows.rs: end_on_interrupt, interrupted`). Neutral: the relay keeps the entry, the hub monitor remembers nothing and never says "paired". | Platform: as the PAIR-09 row above (**only here** and there). Neutral: **no Linux counterpart** at the Pair layer; Link layer: `climon2-link/tests/pairing.rs::pair_07_a_hub_monitor_that_stops_at_the_end_leaves_the_relay_paired` | platform half unit-sized; neutral half whole-product |
| `pair_10_the_pin_comes_only_from_the_prompt_or_stdin` | PAIR-10 | Neutral | – | `e2e/pair.rs::pair_10_the_pin_comes_only_from_the_prompt_or_stdin` | – |
| `pair_01_a_relay_whose_first_link_fails_is_not_reported_as_paired` | PAIR-01 (P20) | Neutral | – | `e2e/pair.rs::pair_01_a_relay_whose_first_link_fails_is_not_reported_as_paired` | – |
| `pair_08_only_a_successful_pairing_replaces_the_link` | PAIR-08, #506 | Neutral | – | `e2e/authority.rs::pair_08_only_a_successful_pairing_replaces_the_link` | – |
| `rly_02_w_each_stop_closes_a_hub_monitors_link_as_stopping` | RLY-02-W (Pair) | Both | Platform: Ctrl+C and Ctrl+Break events stop the relay with 130, a closed console with 129, never 143 (`plat/terminal/windows.rs: console_event, signal, Signals::take_break, termination_signal`). Neutral: each stop closes the link as "relay stopping" and the monitor redials (`climon2-relay/src/host.rs: signalled_ending, Ending::status`, no condition). | Platform: `plat-tests/terminal_windows.rs::ctrl_break_is_a_break_and_ctrl_c_is_an_interrupt`, `a_closed_console_is_a_hang_up_the_program_outlives`; inline `console_events_stand_for_unix_signals`; `climon2-relay/src/host.rs` inline `a_break_ends_the_relay_as_an_interrupt`. Neutral: `e2e/authority.rs::auth_03_busy_cut_hold_accept_and_stop_each_close_with_their_reason`; `climon2-relay/tests/relay.rs::sigterm_stops_the_relay_with_143`, `a_hangup_signal_stops_the_relay_with_129` (both `#[cfg(unix)]`) | platform half unit-sized; "Close sent before Windows ends the console" whole-product |

---

### records_windows.rs

`crates/climon2-cli/tests/records_windows.rs`, `#![cfg(windows)]`, 432 lines, **4 tests**. Verdict: all Neutral.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `log_01_each_side_records_its_links_in_its_own_general_log` | LOG-01, LOG-05 (counters) | Neutral | – | `e2e/records.rs::log_01_each_side_records_its_links_in_its_own_general_log` | – |
| `log_03_refusals_are_recorded_once_and_cut_accept_and_forget_each_once` | LOG-03, LOG-04 | Neutral | – | `e2e/records.rs::log_03_refusals_are_recorded_once_and_cut_accept_and_forget_each_once` | – |
| `log_06_the_hub_monitor_records_link_changes_not_every_dial` | LOG-06 | Neutral | – | `e2e/records.rs::log_06_the_hub_monitor_records_link_changes_not_every_dial` | – |
| `home_11_both_logs_name_each_monitor_of_a_home_by_the_same_eight_digits` | HOME-11, #714, spec #705 | Neutral | – | `e2e/records.rs::home_11_both_logs_name_each_monitor_of_a_home_by_the_same_eight_digits` | – |

Notes: the Unix `log_01` also covers SEC-07 (owner-only logs) and `e2e/records.rs` has LOG-07; neither is in this file. `log_06` allows for Windows taking about two seconds to refuse a loopback dial; it asserts nothing about it.

---

### relay_windows.rs

`crates/climon2-cli/tests/relay_windows.rs`, `#![cfg(windows)]`, 372 lines, **8 tests**. Verdict: mixed: 1 Neutral, 6 Both, 1 helper.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_version_without_a_relay_fails_naming_the_version` | #548 | Neutral | – (`climon2-cli/src/sibling.rs`) | Unix twin `climon2-cli/tests/relay.rs::a_version_without_a_relay_fails_naming_the_version` (`#![cfg(unix)]`) | – |
| `the_relay_listens_and_stops_from_its_menu_under_{windows_terminal,vs_code}` | RLY-01, RLY-03, RLY-02-W (menu stop), WLNK-05 | Both | Platform: no firewall warning on loopback (`crates/climon2-relay/src/windows.rs: firewall_may_block`). Neutral: binds at the start, shows the port, stops with 0, listener closed. | Platform: inline `wlnk_05_only_a_listener_off_loopback_may_be_blocked` (the warning itself is never shown by any test: the file says a non-loopback listener is not started). Neutral: `climon2-relay/tests/relay.rs::the_relay_listens_shows_the_bound_address_and_stops_from_its_menu` (no platform condition); `e2e/relay.rs::installed_relay_and_r_run_the_versions_relay`; `plat-tests/seam_link_socket.rs::a_listener_on_port_zero_reports_the_port_it_was_given` | unit-sized |
| `climon2_interrupter` | – | helper | Joins the relay's console and sends it an event | – | – |
| `console_events_stop_the_relay_with_130_under_{windows_terminal,vs_code}` | RLY-02-W | Both | Platform: `plat/terminal/windows.rs: console_event, Signals::take_break, termination_signal`. Neutral: link closed as Stopping; the log's stop record. | As `rly_02_w` in `pair_windows.rs` | platform half unit-sized |
| `closing_the_console_stops_the_relay_with_129_under_{windows_terminal,vs_code}` | RLY-02-W, WLNK-04 (closed console) | Both | Platform: the handler never returns on a hang-up, so the relay sends the Close before Windows ends it (`plat/terminal/windows.rs: console_event`). Neutral: Close reason and stop record. | Platform: `plat-tests/terminal_windows.rs::a_closed_console_is_a_hang_up_the_program_outlives`. The relay getting its Close out in that time: only here and `pair_windows.rs::rly_02_w…` | whole-product (a real closing console with a link up) |

---

### remote_windows.rs

`crates/climon2-cli/tests/remote_windows.rs`, `#![cfg(windows)]`, 208 lines, **3 tests**. Verdict: all Neutral.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine` | ADV-01, ADV-03, SEL-04 | Neutral | – | `e2e/remote.rs::adv_01_two_relays_sessions_join_the_hub_monitors_list_by_machine` | – |
| `adv_04_only_proof_withdraws_a_session_and_a_reconnect_takes_a_fresh_snapshot` | ADV-04 | Neutral | – | `e2e/remote.rs::adv_04_only_proof_withdraws_a_session_and_a_reconnect_takes_a_fresh_snapshot` | – |
| `adv_05_one_session_id_locally_and_on_two_relays_is_three_rows` | ADV-05 | Neutral | – | `e2e/remote.rs::adv_05_one_session_id_locally_and_on_two_relays_is_three_rows` | – |

Notes: `adv_04` stops a daemon with `SuspendThread` (`support::processes::suspend`) and sleeps 6 s of real time.

---

### revisions_windows.rs

`crates/climon2-cli/tests/revisions_windows.rs`, `#![cfg(windows)]`, 207 lines, **2 tests**. Verdict: mixed: 1 Neutral, 1 Both.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `rev_05_relays_of_other_releases_are_listed_alike` | REV-05 | Neutral | – | `e2e/revisions.rs::rev_05_relays_of_other_releases_are_listed_alike` | – |
| `rev_06_the_relay_serves_each_session_through_its_own_release` | REV-06-W | Both | Platform half: renaming a running release's folder fails with error 32. That is a fact of Windows itself; **no climon2 source proves it** (unsure how to file it). Neutral half: each session served through its own release's library; a missing library is a failed start naming the cause. | Platform: **only here**. Neutral: `e2e/revisions.rs::rev_06_the_relay_serves_each_session_through_its_own_release`; `e2e/streams.rs::str_04_a_library_that_fails_to_load_is_a_failed_start` | whole-product (two installed releases) |

---

### security_windows.rs

`crates/climon2-cli/tests/security_windows.rs`, `#![cfg(windows)]`, 499 lines, **5 tests**. Verdict: mixed: 4 Neutral, 1 Both.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `sto_01_each_side_keeps_its_pairing_in_its_own_files` | STO-01 (Pair) | Neutral | – (file names and fields; privacy comes only from the blanket check) | **no Linux counterpart** at the Pair layer. Contract layer, every platform: `plat-tests/pairing_store.rs::sto01_links_holds_the_three_files_as_plain_owner_only_files`, `sto01_the_next_process_reads_what_was_stored` | – |
| `sec_01_two_links_of_one_pairing_share_no_key_or_ciphertext` | SEC-01 (Pair) | Neutral | – | **no Linux counterpart** at the Pair layer. Link layer: `climon2-link/tests/handshake.rs::sec_01_each_connection_uses_fresh_ephemeral_keys` | – |
| `sec_02_an_altered_unit_ends_the_link_and_the_hub_monitor_redials` | SEC-02 (Pair) | Neutral | – | **no Linux counterpart** at the Pair layer. Link layer: `climon2-link/tests/attacks.rs::sec_02_an_altered_unit_ends_the_link_and_delivers_nothing` (no redial there) | – |
| `sec_06_only_the_pinned_key_links_wherever_the_relay_is` | SEC-06 (Pair) | Neutral | – | **no Linux counterpart** found under this ID at any layer (unsure: a lower test may cover it under another name, e.g. `climon2-monitor/tests/pair.rs`) | – |
| `sec_07_w_a_second_account_opens_nothing_of_either_home` | SEC-07-W | Both | Platform: every open is denied by the private descriptor alone (`plat/private/windows.rs`, `plat/key_storage/windows.rs`, `plat/logging/windows.rs`, `plat/home_lock/windows.rs`). Neutral: a bad opening on the listener gets no byte back (SEC-04, SEC-05). | Platform: `plat-tests/cross_account_windows.rs::a_second_account_is_denied_the_runtime_directory_logs_and_metadata` covers the runtime directory, logs, metadata, `links\` and key files. The hub monitor's `links\status\` folder, status file and lock: **only here**. Neutral: `climon2-relay/tests/relay.rs::sec_05_the_relay_holds_eight_unauthenticated_connections_and_no_more` | platform half unit-sized; needs CI's second account |

Notes: the Unix SEC-07 is inside `e2e/records.rs` (log_01). The four Neutral rows are the acceptance document's Pair layer for those IDs, and on Unix no `e2e` test names them: this Windows file is their only whole-product run.

---

### sessions_windows.rs

`crates/climon2-cli/tests/sessions_windows.rs`, `#![cfg(windows)]`, 558 lines, **4 tests**. Verdict: mixed: 1 Platform, 3 Both.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `a_command_ended_by_terminate_process_reports_1_and_leaves_no_descendant` | Windows form of "killed command", #328 | Platform | Status from the leader's handle (`plat/pty/windows.rs: try_wait, exit_code`); the session job ends what is left (`session_job`, `Hosted::finish`; `crates/climon2-daemon/src/pty/windows.rs: finish`) | `plat-tests/pty_windows.rs::output_ends_with_a_broken_pipe_and_the_leader_reports_its_full_status`, `the_leaders_end_is_known_while_a_background_process_keeps_the_console`, `the_session_job_allows_breakaway_and_kills_what_is_left_on_close`. Unix form: `e2e/packaged.rs::killed_installed_command_returns_137_and_cleans_descendants` | unit-sized |
| `a_client_ended_by_terminate_process_leaves_the_session_to_the_leave_policy` | Windows form of "killed client", #328 | Both | Platform: hang-up closes the console, then after the grace the job ends the child the close did not reach (`plat/pty/windows.rs: Hosted::close, end`; `climon2-daemon/src/pty/windows.rs: hang_up, end_hangup`). Neutral: the daemon's leave policy and the five-second grace. | Platform: `plat-tests/pty_windows.rs::hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status`. Neutral: `e2e/packaged.rs::killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing` | whole-product |
| `a_killed_daemon_is_reported_with_its_logs_its_command_dies_and_list_reclaims_it` | Windows form of "killed daemon", #328 | Both | Platform: the command dies with the job object when the daemon's handle goes (`plat/pty/windows.rs: session_job`); `list` tells the daemon is gone (`plat/process/windows.rs: is_same_daemon`). Neutral: one "lost connection" error naming the log folder, 125, stale session reclaimed. | Platform: `plat-tests/pty_windows.rs::the_session_job_allows_breakaway_and_kills_what_is_left_on_close`; `plat-tests/process_windows.rs::a_gone_process_is_not_the_same_daemon`. Neutral: `e2e/packaged.rs::killed_installed_daemon_reports_logs_and_list_reclaims_stale_session` | whole-product |
| `no_secret_reaches_a_log_and_every_file_and_folder_the_run_made_is_private` | Log privacy; ADR 0003 "Private files and folders", #328 | Both | Platform: every file and folder carries exactly the private descriptor and is no reparse point (`plat/private/windows.rs`, `plat/logging/windows.rs`, `plat/runtime/windows.rs`). Neutral: no secret in any log. | Platform, per call: `plat-tests/private_windows.rs::a_created_file_carries_exactly_the_private_descriptor`, `a_prepared_folder_carries_exactly_the_private_descriptor_and_preparing_again_keeps_it`, `a_general_log_is_a_private_file_in_private_folders`; `plat-tests/runtime_windows.rs::the_runtime_directory_is_the_home_hash_in_c2_under_local_app_data_and_private`. The sweep over everything a real run made: **only here**. Neutral: `e2e/packaged.rs::installed_generic_fixture_preserves_runtime_contract_and_log_privacy` | sweep is whole-product; each fact unit-sized |

Notes: qualification.md already says none of these is the only test of a registered Windows file (owner decision on #328). I agree, except that the whole-run privacy sweep has no closer equal.

---

### shared_home_windows.rs

`crates/climon2-cli/tests/shared_home_windows.rs` with `shared_home_windows/faults.rs` and `shared_home_windows/reconnects.rs`, `#![cfg(windows)]`, 901 + 228 + 134 lines, **13 tests** (10 + 1 + 2). Verdict: mixed: 12 Neutral, 1 Both.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `home_01_two_monitors_of_one_home_each_drive_a_remote_session` | HOME-01 | Neutral | – | `e2e/shared_home.rs` same name | – |
| `home_05_a_refused_stream_awaits_resources_in_its_own_monitor_only` | HOME-05, LIM-09 | Neutral | – | `e2e/shared_home.rs` same name | – |
| `home_06_a_cut_a_hold_and_a_stop_reach_every_monitor_of_the_home`, `home_06_a_forget_on_the_relay_reaches_every_monitor_of_the_home`, `home_06_a_new_pairing_closes_every_link_of_the_home_as_replaced` | HOME-06, STO-03 | Neutral | – | `e2e/shared_home.rs` same names | – |
| `home_06_an_upgrade_restart_closes_every_link_and_every_monitor_links_again` | HOME-06 (with REV-08-W's hand-over) | Both | Platform: the new version's relay holds the home's lock and the listener (`crates/climon2-relay/src/windows.rs: restarted, take_over`; `plat/handover/windows.rs: Handover::replace, take`). Neutral: both links close as restarting; both monitors link again with no PIN. | Platform: `plat-tests/handover_windows.rs::the_new_relay_takes_the_listener_and_the_lock_and_its_status_passes_through`. Neutral: `e2e/shared_home.rs::home_06_an_upgrade_restart_closes_every_link_and_every_monitor_links_again` | whole-product |
| `home_08_a_pairing_outlives_every_monitor_of_its_home`, `home_08_pairing_again_has_every_monitor_of_the_home_redial_at_once` | HOME-08, #786 | Neutral | – | `e2e/shared_home.rs` same names | – |
| `home_09_every_monitor_follows_the_first_one_told_the_relay_forgot_the_home` | HOME-09 | Neutral | – | `e2e/shared_home.rs` same name | – |
| `sto_05_a_dial_under_way_is_abandoned_on_a_disconnect_and_a_forget` | STO-05, #762 | Neutral | – | `e2e/shared_home.rs` same name | – |
| `faults.rs`: `home_02_other_monitors_ending_leave_the_controlling_one_untouched` | HOME-02 (Pair, Fault), #763, #834 | Neutral | – | `e2e/shared_home/faults.rs` same name | – |
| `reconnects.rs`: `sto_05_a_reconnect_has_every_waiting_monitor_dial_at_once`, `sto_05_an_address_edit_abandons_a_dial_under_way_but_no_link` | STO-05, #776, #790 | Neutral | – | `e2e/shared_home/reconnects.rs` same names | – |

Notes: `e2e/shared_home/marked.rs` (HOME-09, a linked monitor keeps its link) has no Windows form. These tests drive time with the hook clock in a test build and use real time against a release zip.

---

### shells_windows.rs

`crates/climon2-cli/tests/shells_windows.rs`, `#![cfg(windows)]`, 262 lines, **2 tests**. Verdict: all Platform.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `windows_powershell_passes_the_shell_subset_as_outer_and_session_shell`, `cmd_passes_the_shell_subset_as_outer_and_session_shell` | Shell subset (qualification.md "Coverage"), WIN-02's status for these shells, #328 | Platform | How each real shell behaves in the session's pseudoconsole and as the outer shell: start and prompt (`plat/pty/windows.rs: Opened::start`, `plat/command/windows.rs`), Ctrl+C (`plat/pty/windows.rs: prepare`), close status `0xC000013A` (`Hosted::close, end`), statuses through the hops | Mechanisms: `plat-tests/pty_windows.rs::ctrl_c_interrupts_the_command_though_this_process_ignored_it`, `hang_up_closes_the_console_then_ends_the_job_with_the_leaders_status`; `plat-tests/command_windows.rs`. With `powershell` and `cmd.exe` themselves: **only here** (and `packaged_windows.rs` WIN-02). No Linux counterpart: these shells do not exist there | whole-product (real shells, outer and inner) |

Notes: the neutral steps inside (detach, reattach restored, `exit 7`) repeat the smoke test with another shell. The value of the file is the two shells, which is a qualification of third-party programs more than of a climon2 source line.

---

### streams_windows.rs

`crates/climon2-cli/tests/streams_windows.rs`, `#![cfg(windows)]`, 491 lines, **7 tests**. Verdict: 6 Neutral, 1 helper.

| Test (or group) | IDs / reference | Kind | Proved by | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one` | STR-01, STR-05, LOG-03 | Neutral | – | `e2e/streams.rs::str_01_the_hub_monitor_drives_a_remote_session_as_a_local_one` | – |
| `str_02_a_reconnect_means_new_instances_and_new_streams` | STR-02 | Neutral | – | `e2e/streams.rs::str_02_a_reconnect_means_new_instances_and_new_streams` | – |
| `str_04_a_library_that_fails_to_load_is_a_failed_start` | STR-04 | Neutral | – (`plat/library/windows.rs`'s failed load is passed through; the row and the cause are the relay's and monitor's) | `e2e/streams.rs::str_04_a_library_that_fails_to_load_is_a_failed_start` | – |
| `str_06_a_local_client_always_takes_a_remote_session_back` | STR-06 (Pair, Fault) | Neutral | – | `e2e/streams.rs::str_06_a_local_client_always_takes_a_remote_session_back` | – |
| `base64_is_the_standard_alphabet_with_padding` | – | helper | Tests the file's own `base64` function | – | – |
| `str_07_a_remote_copy_is_announced_and_pulled_only_on_the_copy_key`, `str_07_a_copy_made_during_a_link_gap_is_announced_when_the_link_returns` | STR-07, ADR 0023 | Neutral | – | `e2e/clipboard_link.rs` same names | – |

---

### upgrade_windows.rs

`crates/climon2-cli/tests/upgrade_windows.rs`, `#![cfg(windows)]`, 391 lines, **8 tests**. Verdict: mixed: 3 Neutral, 2 Both, 2 Platform, 1 helper.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test, or Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `rev_08_w_the_relay_restarts_into_the_new_version_and_relinks_without_a_pin` | REV-08-W, LOG-03, #551 | Both | Platform: the listener and the home's lock are handed to a new process, the port is the same, the old relay waits and ends with the new one's status (`crates/climon2-relay/src/windows.rs: restarted, handed, take_over`; `plat/handover/windows.rs: Handover::replace, take, waited`). Neutral: link closes as restarting, relinks with no PIN, a second relay is refused, the log's records. | Platform: `plat-tests/handover_windows.rs::the_new_relay_takes_the_listener_and_the_lock_and_its_status_passes_through`; inline `rev_08_w_the_hand_over_is_found_by_its_name_in_any_case`; inline tests of `handover/windows.rs`. Neutral: `e2e/upgrade.rs::rev_08_the_relay_restarts_into_the_new_version_and_relinks_without_a_pin` | whole-product; hand-over itself unit-sized |
| `rev_08_w_a_live_invitation_holds_the_restart_until_it_ends` | REV-08-W (X17, RT9) | Neutral | – | `e2e/upgrade.rs::rev_08_a_live_invitation_holds_the_restart_until_it_ends` | – |
| `rev_08_w_a_hold_survives_the_restart` | REV-08-W (RT14, U9) | Neutral | – | `e2e/upgrade.rs::rev_08_a_hold_survives_the_restart` | – |
| `rev_08_w_a_new_version_that_fails_to_start_shows_its_error_and_nothing_falls_back` | REV-08-W (X19) | Both | Platform: the old relay ends with the failed new one's status, 125 (`plat/handover/windows.rs: Handover::replace`). Neutral: the error is shown and nothing falls back. | Platform: `plat-tests/handover_windows.rs::the_new_relay_takes_the_listener_and_the_lock_and_its_status_passes_through`. Neutral: `e2e/upgrade.rs::rev_08_a_new_version_that_fails_to_start_shows_its_error_and_nothing_falls_back` | whole-product |
| `climon2_interrupter` | – | helper | – | – | – |
| `rev_08_w_a_console_event_stops_the_new_relay_and_the_old_one_passes_it_through` | REV-08-W, lifecycle.md "waiting parents", #551 | Platform | The waiting old relay leaves Ctrl+C and Ctrl+Break to its child and passes 130 on (`plat/handover/windows.rs: Handover::replace` → `plat/handoff/windows.rs: wait_through_console_events, console_event`) | `plat-tests/handoff_windows.rs::ctrl_c_and_ctrl_break_reach_the_child_not_the_waiter` proves the shared handler for `handoff::replace`. Through `Handover::replace`: **only here** (unsure whether the handoff test is accepted as covering it) | whole-product (two relays, one console) |
| `rev_08_w_closing_the_console_ends_both_relays` | REV-08-W, lifecycle.md "waiting parents" | Platform | On close the new relay stops with 129 and the old one waits at most three seconds (`plat/handoff/windows.rs: console_event, CLOSE_WAIT`; `plat/terminal/windows.rs: console_event`) | `plat-tests/handoff_windows.rs::on_close_the_waiter_exits_with_the_childs_status`, `on_close_the_waiter_gives_up_after_three_seconds`; `plat-tests/terminal_windows.rs::a_closed_console_is_a_hang_up_the_program_outlives`. Through `Handover::replace`: only here | whole-product |
| `loss_02_the_upgrade_restart_leaves_each_session_to_its_succession` | LOSS-02 (upgrade restart), AUTH-04 | Neutral | – | **no Linux counterpart** at the Pair layer (`e2e/loss.rs::loss_02_every_ending_leaves_each_session_to_its_succession` covers a lost link and a stopping hub monitor, not the restart). Relay unit test, every platform: `climon2-relay/src/links.rs` inline `rev_08_a_restart_closes_the_link_leaves_every_client_and_keeps_the_listener` | – |

Notes: `e2e/upgrade.rs::issue1256_an_upgrade_restart_starts_from_the_users_descriptor_limit` has no Windows form.

---

### config.rs

`crates/climon2-cli/tests/config.rs`, **no `#![cfg]`**, 234 lines, **10 tests**. Verdict: all Neutral. Inner `cfg` on a platform: **none**.

| Test (or group) | IDs / reference | Kind | Proved by | Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `config_and_c_show_the_file_whoever_owns_the_home`, `the_options_and_a_path_narrow_the_view`, `a_path_that_is_no_setting_exits_125_with_a_suggestion`, `defaults_with_changed_is_a_usage_error`, `with_no_climon2_home_it_works_and_creates_nothing`, `a_file_with_a_mistake_is_shown_marked_and_exits_125`, `a_file_only_the_terminal_model_check_refuses_names_the_monitor`, `a_file_that_is_not_toml_prints_two_lines_and_exits_125`, `json_is_one_object_for_programs`, `help_lists_config` | #1055 | Neutral | – | The same test: this file runs on Linux | – |

---

### config_set.rs

`crates/climon2-cli/tests/config_set.rs`, **no `#![cfg]`**, 492 lines, **16 tests**, 15 of them on Windows. Verdict: all Neutral on Windows.

Inner `cfg` on a platform:

- line 246/248: `fn link` uses `std::os::unix::fs::symlink` under `#[cfg(unix)]` and `std::os::windows::fs::symlink_file` under `#[cfg(windows)]` (helper only).
- line 282: `#[cfg(unix)]` on the whole test `the_file_keeps_its_permissions` (Unix modes; does not run on Windows).
- line 387: `#[cfg(unix)]` block inside `with_no_home_set_creates_the_home_and_a_small_file_and_no_owner_record` asserting modes `0o700` and `0o600`.
- lines 411 and 421: `#[cfg(unix)]` inside `in_a_home_with_no_file_set_creates_only_the_file` (sets the home to `0o755`, asserts `(0o755, 0o600)`).

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `set_changes_only_the_value_whoever_owns_the_home`, `unset_removes_the_line_and_reports_a_setting_the_file_does_not_set`, `each_refusal_exits_125_and_leaves_the_bytes_and_the_time`, `a_ceiling_too_low_for_one_session_is_refused_as_the_monitor_refuses_it`, `set_repairs_an_invalid_file_and_says_what_is_still_wrong`, `a_value_that_fits_because_a_limit_gives_way_names_the_limit`, `a_config_toml_that_cannot_be_read_is_refused`, `with_no_home_unset_and_a_refused_set_create_nothing`, `on_a_saved_defaults_view_set_adds_one_line_below_the_commented_one`, `the_verbs_take_exactly_their_words` | #1058, #1059 | Neutral | – | The same test | – |
| `a_symbolic_link_is_followed_and_kept`, `a_link_to_a_file_that_is_not_there_is_refused_and_kept` | #1058 | Neutral | – (`climon2-cli/src/config/change.rs`; needs the right to make symbolic links on Windows) | The same test | – |
| `a_file_the_user_may_not_write_is_refused_and_left` | #1058, #1259 | Neutral | – (on Windows it passes through `plat/patience/windows.rs`'s one-second wait, cut short by the `CLIMON2_KEY_FILE_REFUSED` hook) | The same test. The wait's own tests: inline in `plat/patience/windows.rs`, `plat-tests/key_storage_windows.rs::wlnk02_*` | – |
| `with_no_home_set_creates_the_home_and_a_small_file_and_no_owner_record`, `in_a_home_with_no_file_set_creates_only_the_file` | #1059 | Neutral on Windows | The privacy assertions are `#[cfg(unix)]` only. On Windows nothing here checks that the new home or file is private. | The same test (which on Unix is Both: modes come from `plat/private.rs: mod unix`). Windows privacy of `private::private_directory` and `create_private_file`: `plat-tests/private_windows.rs` | – |
| `the_file_keeps_its_permissions` | #1058 | not run on Windows (`#[cfg(unix)]`) | – | – | – |

---

### enclosing.rs

`crates/climon2-cli/tests/enclosing.rs`, **no `#![cfg]`**, 207 lines, **5 tests**: 2 shared, 2 in `#[cfg(unix)] mod native`, 1 in `#[cfg(windows)] mod native`. On Windows 3 run. Verdict: all Platform.

Inner `cfg` on a platform:

- line 50: `#[cfg(unix)] mod native` with `Other` (a pty of its own), `is_inside`, and the tests `a_terminal_is_a_processs_own_by_controlling_it_or_showing_its_output` and `a_terminal_with_the_number_of_an_ended_sessions_is_not_that_sessions`. It uses `climon2_platform::process::Terminal`, `climon2_platform::pty::allocation`, `libc::setsid` and `TIOCSCTTY`.
- line 166: `#[cfg(windows)] mod native` with `Other` (a `cmd.exe` on a console of its own) and the test `a_process_with_the_pid_of_an_ended_daemon_is_not_that_daemon`. It uses `climon2_platform::process::start_time`.

| Test (or group) | IDs / reference | Kind | Proved by (source file: item) | Closer test | Size |
| --- | --- | --- | --- | --- | --- |
| `a_process_on_the_sessions_terminal_is_inside_it`, `a_process_on_another_terminal_is_outside_the_session_it_names` (shared) | #681 | Platform | On Windows `plat/enclosing/windows.rs: is_on, attached, children` (console process list); seam `plat/enclosing.rs: within, is_own` | Inline tests in `enclosing/windows.rs` cover reading the lists (`a_list_of_any_length_is_read_whole`, `only_a_missing_console_lists_no_process`, `only_the_end_of_the_list_ends_it_well`), not `is_on` on a real console: **only here** | unit-sized (the CLI alone on a pseudoconsole; could call `enclosing::within`) |
| `native::a_process_with_the_pid_of_an_ended_daemon_is_not_that_daemon` (Windows only) | #681 | Platform | `plat/enclosing.rs: is_own` with `plat/enclosing/windows.rs: started` → `plat/process/windows.rs: start_time` | `plat-tests/process_windows.rs::a_daemon_is_the_same_only_with_its_pid_and_its_creation_time` proves the creation-time check for `is_same_daemon`; for `enclosing`: **only here** | unit-sized |
| `native::a_terminal_is_a_processs_own_by_controlling_it_or_showing_its_output`, `native::a_terminal_with_the_number_of_an_ended_sessions_is_not_that_sessions` | #681 | not run on Windows (`#[cfg(unix)]`) | – | – | – |

Notes: this file is in effect the contract suite of the `enclosing` seam, written through the CLI. There is no `enclosing` test file in `plat-tests/`.

---

### owner.rs

`crates/climon2-cli/tests/owner.rs`, **no `#![cfg]`**, 442 lines, **9 tests**, 8 of them on Windows. Verdict: all Neutral on Windows.

Inner `cfg` on a platform:

- line 22: `#[cfg(windows)]` in `fn cli`: sets `LOCALAPPDATA` to a short folder (`climon2_test_term::local_app_data`).
- lines 263/265: symlink made with `std::os::unix::fs::symlink` (`#[cfg(unix)]`) or `std::os::windows::fs::symlink_file` (`#[cfg(windows)]`) in `issue133_home_release_removes_a_bad_or_linked_record_itself`.
- line 296: `#[cfg(unix)]` in the helper `session`: sets `sessions` to mode `0o700`.
- line 413: `#[cfg(unix)]` on the whole test `issue133_home_release_is_refused_while_sessions_run_here` (uses `climon2_test_term::hello_peer` on a Unix socket; does not run on Windows).

| Test (or group) | IDs / reference | Kind | Proved by | Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `issue133_a_home_another_host_owns_is_refused_before_anything_else`, `issue482_only_the_host_that_owns_a_home_deletes_its_old_logs`, `issue133_the_first_command_claims_the_home_for_this_host`, `issue133_home_shows_the_owner_and_whether_this_host_is_it`, `issue133_home_release_removes_any_owner_so_the_next_command_claims_the_home`, `issue133_home_release_removes_a_bad_or_linked_record_itself`, `issue133_a_non_owner_releases_a_home_with_sessions_only_with_force` | #133, #482, ADR 0014 | Neutral | – (`plat/owner.rs` has no platform condition; `plat/origin/windows.rs` only supplies "this host") | The same test | – |
| `issue133_the_owner_releases_only_once_its_sessions_have_ended` | #133 | Neutral | – (liveness passes through `plat/process/windows.rs: is_same_daemon` and a refusing socket from `runtime::bind`; the same assertions hold on Linux) | The same test. Liveness on Windows: `plat-tests/process_windows.rs` | – |
| `issue133_home_release_is_refused_while_sessions_run_here` | #133 | not run on Windows (`#[cfg(unix)]`) | – | – | – |

Notes: the helper `session` calls `climon2_platform::process::{start_time, linux_identity}` and `climon2_platform::runtime::bind` directly.

---

### scaffold.rs

`crates/climon2-cli/tests/scaffold.rs`, **no `#![cfg]`**, 115 lines, **4 tests**. Verdict: all Neutral. Inner `cfg` on a platform: **none**.

| Test (or group) | IDs / reference | Kind | Proved by | Linux counterpart | Size |
| --- | --- | --- | --- | --- | --- |
| `missing_command_is_usage_error`, `a_usage_error_names_the_problem_and_the_command_usage`, `help_before_execs_command_is_an_unknown_option`, `help_and_version_print_exact_presentation_without_home` | #17 | Neutral | – | The same test | – |

---

## Summary

### Counts (tests that run on Windows: 147)

| File | Tests | Neutral | Both | Platform | helper |
| --- | --- | --- | --- | --- | --- |
| monitor_links_windows.rs | 19 | 17 | 0 | 2 | 0 |
| monitor_windows.rs | 11 | 3 | 8 | 0 | 0 |
| packaged_windows.rs | 12 | 0 | 7 | 5 | 0 |
| pair_windows.rs | 9 | 6 | 2 | 0 | 1 |
| records_windows.rs | 4 | 4 | 0 | 0 | 0 |
| relay_windows.rs | 8 | 1 | 6 | 0 | 1 |
| remote_windows.rs | 3 | 3 | 0 | 0 | 0 |
| revisions_windows.rs | 2 | 1 | 1 | 0 | 0 |
| security_windows.rs | 5 | 4 | 1 | 0 | 0 |
| sessions_windows.rs | 4 | 0 | 3 | 1 | 0 |
| shared_home_windows.rs (+2 files) | 13 | 12 | 1 | 0 | 0 |
| shells_windows.rs | 2 | 0 | 0 | 2 | 0 |
| streams_windows.rs | 7 | 6 | 0 | 0 | 1 |
| upgrade_windows.rs | 8 | 3 | 2 | 2 | 1 |
| config.rs | 10 | 10 | 0 | 0 | 0 |
| config_set.rs | 15 (+1 Unix-only) | 15 | 0 | 0 | 0 |
| enclosing.rs | 3 (+2 Unix-only) | 0 | 0 | 3 | 0 |
| owner.rs | 8 (+1 Unix-only) | 8 | 0 | 0 | 0 |
| scaffold.rs | 4 | 4 | 0 | 0 | 0 |
| **Total** | **147** | **97** | **31** | **15** | **4** |

The `grep -c '#\[test\]'` count for `monitor_links_windows.rs` is 5; the macro makes 16 more.

### Platform facts proved only here (need a new unit test before the acceptance test can leave the Windows runner)

1. **Job breakaway of the session daemon** (`plat/daemon/windows.rs: spawn, flags, in_job, refused`; WIN-03). No inline test and no Windows test file for the `daemon` seam. Only `packaged_windows.rs` (3 tests) and `exec_windows.rs::a_daemon_that_cannot_leave_the_clis_job_is_ended_and_exec_exits_125`.
2. **A real Ctrl+C or Ctrl+Break ends a prompting process with 130** (`plat/terminal/windows.rs: end_on_interrupt, interrupted`). Inline tests check only that the handler is added. Only `monitor_links_windows.rs` PAIR-09 (2 tests) and `pair_windows.rs::pair_07…`.
3. **`enclosing` on a real console** (`plat/enclosing/windows.rs: is_on`; and `is_own` telling a reused PID by its creation time). Only `climon2-cli/tests/enclosing.rs` (3 tests) and the self-attach test in `packaged_windows.rs`.
4. **A console host that stops reading** (`plat/terminal/windows.rs: Bridged::queue, write_console, ScreenOutput`; LIM-06 on Windows). Only `monitor_windows.rs::a_host_that_stops_reading_recovers_once_it_reads_again_under_windows_terminal`.
5. **`links\status\` (folder, status file, lock) denied to a second account** (SEC-07-W). `cross_account_windows.rs` covers the rest. Only `security_windows.rs::sec_07_w…`.
6. **Every file and folder a real run makes is private and no reparse point** (the sweep; each creating call has its own test). Only `sessions_windows.rs::no_secret_reaches_a_log…`.
7. **The waiting old relay through `Handover::replace`** under console events and a closed console (REV-08-W). The same handler is tested for `handoff::replace`; through the hand-over only `upgrade_windows.rs` (2 tests). Unsure whether that counts as covered.
8. **Per-shell facts**: `pwsh`, `powershell` and `cmd.exe` each end with `0xC000013A` on close, and the shell subset (WIN-02, shell subset). Only `packaged_windows.rs::kill_ends_every_attached_client…` and `shells_windows.rs` (2). These qualify other programs; a unit test of climon2 cannot replace them.
9. **Windows refuses to move a running release's folder (error 32)** (REV-06-W). A fact of Windows, proved by no climon2 source; only `revisions_windows.rs::rev_06…`.
10. Whole chains whose hops each have a closer test, but the chain only here: full-width statuses through four programs (WIN-10), Ctrl+Break from the client to the session's program (WIN-09), the relay's Close sent before a closing console ends it (RLY-02-W, WLNK-04), closing the console of launcher + CLI + monitor.

### Neutral tests with no Linux counterpart (would lose their only whole-product run)

- `security_windows.rs::sto_01_each_side_keeps_its_pairing_in_its_own_files` (STO-01, Pair). Contract layer exists in `plat-tests/pairing_store.rs`.
- `security_windows.rs::sec_01_two_links_of_one_pairing_share_no_key_or_ciphertext` (SEC-01, Pair). Link layer exists.
- `security_windows.rs::sec_02_an_altered_unit_ends_the_link_and_the_hub_monitor_redials` (SEC-02, Pair). Link layer exists, without the redial.
- `security_windows.rs::sec_06_only_the_pinned_key_links_wherever_the_relay_is` (SEC-06, Pair). No other test names SEC-06.
- `upgrade_windows.rs::loss_02_the_upgrade_restart_leaves_each_session_to_its_succession` (LOSS-02's restart case). Only a relay unit test on other platforms.
- The neutral half of `pair_windows.rs::pair_07…` (PAIR-07, Pair). Link layer exists in `climon2-link/tests/pairing.rs`.

For the five files without a platform condition, the Linux counterpart of each Neutral test is the same test, which runs on Linux already.

### Where my verdict differs from qualification.md

- It lists `RLY-02-W`, `REV-06-W`, `REV-08-W`, `SEC-07-W` and `WLNK-nn` as Windows's own among the link scenarios, and treats the rest as shared. I agree, with two additions: the 130 on Ctrl+C at the PIN prompt (PAIR-09, PAIR-07) is Windows's own code (`end_on_interrupt`), and HOME-06's upgrade restart goes through the REV-08-W hand-over.
- It presents the monitor's Windows scenarios as one Windows set. I find the toast and attention pair and the stalled library load Neutral, with Unix counterparts in `e2e/monitor.rs`.
- It says nested sessions and self-attach "keep their Unix intent". True, but each also asserts a Windows-only fact (no job; the console's process list), so I filed them as Both.
- It says the four STO/SEC Pair scenarios' other layers are proven by the crates' own tests on every platform. That holds, but their Pair layer has no Unix `e2e` test, so Windows is today their only Pair run.
- It says the killed-process and log-privacy tests are not the only test of any registered Windows file. I agree; only the whole-run privacy sweep has no equal.

### Could not decide

- `pair_10_a_console_is_prompted_and_echoes_the_typing_under_windows_terminal`: filed Neutral. The echo is the console's default line input, which no climon2 source sets; if it must stay a checked Windows fact it is "only here".
- `rev_06…` platform half (error 32): an operating-system fact with no climon2 source. Filed Both, "only here".
- `shells_windows.rs`: filed Platform, whole-product. It could also be read as Both, since most of its steps are the smoke test's neutral steps with another shell.
- `a_host_that_stops_reading…`, `opens_lists_switches…`, `resizing…`: filed Both. The Unix counterparts assert the same intent through the Unix bodies; the Windows-only part is the console input and output code.
- `sec_06`: I found no lower-layer test under that ID; one may exist under another name.
- Whether `plat-tests/handoff_windows.rs` is accepted as the closer test for the launcher's own copy of the hand-off (`crates/climon2-launcher/src/handoff/windows.rs`), which is outside `climon2-platform` and outside the brief's list of native files. I did not read `climon2-launcher/tests/windows.rs` in detail.
