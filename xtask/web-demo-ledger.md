# Browser demo acceptance ledger

[Specification #2523](https://github.com/jackgeek/climon2/issues/2523) and
[requirement index](https://github.com/jackgeek/climon2/issues/2522#issuecomment-8105755067).
This is a working ledger, not a candidate report. Only the source checks below
have evidence. Every other clause, including any not yet split into individual
cases, is pending. No bundle, visual review, device review or live result exists.

## Source inspection (#2524)

`cargo xtask build-web-demo --inspect --product-ref feature/web-monitor`
selected product `068e33e020ef73517d968005c3ae7d36ee128ad8` with tooling
`f472212735eee9461a2f4f5d1dd4b2686224e154`. To repeat the inspection with
these inputs, use those commits rather than the moving branch. The JSON lists
SHA-256 hashes for the page entry points, manifest, lockfile and pins. It
reports `qualification: pending`. This does not prove the dependencies have
been installed or that the connection can drive the UI.

Automated evidence in `xtask/tests/web_demo_source.rs`:

| Decision and clause | Setup and action | Observable effect | Case and result |
| --- | --- | --- | --- |
| [#2508 Select once](https://github.com/jackgeek/climon2/issues/2508#issuecomment-8103756016) | Move the branch and replace the lock after selection | Checkout and reported lock hash still match the original commit | `selected_commit_and_dependency_identity_do_not_follow_a_moving_reference` passed |
| #2508 Select once | Select an annotated tag and a commit with newer tooling | Both select the same original product and identify the separate tooling commit | `tagged_product_is_distinct_from_the_tooling_checkout` passed |
| [#2504 Runtime and immutable product boundary](https://github.com/jackgeek/climon2/issues/2504#issuecomment-8104793616) | Select an invalid ref, missing connection source or symlink | Reject the selection without substituting another revision | `invalid_references_and_missing_product_inputs_fail_before_creating_worktrees` and `product_inputs_must_be_regular_files_not_symlinks` passed on Linux |
| [#2519 Operator command and exact bundle](https://github.com/jackgeek/climon2/issues/2519#issuecomment-8105140053) | Prepare twice concurrently from a dirty linked checkout | Distinct topic branches and output directories; operator changes survive cleanup | `concurrent_preparations_from_a_linked_checkout_preserve_operator_work` passed |
| #2519 Operator isolation | Block directory creation or fail the checkout hook | No stale registration or temporary branch; unrelated files survive | `failed_preparation_leaves_no_branch_and_successful_cleanup_keeps_siblings` and `a_checkout_failure_does_not_leave_a_registered_worktree_or_branch` passed on Linux |

## Pending coverage by implementation issue

Expand these assignments into individual setup, action, expected effect and
evidence rows before qualification. The index's supersessions apply: native
Rust is the offline oracle, and `github-pages` owns website publication.

| Issue | Owning decisions | Pending evidence |
| --- | --- | --- |
| #2524 | #2504, #2508, #2506 | Build pinned dependencies and actual UI; reject unusable seam; seed three sessions; phone/wide selection, isolated tabs and reload; first native restoration, paint and input; control inventory, traffic and asset accounting |
| #2525 | #2504, #2506 | Same-SHA native status, malformed reports, attention, control, resize, filtering and stale input; every enabled action and legitimate unavailability |
| #2526 | #2515, #2505 | Every assistant request, deadline, answer, cancellation, rejection and status effect |
| #2527 | #2502, #2503, #2505 | Guided paths, permission-independent preview, forbidden calls, target versus jump, deferred acknowledgement, replay and restart |
| #2528 | #2516 | Shell grammar, atomic syntax, reached failures, sequential deadlines, interruption, recall and drafts |
| #2529 | #2521, #2504 | Exact and one-over bounds, atomic pastes, stalled paint, continuity, recovery and 100 saturated cycles |
| #2530 | #2502, #2512, #2508, #2521 | Matched captures, provenance and visual review, topology and equivalent text, expansion, focus, failures and visual budgets |
| #2531 | #2503, #2512, #2508, #2506 | Responsive arrangement, keyboard and touch, fullscreen and fallback, failure recovery, accessibility and version wording |
| #2532 | #2506, #2519, #2521 | Exact local bytes, full ledger, native and paired UI comparisons, engine and viewport matrix, aggregate budgets and publication isolation |
| #2533 | #2519 | Owner-approved migration, protections, unchanged site, cutover order and retry |
| #2534 | #2519, #2506 | Immutable archives, exact proposed site, unprivileged checks, digest-bound visual and real-phone reviews |
| #2535 | #2519, #2506 | Protected deployment, live redirect, identity, MIME and preservation, serialization, durable recovery and rollback |
