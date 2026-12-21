# Pending contract migrations

Expand/contract (ADR-0004 §Schema): blue and green share one schema during a
rollout and after a rollback, so a release only expands. The contract half of a
change waits here, outside `migrations/`, headed `-- contract-of: <expand version>`.

To ship one: in a release whose *previous* release already contains the expand
and the code that no longer needs the old shape, move the file into
`migrations/` under a new version (keep the header; the release lint accepts it)
and delete it here.

| File | Contracts | Ships when |
|---|---|---|
| `0356_group_transfer_one_act.contract-1.sql` | re-backfill rows the pre-0356 release wrote; `NOT NULL` checks added `NOT VALID` | the release after 0356's; drop the NULL fallback in `hr/adapter-postgres/src/lifecycle/rows.rs` with it |
| `0356_group_transfer_one_act.contract-2.sql` | `VALIDATE`, `SET NOT NULL` on the 연차/근속 pair, helper checks dropped | the migration right after contract-1 (a separate transaction) |
| `20261013142447372_attendance_closed_month_unlock.contract.sql` | drops `trg_attendance_entries_closed_month` + `attendance_entries_closed_month()`, and the 0188 lock-side trigger `trg_period_lock_attendance_close_consistent` | the release after 20261013142447372's; remove the `app.period_unlock` marker in `platform/db/src/period_lock/unlock.rs` with it |
| `20261030100000000_pay_group_explicit_basis.contract.sql` | `SET NOT NULL` on `sensitive` and `pay_basis_allowed` | after the expand release writes both choices and owners explicitly complete all NULLs; never backfill inferred pay rules |
| `20261209090001000_org_unit_head_appointments_reconcile.contract.sql` | re-runs the head appointment backfill and ends the appointments the legacy head columns no longer name (a head an older pod set, cleared or closed alone), only on targets whose rows are still as the backfill left them | the release after the one that shipped 20261209090001000, once no pod writes the legacy head columns without the rows |
| `20261221200000000_platform_request_waiting.contract.sql` | rebuilds `platform_request_waiting` rows for unanswered conversations a writer recorded without `platform_request_waiting_sync` (a binary that wrote `platform_request_events` before the worklist existed), numbered oldest wait first; idempotent | the release after the one that shipped 20261221200000000; a no-op when the events table and the worklist shipped together |
| `20261221200100000_platform_request_redaction.contract.sql` | revokes `PUBLIC` execution of `platform_request_redact` (a new function, so nothing relies on it; the migration gate classes any `REVOKE` on a function with parameters as contract) | the next release; no code change |
