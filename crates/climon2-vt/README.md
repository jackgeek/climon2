# climon2-vt

The session daemon's virtual terminal (ADR 0007): a pure, platform-neutral,
infallible adapter around unchanged `alacritty_terminal` 0.26.0, and the
allocation-bounded `Model` a monitor keeps for each session, with the
read-only views it paints from. No I/O, no `cfg(target_os)`, and no Alacritty
type in the public API. Only `climon2-daemon` and `climon2-monitor` may depend
on it (ADR 0004). The monitor keeps a `Model` for each session it shows
(#108), uses `Presentation` for the documented normal-shell baseline in its
release and, at startup, `Model::mandatory` at `Geometry::LARGEST`, to check
that its limits hold one session's model (#167).

The [#63 terminal contract](../../docs/for-humans/protocol/terminal-integration.md) has
the monitor paint each session with Ratatui from
[read-only views](#read-only-views) of its model (#83). They are Rust types,
not a native cross-release cell schema; the monitor paints its selected
session from them (#108). The daemon remains the sole query authority; the
monitor never forwards parser replies or session bytes directly to its host.

**Implemented ([#89](https://github.com/jackgeek/climon2/issues/89)):** the
canonical restoration (`Vt::canonical`) that the session daemon serializes
for monitor-mode connections at the effective session geometry. Ordinary
host Direct/Derived presentation below is unchanged.

## Public boundaries

- `Geometry::for_host(cols, rows)`: the controller's host size clamped to
  2..=500 columns and 1..=200 rows; `None` for a zero dimension (callers keep
  their previous size or the 80x24 fallback). `Geometry::LARGEST`, 500x200, is
  what every larger host is clamped to. `push_bound()` is the most rows
  one engine step can push into history; the engine keeps twice that as
  counting headroom beyond `max_history_rows`.
- `Vt::new(geometry, VtConfig { max_history_rows, default_title, clipboard_bytes })`.
  `clipboard_bytes` is the largest clipboard copy, in bytes, whose OSC 52
  write is observed whole (ADR 0023): the session daemon passes its
  session's limit.
- `Vt::feed(bytes, now) -> Fed { live, replies, dropped, titles, focus_enabled }`: the front filter
  holds partial tokens across reads (4096-byte body cap, or
  `clipboard_body(clipboard_bytes)`, the base64 length of the largest copy
  and 4,096 bytes more, for an OSC 52 write; oversized tokens are dropped and only
  counted), feeds complete tokens to the engine in steps of
  at most 64 bytes, and applies the live output policy: write `replies` to
  the PTY; `live` is the filtered output for a Direct controller (queries,
  host-dependent requests, keyboard negotiation, OSC 52, OSC 8 and every
  other OSC/DCS/SOS/PM/APC stripped; titles re-encoded; `CSI ? 47/1047`
  removed because the engine implements only 1049). A token is classified
  by the sequence vte dispatches, whatever C0 controls vte executes before
  its introducer (CAN and SUB cancel the sequence instead, and ESC restarts
  it), and the controls vte executes in a stripped or rewritten token still
  reach the host, in order. `titles` lists each change of the application's
  own title in order, one per change even within one read, by value: `None`
  is unset (the default title shows, including after `ESC c`), and an
  unchanged title is not listed again. The body cap ignores a title longer than
  4,096 bytes; an OSC 0/2 title's `0;` or `2;` does not count against it. `focus_enabled` says a token of this feed turned focus
  reporting (mode 1004) on and it is still on, however the tokens were split
  across reads.
- `Vt::feed_observed(bytes, now, observe) -> Fed`: `Vt::feed`, calling
  `observe(&vt, signal, &mut replies)` for each `Signal` in stream order once
  the engine executed it, so `vt` shows the terminal as of that point: every
  OSC string (`Signal::Osc { body, length }`, the body between `ESC ]` and its
  BEL or ST terminator, real or implied by CAN, SUB or an interrupting
  escape, and the whole sequence's length) and every full reset
  (`Signal::FullReset`, `ESC c`). Oversized and split sequences are observed
  as the engine receives them: never, and once complete. What `observe`
  appends to `replies` reaches the program in order with the engine's own
  replies. The session daemon interprets OSC 7501 and OSC 133 this way
  (#92), and OSC 52 clipboard writes (#476); the strings stay stripped from
  `live`. An OSC 52 write past `clipboard_body` whose data stayed valid
  base64 (`token::Base64`, checked as it streams) is observed as
  `Signal::ClipboardOverflow { selection }`, never reaching the engine.
- `Vt::application_title()`: the application's current title, `None` while
  unset; the session daemon reports it as inert core metadata.
- `Vt::viewport_characters()`: the active screen's characters, every cell of each line
  (a cell's character, then its zero-width characters) with lines separated
  by a line feed. Rendition, the cursor, history and which screen is active
  are not part of it, so the session daemon's activity samples compare what
  the screen says, not how it says it.
- `Vt::sync_pending(now)` / `Vt::tick(now)`: the first-begin synchronized
  update latch (150 ms). Take no snapshot and derive nothing while pending;
  when `tick` returns true, commit `Presentation::end_sync()` for hosts that
  still have an update open.
- `Vt::resize(geometry)`: equal geometry is a no-op.
- `Vt::bracketed_paste()`: the application's mode 2004, for paste cleanup.
- `Vt::focus_reporting()`: the application's mode 1004, for the daemon's
  revision-1 Focus reports.
- `Presentation::new(host_cols, host_rows)`: one per attachment, owned by the
  daemon. Every byte string returned for it (`grant`, `produce`, `derive`,
  `present`, `end_sync`, `release`) must be committed; committed Direct live
  output must be reported with `Vt::commit_live(&mut presentation, bytes)`
  after feeding that output. `mode()` is Direct or Derived.
- `Vt::grant(&mut presentation) -> (phase A, Restoration)` takes the
  snapshot point; `Vt::produce(&mut restoration, &mut presentation, budget)
  -> Chunk { bytes, done }` yields whole history rows up to about `budget`
  bytes, then the screen suffix. Commit Restoration complete after the `done`
  chunk.
- `Vt::canonical(&mut presentation) -> (phase A, Restoration)` takes the
  snapshot point of a canonical restoration, produced the same way: the
  session at its own geometry for a fresh terminal of exactly that size,
  whatever host `presentation` described. Phase A is only the prologue (whose
  scroll-region reset homes the cursor) and any truncation notice, history
  rows are printed from the top of the fresh screen, and C1 scrolls off
  exactly the lines printed (a wrapped notice counts as the rows it wraps
  onto), so the fresh terminal's history is exactly the retained rows. No
  host content is preserved and no byte depends on a host's size.
  `presentation` becomes a fresh Direct record of a host of the session
  geometry, so live output for it stays Direct; a monitor-mode connection
  parses each restoration into a fresh model.
- `Vt::derive(&mut presentation)`: the live update for a Derived controller
  after Restoration complete; empty when nothing changed.
- `Vt::present(&mut presentation, host_cols, host_rows)`: after a ready
  controller's resize, the repaint (or nothing, Direct to Direct) that must
  precede further live output.
- `Presentation::release()`: the normal-shell baseline, leaving the alternate
  screen only if this attachment entered it, then restoring the normal-screen
  cursor from this attachment's committed presentation. Resetting the scroll
  region and origin mode can home the cursor, so release ends with absolute
  positioning, not a cursor save/restore that could reinstate application modes.
- `token::Tokenizer`: the front filter's tokenizer, public for differential
  testing against vte. `Tokenizer::clipboard(bytes)` is the session daemon's,
  which holds the OSC 52 write of a copy of up to `bytes` bytes, a body of
  up to `clipboard_body(bytes)`; monitor models use
  `Tokenizer::new()` and keep the 4096-byte bound for every token.

## Monitor models

`Model` is a monitor's copy of one session's terminal, bounded by allocation
(ADR 0007, LIM-03). It never answers queries and never resizes or reflows in
place.

- `Parser::new()` is vte's parser, one per monitor, shared by all of its
  models (#166). It allocates vte's 2 MiB synchronized-update buffer,
  `Parser::BYTES`, which the monitor counts once beside its models'
  footprints. A model takes only complete tokens from it, so nothing one
  model was fed reaches another: each model repeats its own preceding
  character for `CSI n b` (the controls vte executes in the sequence, then
  the character), and a UTF-8 sequence cut off by an escape prints its
  replacement character in its own model.
- `Model::new(geometry, Limits { bytes, history_rows, history_bytes })` admits a blank model
  only if its mandatory allocation fits `bytes`: the engine for that geometry
  and a 32 KiB reserve for what the front filter and the engine hold
  briefly. Otherwise it returns `Rejected { needed, limit }`. A model that
  keeps history admits its first 1000-row chunk, which holds the protected
  newest page, only when its normal screen first scrolls (below).
  `Model::mandatory(geometry, history_rows)` is what a model must be able to
  hold, by part, `Mandatory { current_model, recent_page }`: at 500x200, a
  4,850,887-byte current model, which `Model::new` admits, and a
  12,115,200-byte first chunk, admitted at the first scroll (none without
  history). The monitor checks its limits against them, with `Parser::BYTES`
  once in the aggregate budget, at startup (#167, #166).
- `Model::feed(&mut parser, bytes)` applies terminal bytes token by token. Only what the
  live output policy forwards to a Direct controller reaches the engine; a
  stripped token leaves only the C0 controls vte executes in it. Each token's
  worst-case growth is charged, from the policy's own vte parse, before the
  engine sees it (72 bytes per combining mark, 56 per cell printed under an
  underline colour, three cells per wide character, and for `CSI n b` the `n`
  vte parses times the worst character). When the charge would exceed
  `bytes`, the active screen is measured first; then history yields, oldest
  chunk first and never the first chunk: the current model's while a
  restoration is staged, then the updated model's own. A token that still
  does not fit is rejected with the rest of the update, and the model refuses
  output until a staged restoration is applied.
- History grows in the engine's 1000-row chunks. The first is admitted
  before the first token that could push a normal-screen row into history,
  judged before the token from the cursor, the scroll region (mirrored from
  DECSTBM, `ESC c` and DECCOLM, since the engine keeps it private) and vte's parse of
  the token: a line feed, index or next line leaving the bottom row of a
  region that starts at the top row, a character printed in the last column
  of that row, a repeat or line feeds inside a sequence that could reach it,
  `CSI S` in such a region, `CSI M` on the top row, and `CSI 2 J`. While the
  chunk waits, text is fed in pieces that cannot reach that bottom row, then
  a character at a time on it. If the first chunk does not fit once history
  beside a staged restoration has yielded, the token is rejected like any
  other, keeping the page. The judgement is an upper bound: the chunk can be
  admitted a token early (a character printed in the last column that does
  not wrap), never late. Before a token that could
  fill the current limit, every chunk it could fill is admitted while the
  next one fits (a token pushes at most a row per byte and per repetition, or
  a screenful, so one long repeat or released run of line feeds can fill
  several); beyond the chunks that fit, the oldest rows are discarded and the
  update is still accepted, and the history view reports
  [truncation](#read-only-views). A discarded chunk's
  rows and cell data are released at once, on either screen, and a chunk
  admitted but not yet filled yields without losing a row.
  `Model::shorten_history()` discards the oldest chunk the same way for the
  monitor's pressure policy across sessions (#119), and returns false once
  only the first chunk is left. `Model::history()` shows at most
  `history_rows` rows.
- `history_bytes` bounds what history, with the cells' extra data, may take
  within `bytes` (#2485). A chunk that would pass it is not admitted, except
  the first, and the oldest rows are discarded instead. It holds for a staged
  restoration as it is fed, and the current model's history yields, down to
  its first chunk, until both are within it together.
- `Model::stage(geometry)` starts a restoration in a separate model, admitted
  only if it fits beside the current one once that model's oldest history
  has yielded; later `feed` calls build it, and the current model's history
  keeps yielding to it. `Model::apply()` replaces the current model and
  history whole; `Model::discard()` abandons it. A new effective geometry
  arrives this way: the owner decided that a monitor-mode geometry change is
  always followed by a restoration at that geometry (ADR 0007), a wire
  amendment that #89 made.
- `Model::restoration(budget) -> Result<Redraw { bytes, older_omitted },
  ScreenTooLarge { needed, budget }>` serializes the current model as a
  canonical restoration (#1316): bytes that redraw its screens, both cursors
  (a pending wrap included), every mode and cursor style, and its history in
  a fresh terminal of its geometry, as `Vt::canonical` does for the session
  daemon, made from the model alone. The screen, cursors and modes are
  counted first and must fit `budget` alone, or nothing is returned and
  `needed` says what they take. Then history is counted from the newest row
  back and cut at a whole row; the bytes still print it oldest first, from
  the top of the fresh terminal, before the screen. `older_omitted` says the
  budget left rows out or the model had already discarded older ones; no
  truncation notice is printed in the bytes. A staged restoration is not
  read. Nothing the model paints changes (E1 aside, below). A sequence or
  character the model was fed only the beginning of (a Display can end inside
  one) ends the bytes and counts with the screen, so the bytes the model is
  fed next continue a fresh terminal fed the restoration too (#1317). What
  paints nothing itself but decides what later output paints, the scroll
  region, tab stops, character sets and the character `CSI n b` repeats, is
  restored and counted with the screen too, as in the session daemon's
  restorations (#1892): about 4 KiB at most, for a tab stop in every
  column of the widest model. All of it is fixed sequences with numbers of
  the screen's size, that one printed character and its cell's rendition.
  [Limitations](#limitations) lists what is left out.
- `Model::footprint()` is the allocation capacity charged against `bytes`, the
  engine's allocation plus `Model::RESERVE` and growth charges;
  `Model::screen()` and `Model::history()` are text views of the current model,
  and `Model::view()` its [read-only views](#read-only-views).

## Read-only views

`Model::view()` borrows the current model for one frame as a `view::View`; the
model cannot change while it is held. Every type is climon2's own:
`xtask/tests/vt_interface.rs` parses this crate's sources and fails if a
public item, in any module, or a trait impl of a public type names an engine
type, whether by path, through a `use` or re-export, or through a crate type
alias of one; a glob import of the engine fails it too. It reads source
only, so items a macro generates are not checked.

- `View::screen()` is `Screen::Normal { rows, history }` or, after
  `CSI ? 1049 h`, `Screen::Alternate { rows }`, which keeps no history.
  `Rows` has `len()`, `is_empty()`, `get(index)` and `iter()`, top row first;
  `Row::cells()` yields one `Cell` per column.
- `Cell { content, foreground, background, underline, rendition }`. `content`
  is `Content::Narrow(Glyph)`, `Content::Wide(Glyph)`, which covers the next
  column too, or `Content::Spacer`, that next column, with nothing of its own
  to draw. A `Glyph` is a character and the combining marks printed after it;
  a blank cell holds a space, and so does the cell where a tab began. A
  `Colour` is `Default`, one of the 16 `Ansi` colours, `Indexed(n)` from the
  256-colour palette or `Rgb(r, g, b)`; `underline` is SGR 58's colour, and
  `Default` draws underlines in the foreground colour. `Rendition` has bold,
  dim, italic, one `Underline` style (single, double, curly, dotted, dashed),
  inverse, hidden and strikeout.
- `View::cursor()` is `Cursor { row, column, visible, shape, blinking }`,
  counted from 0 on the active screen; after a character is printed in the
  last column the cursor stays there. DECSCUSR's `CursorShape` is `Block`,
  `Underline` or `Bar`, blinking for odd `Ps`, or `Default`, the host's own
  shape (`CSI 0 SP q`), for `Ps` 0 or no DECSCUSR since the model started or
  RIS; `CSI ? 12 h` and `l` set `blinking` alone. This is the cursor style the
  monitor honours. A model's engine reports a shape DECSCUSR never selects
  while the style is unset, so `Default` is told apart from an explicit
  steady block; the daemon's engine keeps Alacritty's default.
- `View::modes()` is `Modes`: application cursor keys (DECCKM) and keypad
  (DECKPAM, DECKPNM), bracketed paste (2004), `MouseReporting` (`Off`, 1000
  `Clicks`, 1002 `Drag`, 1003 `Motion`), `MouseEncoding` (`Default`, 1005
  `Utf8`, 1006 `Sgr`), focus reporting (1004) and alternate scroll (1007). The
  latest mouse reporting mode set replaces the others, and so does the latest
  encoding. Alternate scroll starts off, as xterm starts, although Alacritty
  starts with it on; `CSI ? 1007 h` turns it on, and `CSI ? 1007 l` and RIS
  turn it off (#179).
- `History { rows, truncated }` holds the newest rows scrolled off the normal
  screen, oldest first, at most `history_rows`: the rows `Model::history()`
  shows. `truncated` says older rows were discarded since the history was last
  cleared (`CSI 3 J` on the normal screen, or `ESC c`): beyond `history_rows`,
  because the allocation bound refused the history a chunk or took one back
  (beside a staged restoration too), or by `Model::shorten_history()`.
  Shortening is exact: a chunk admitted ahead of rows that never came yields
  without truncating. Output the admitted chunks had room for discards
  nothing, even when it fills them exactly, and a model whose first chunk
  awaits its first scroll has pushed no row (#166). Applying a restoration
  replaces the history and its state whole.
- `View::scrolled()` is how many rows the normal screen's view is scrolled
  back into its history (#112): 0 for the live screen and on the alternate
  screen, which never shows history and keeps the normal view's place.
  `Model::scroll(rows)` moves it, back for positive `rows`, between the
  live screen and the oldest row shown, or one row further, the
  [truncation notice](../../GLOSSARY.md#restoration-and-presentation)'s
  place above it, once the history is truncated; `Model::return_live()`
  returns it. `View::scrolled_to(rows)` is the same view at another place
  within the same bounds, for a reader with a position of its own (#1315); it
  leaves the model's as it is. Output keeps a scrolled view anchored: each row it pushes
  into history moves the view back one, counted exactly per engine step
  from the engine's own display offset (which moves back with every row
  it pushes and is never shown), and only for a scroll region that starts
  at the top row. When the rows a view shows are discarded (beyond
  `history_rows`, refused by the bound, shortened), it moves to the notice
  above the oldest row retained, never to the live screen; clearing the
  history (`CSI 3 J`, RIS) returns it live, and an applied restoration is
  live. A step's count stops one row short of the engine's history limit
  (a chunk is 1000 rows), so a single step pushing that many rows can
  leave a view on the oldest row below the notice.
- `Row::text()` is a row as plain text: each character with its combining
  marks, a wide character once, trailing blanks trimmed. `Row::wraps()`
  says the text printed on the row went on past its last column onto the
  next row (#1318); a line ended by CR LF, or a filled row with nothing
  printed after it, does not wrap.
- `View::synchronizing()` says the application's synchronized update
  (`CSI ? 2026 h`) is open until its end (`CSI ? 2026 l`) or RIS, so the
  screen may be half drawn. The session daemon ends an update its
  controller still has open once vte's 150 ms timeout passes.

## Scenario-to-test mapping

Acceptance-matrix IDs are cited in each test's doc comment. Crate tests
supplement, and never replace, the session daemon's Contract layer and the
monitor's evidence.

| Scenario | Test (`tests/bound.rs` unless another file is named) |
|---|---|
| LIM-03 Contract: mandatory model admitted at its bytes, rejected one below | `a_model_is_admitted_at_its_mandatory_bytes_and_rejected_one_below` |
| LIM-03 Contract: a model keeping history needs no history chunk before it scrolls; the first chunk is admitted on the normal screen's first scroll (23 line feeds from the top of 24 rows and the 24th, in one token or several), at the bound and rejected one byte below with the page kept; it follows the scroll region (invalid, defaulted, clamped, reset by `ESC c`, `CSI r` or DECCOLM), never comes from rows scrolled below the top row or the alternate screen, and comes from scrolling sequences (SU, DL on the top row, ED 2, IND, NEL, line feeds inside a sequence) and from printing or repeating on the bottom row once a character could wrap (#166) | `a_model_keeping_history_needs_no_chunk_before_it_scrolls`, `the_first_history_chunk_is_admitted_on_the_first_scroll`, `the_first_chunk_follows_the_scroll_region`, `column_mode_resets_the_scroll_region`, `scrolling_away_from_the_top_row_admits_no_chunk`, `scrolling_sequences_admit_the_first_chunk`, `printing_admits_the_first_chunk_once_it_could_wrap`, `the_alternate_screen_admits_no_chunk` |
| LIM-04 Contract: one parser serves a monitor's models and counts once: it allocates exactly vte's 2 MiB buffer, and models sharing it hold no more than their footprints; each model receives only its own tokens (a partial escape, a UTF-8 sequence cut off by an escape) and repeats only its own preceding character (#166) | `one_parser_serves_every_model_and_counts_once`; `tests/parser.rs`: `each_model_receives_only_its_own_tokens`, `each_model_repeats_its_own_preceding_character` |
| LIM-04 Contract and PERF-01 (sizing input): one model's charges at 80x24, 200x60 and 500x200 before and after its first scroll, with a scrolled restoration staged beside it and with 10,000 history rows, and the models the default 576 MiB holds beside one parser, as ADR 0007 records them (#166) | `tests/budget.rs`: `models_per_budget_are_those_adr_0007_records` |
| TRM-01 (crate case): a model expands `CSI n b` itself: counts absent, 0, 1, 2, 65,535 and one past it, controls inside the sequence, after C0 and C1 controls and invalid bytes, after a wide character, at the right margin, and after a restoration (#166) | `tests/parser.rs`: `repeat_counts_at_their_lower_boundaries`, `repeat_counts_at_the_maximum_and_one_past_it`, `repeats_after_a_wide_character_and_at_the_right_margin`, `a_restoration_repeats_only_what_it_printed` |
| LIM-03 Contract and CFG-01 Contract: `Model::mandatory` gives the current model and the first history chunk as written by hand from ADR 0007's charges, at 80x24 and 500x200, with and without history; `Model::new` admits the current model and refuses one byte below it, the first scroll is admitted at their sum and rejected one byte below it, and neither allocates more (counting allocator) | `a_models_mandatory_allocation_is_its_current_model_and_recent_page` |
| LIM-03 Contract: plain text grows nothing beyond held cells | `plain_text_fills_held_cells_without_growth` |
| LIM-03 Contract: history chunk at the bound, oldest row discarded one past it | `history_grows_at_the_bound_and_discards_its_oldest_row_one_byte_past_it` |
| LIM-03 Contract: history grows only before output that could fill it, by every chunk one token could fill (a long repeat, released line feeds: at the bound and one past it), never past its configured rows, and is not shown over the alternate screen | `history_grows_only_before_output_that_could_fill_it`, `one_token_admits_every_history_chunk_it_could_fill`, `history_never_grows_past_its_configured_rows`, `the_alternate_screen_shows_no_history` |
| LIM-03 Contract: history shows at most `history_rows` rows, all of them at the limit and not the oldest one past it | `history_shows_its_rows_at_the_limit_and_not_the_oldest_one_past_it` |
| LIM-03 Contract: the largest limits never overflow the accounting | `the_largest_limits_never_overflow_the_accounting` |
| LIM-01 (derived release-constant title bound): an OSC 0 or 2 title of 4,096 UTF-8 bytes, its `0;` or `2;` not counted, is kept and reported whole, and one of 4,097 is dropped; another OSC's parameter counts against its 4,096-byte body | `tests/tokenizer.rs`: `a_title_may_carry_the_whole_body_after_its_selector`; `tests/live.rs`: `application_title_changes_are_reported_in_order_by_value` |
| LIM-03 Contract: wide characters at the bound and one past it | `wide_characters_are_accepted_at_the_bound_and_rejected_one_byte_past_it` |
| LIM-03 Contract: combining marks at the bound and one past it | `combining_marks_are_accepted_at_the_bound_and_rejected_one_byte_past_it` |
| LIM-03 Contract: auxiliary cell data (underline colour) at the bound and one past it, invalid bytes included; colours changed between cells keep no more than charged | `underline_coloured_cells_are_accepted_at_the_bound_and_rejected_one_byte_past_it`, `cells_under_changing_underline_colours_keep_no_more_than_they_were_charged` |
| LIM-03 Contract (#2485): history is kept within `history_bytes` while it is fed, live and staged, at the bound and one byte below it, the first chunk apart; the current model's yields to a staged one, no more than is needed | `history_never_grows_past_its_bytes`, `a_staged_restoration_and_the_current_history_share_their_bytes`, `the_current_history_yields_to_a_staged_one_no_more_than_is_needed` |
| LIM-03 Contract: history yields its oldest chunk, never the first, before live output, the alternate screen, staging or a staged restoration is rejected: whole at the bound, oldest chunk discarded one byte below it, including the #159 review's worked cases (200x60 within 64 MiB; staging at 500x200 after 3,100 rows); an unfilled chunk yields without losing a row | `live_output_discards_the_oldest_history_instead_of_being_rejected`, `history_yields_its_oldest_chunk_to_live_output_one_byte_below_the_bound`, `history_never_yields_its_first_chunk`, `history_yields_to_the_alternate_screen`, `an_unfilled_history_chunk_yields_without_losing_a_row`, `staging_a_restoration_discards_the_current_models_oldest_history_first`, `staging_never_takes_the_current_models_first_history_chunk`, `a_staged_restoration_takes_room_from_the_current_models_history_first` |
| LIM-03 Contract: the monitor shortens history a chunk at a time, releasing it at once, never the first chunk (#119) | `shortening_history_releases_the_oldest_chunk_and_never_the_first` |
| LIM-03 Contract: restoration staging at the bound and one past it | `restoration_staging_is_accepted_at_the_bound_and_rejected_one_byte_past_it` |
| LIM-03 Contract: resize staged at the bound and rejected one past it | `resizing_stages_a_replacement_at_the_bound_and_is_rejected_one_byte_past_it` |
| LIM-03 Contract: discarded and superseded restorations never become current | `discarded_restorations_never_become_current` |
| LIM-03 Contract: a rejected model recovers only through an applied restoration | `a_rejected_model_accepts_output_again_after_a_restoration_is_applied` |
| LIM-03 Contract: released marks reclaimed by measuring | `released_marks_make_room_before_anything_is_rejected`, `cleared_history_releases_its_marks`, `a_full_reset_releases_marks_and_history` |
| LIM-03 Contract: alternate-screen marks stay charged | `alternate_screen_marks_stay_charged_until_that_screen_is_cleared` |
| LIM-03 Contract: charges match engine allocation and history storage | `a_fresh_model_charges_exactly_what_its_engine_allocated`, `a_long_history_stays_within_the_smallest_limit_that_keeps_it`, `history_storage_is_allocated_a_chunk_at_a_time` |
| LIM-03 Contract: marks accumulating on every cell are measured as they are kept | `marks_accumulating_on_every_cell_stay_within_the_limit` |
| LIM-03 Fault: `CSI 65535 b` of a mark at the bound and one past it, with controls anywhere in it or no count, and repeated | `repeated_marks_are_accepted_at_the_bound_and_rejected_one_byte_past_it`, `repeat_counts_are_the_parsers_whatever_controls_sit_in_them`, `repeated_repeats_stay_within_the_limit` |
| LIM-03 Fault: hostile titles, title stack, hyperlinks, DCS, clipboard, queries, with or without controls before the introducer, no history | `sequences_no_host_receives_never_grow_the_model` |
| LIM-03 Fault: adversarial streams of text, marks, repeats, tints, scrolls, screen switches and control strings with tricky bytes slipped in, any read sizes | `adversarial_streams_never_take_a_model_past_its_limit` |
| LIM-03 Contract: the engine sees exactly what the live output policy forwards: text under a stripped hyperlink costs nothing, and a rewritten screen-mode list keeps the alternate screen the engine implements | `the_engine_sees_only_what_a_host_would_receive` |
| LIM-03 Fault: the reserve covers brief holdings with no history: 4096 held controls released at once (as one token), the largest held bodies, resets, tinted templates | `a_cancelled_sequence_releasing_held_controls_stays_within_the_limit`, `the_reserve_covers_what_is_held_briefly`, `tests/tokenizer.rs`: `controls_held_by_an_abandoned_sequence_are_one_text_token` |
| CTL-03 (crate case): application title changes are reported by value, in order and one per change; unset, empty and a value stay distinct; an oversized title is ignored | `tests/live.rs`: `application_title_changes_are_reported_in_order_by_value` |
| STA-02 (crate case): the sampled viewport is the active screen's characters only; styles, cursor-only movement, identical redraws and a screen switch with identical characters leave it unchanged, while a changed character, a combining mark and a resize change it | `tests/viewport.rs`: `the_viewport_is_the_active_screens_characters_only` |
| STA-03, STA-04 and STA-05 (crate case): every OSC string and full reset is observed once, in stream order, after the engine executed it, with the viewport and title as of that point, its body and whole length for BEL, ST, CAN-implied and interrupt-implied terminators; the observer's answers reach the program in order with the engine's; split sequences are observed once complete, oversized ones and look-alike text never; observed strings never reach live output | `tests/signals.rs`: `osc_strings_and_full_resets_are_observed_in_stream_order`, `split_oversized_and_textual_sequences_are_observed_as_the_engine_sees_them` |
| FOC-01 (crate case): the application's focus reporting mode (1004) is reported, and each feed says whether it newly enabled the mode, however its tokens were split across reads | `tests/live.rs`: `focus_reporting_reports_the_mode_and_each_feed_that_newly_enabled_it` |
| TRM-03 and CTL-04 (crate case, canonical monitor-mode serialization): a canonical restoration rebuilds exactly the retained history, screen and cursor in a fresh terminal of the session geometry, with identical bytes whatever host the presentation described; no blank row is added and none lost, with a wrapped truncation notice, a gap notice during production, more rows than the screen, a soft-wrapped row and a one-row screen | `tests/restore.rs`: `a_canonical_restoration_is_the_session_at_its_geometry_for_a_fresh_terminal`, `a_canonical_restoration_scrolls_off_exactly_the_history_it_printed`, `a_canonical_restoration_counts_a_gap_notice_among_the_rows_it_scrolls_off` |
| TRM-02 (crate case): a C0 control between `ESC` and an introducer never lets a filtered sequence reach the host; each token keeps the kind vte dispatches (#152) | `tests/live.rs`: `a_control_after_esc_reaches_the_host_without_the_filtered_sequence`; `tests/tokenizer.rs`: `vte_dispatches_each_token_as_its_kind` |
| TRM-01 (crate case): wide and combining characters, a wide character wrapping at the right margin; colours (the 16 ANSI colours, palette, direct, underline colour, defaults) and rendition; a tab's cells blank, in the text views too | `tests/view.rs`: `wide_and_combining_characters_fill_the_cells_they_cover`, `cells_keep_the_colours_sgr_selected`, `sgr_selects_each_of_the_sixteen_ansi_colours`, `cells_keep_the_rendition_sgr_selected`, `a_tab_leaves_the_cells_it_passes_blank` |
| TRM-01 (crate case): cursor position, visibility, shape (the host's default for no DECSCUSR, Ps 0 or RIS) and blink; the 1049 alternate screen, entered cleared and left with the normal screen and cursor restored | `tests/view.rs`: `the_cursor_is_where_the_application_moved_it`, `the_cursor_has_the_visibility_shape_and_blink_the_application_selected`, `the_alternate_screen_replaces_the_normal_screen_until_it_is_left` |
| INP-02, INP-03, INP-05, FOC-01 (crate cases): cursor-key and keypad, bracketed-paste, mouse reporting and encoding, and focus-reporting modes, set and reset | `tests/view.rs`: `cursor_key_and_keypad_modes_follow_decckm_and_deckpam`, `bracketed_paste_follows_mode_2004`, `mouse_reporting_and_encoding_follow_their_modes`, `focus_reporting_follows_mode_1004` |
| TRM-05 (crate case): alternate scroll off in a fresh model and the daemon's virtual terminal, as xterm starts; set by `CSI ? 1007 h`, reset by `CSI ? 1007 l` and RIS; restorations send it as the application left it, `CSI ? 1007 l` before the application set it (#179) | `tests/view.rs`: `alternate_scroll_follows_mode_1007`; `tests/restore.rs`: `a_restoration_sends_alternate_scroll_only_once_the_application_set_it` |
| TRM-05 (crate case): normal history rows as cells; alternate scroll mode; no history over the alternate screen; cleared history starting again complete | `tests/view.rs`: `rows_scrolled_off_the_normal_screen_are_its_history`, `alternate_scroll_follows_mode_1007`, `the_alternate_screen_shows_no_history_until_it_is_left`, `cleared_history_starts_again_with_nothing_discarded` |
| TRM-05, LIM-03 (crate cases): explicit history truncation at the row limit and one past it, when the allocation bound refuses growth (at the bound and one byte below), when shortening discards rows and not when it discards none, while the alternate screen is active, and replaced whole by an applied restoration, whose first scroll took room from that history (#166); none when output exactly fills the admitted chunks (SU, ED 2, line feeds); a history full at its limit reporting it once output could push a row out (owner decision) | `tests/view.rs`: `history_is_truncated_one_row_past_its_limit`, `history_the_bound_stops_growing_is_truncated`, `shortened_history_is_truncated_only_when_rows_are_discarded`, `the_alternate_screen_shows_no_history_until_it_is_left`, `a_restoration_replaces_a_truncated_history_whole`, `output_filling_the_admitted_history_exactly_discards_nothing`, `a_history_full_at_its_limit_reports_truncation_once_output_could_push_a_row_out` |
| TRM-05 (crate cases, #112): the normal screen's view scrolls a row at a time between the live screen and the oldest row (the notice above it once truncated), never on the alternate screen, which keeps its place; it stays anchored while output pushes rows (one at a time, several in one read, by wrapping), not for a scroll region below the top row or cursor movement; eviction one row past its anchor moves it to the notice above the oldest row retained, and so does shortening beneath it; clearing history or RIS returns it live, and so does an applied restoration | `tests/scrolled.rs`: `scrolling_stays_within_history_and_live`, `a_scrolled_view_stays_anchored_while_output_continues`, `eviction_moves_the_view_to_the_notice_above_the_oldest_row`, `clearing_history_returns_a_scrolled_view_to_live`, `the_alternate_screen_is_never_scrolled`, `shortening_history_beneath_a_scrolled_view_moves_it_to_the_notice`, `an_applied_restoration_is_live`; a view at a place of its own (#1315): `a_view_is_scrolled_elsewhere_without_moving_the_model` |
| TRM-01 (crate case, #112): a synchronized update is open from `CSI ? 2026 h` to `CSI ? 2026 l` or RIS, a second begin changing nothing | `tests/scrolled.rs`: `a_synchronized_update_is_open_from_its_begin_to_its_end` |
| TRM-01, TRM-03 and TRM-05 (crate cases, #1316): a model's restoration, fed to a fresh model of its size, gives the same cells, colours, rendition, history, cursor (position, visibility, shape, blink, pending wrap) and modes over the monitor's terminal fixtures (colours, wide and combining characters, the alternate screen, scroll regions, cursor shapes, input modes, soft wraps, the smallest and largest sizes), and both go on alike; reading it changes nothing the model paints | `tests/redraw.rs`: `a_restoration_rebuilds_the_model_in_a_fresh_model`, `the_largest_model_with_long_history_rebuilds_whole`, `a_restoration_changes_nothing_the_model_paints` |
| TRM-01 and TRM-03 (crate cases, #1892): output after a restoration by each serializer (an attach, a canonical one and a model's) paints what it paints in the terminal that was there all along, for the scroll region (with origin mode, a pending wrap, the alternate screen, the last row alone, RIS and a resize), tab stops, character sets (both sets and the shift, the saved cursor's, the normal screen's beneath the alternate one) and the repeated character (shown, erased since, wide, line drawing, at a pending wrap, in insert and origin modes), and taking it changes nothing on the screen; one with no place is left out; a host that becomes Direct again gets the same state; a replacement, a derived picture and a release start from text; the state counts with the screen in a model's budget | `tests/carried.rs` |
| WLIM-06 and story 79 (crate supplement, #1316): a model's restoration under a budget at, a byte under and part way past a whole row: the screen first, then history from the newest row back cut at a whole row, saying older history was left out, also when the model discarded it; a screen alone over the budget is refused with what it needs | `tests/redraw.rs`: `a_budget_at_the_whole_restoration_leaves_nothing_out`, `a_budget_under_a_row_cuts_history_at_a_whole_row`, `a_screen_over_the_budget_is_refused`, `history_the_model_discarded_is_left_out`, `a_cut_restoration_rebuilds_the_newest_rows_and_the_whole_screen` |
| Story 61 (crate cases, #1317): a restoration made after any byte of a stream, inside an escape sequence, a title or a character too, and the bytes after it give a fresh model what the model has; the unfinished sequence counts with the screen in the budget | `tests/redraw.rs`: `a_restoration_joins_the_bytes_after_it_wherever_they_were_cut`, `an_unfinished_sequence_counts_with_the_screen` |
| ADR 0007 (#83): no engine type in the public interface, the views included | `xtask/tests/vt_interface.rs`: `the_virtual_terminal_interface_names_no_engine_type` |

## Limitations

Palette, keyboard-protocol modes, hyperlinks and the host title are not
restored. Neither are a repeated character that is a combining mark or has no
place (the screen neither shows it nor has a blank cell for it, or a wrap is
pending after another character); a cursor above the
scroll region in origin mode, which goes to the region's top row; the
character sets G2 and G3, which the engine never puts in use; the saved
cursor's pending wrap; which rows of the screen a wrap joined, so a later
resize reflows them apart; and a tab stop in the last column, which counts only
once the terminal is widened. A host that becomes Direct again without a
restoration is not given the saved cursor. `CSI ? 5 W`, which puts the usual
tab stops back on a host an earlier stream used, is ignored by some
terminals, Alacritty among them. A restoration taken while the
application is on the alternate screen, the daemon's or a model's, sets the
normal saved cursor to the normal current cursor (E1). Combining marks per cell are unbounded in
Alacritty 0.26.0; only `Model` bounds them, by allocation. A model's bound is
tracked allocation capacity, not resident memory, and its charges are upper
bounds, so it can reject output before memory is strictly exhausted.

The views show what the engine holds. It ignores blinking text (SGR 5 and 6),
so no cell blinks. Once `history_rows` caps a history's growth (as at
the monitor's default 10,000, ten whole chunks) or the bound refuses it, a
full history loses its oldest row to each row pushed without the engine
reporting it, so it reports truncation as soon as output that could push a
row out leaves it full, even before one is lost (the owner's decision on
#83; the anchored view counts pushed rows exactly, [above](#read-only-views),
#112). A model keeping no history reports
it as soon as it is fed.

Titles are decoded by Alacritty 0.26.0: it trims surrounding whitespace,
drops a title parameter that is not valid UTF-8, and keeps at most the first
16 OSC parameters, so a title with more than 14 semicolons loses its tail.
