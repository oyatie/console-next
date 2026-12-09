<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Payroll

## 7.2 Run creation

The server accepts `REGULAR` for standard scheduled runs and creates dedicated `EXIT_SETTLEMENT` runs from reviewed exit settlement statements. For `REGULAR` runs, clients submit the pay group and kind; the server derives the first unoccupied attribution month at or after the entity's current month for that group. A void regular run releases its month. The pay date, base period and variable period are persisted and never re-derived. Creation requires an operating tenant; setup refuses with `phase_not_operating`. Unsupported run kinds refuse preview and creation with `run_kind_unsupported` (422).

`OFF_CYCLE` (explicit attribution month and reason) and `CORRECTION` (explicit past attribution month) remain distinct from regular run month derivation so they never consume a regular pay period slot.

## 7.3 Retroactive pay adjustments

Operators record multi-month retroactive pay adjustments against a draft payroll run via `GET/POST /api/v1/payroll/runs/{id}/retro-adjustments`.

- All retroactive differences are calculated in exact zero-float integer KRW (`compute_retro_diff`, `aggregate_retro_adjustments`, and `fold_retro_into_amounts` in `backend/crates/payroll/domain/src/retro.rs`).
- Checked integer arithmetic guards base pay, overtime, taxable, non-taxable, and total gross deltas over positive month counts, refusing overflow or negative resulting gross, base, or overtime amounts.
- Reads require `PayrollRunRead`; writes require `PayrollRunManage` and record per-adjustment audit events (`payroll_run.retro_adjustment.create`).

## 7.4 Exit settlement and `<15h/wk` statutory threshold

Exit settlement separates the scheduled pay date from the statutory outer deadline (Labor Standards Act Article 36, 14 days from the qualifying exit event). When the regular company pay date falls inside the legal window it stands; otherwise payroll schedules an earlier off-cycle `EXIT_SETTLEMENT` run and updates the exit item only upon a recorded paid bank receipt.

- **Under-15-hours/week exclusion:** Under the Employee Retirement Benefit Security Act Article 4(1) proviso, workers whose 4-week rolling average contractual working hours fall below 15 hours/week (900 minutes/week) are excluded from statutory severance eligibility.
- Eligibility is evaluated in exact integer minutes (`backend/crates/payroll/domain/src/severance_window/weekly_hours.rs`) with zero floating-point division using cross-multiplication (`sum(minutes) >= weeks * 900`), counting qualifying days in backward 28-day (4-week) blocks.

## 7.5 Statutory and accounting exports

Every payroll run exposes three audited export endpoints (`backend/crates/payroll/rest/src/exports.rs`):

- **Labor Standards Act Article 48 wage ledger (`GET /api/v1/payroll/runs/{id}/wage-ledger`):** returns structured JSON or downloadable CSV/XLSX (`wage_ledger_csv`, `wage_ledger_xlsx`) covering statutory wage register fields per employee.
- **Bank transfer batch (`GET /api/v1/payroll/runs/{id}/bank-transfer-export`):** produces payment transfer batches (JSON or CSV) bound to verified net pay amounts.
- **Balanced double-entry GL journal (`GET /api/v1/payroll/runs/{id}/gl-journal-export`):** builds department/cost-center double-entry debit and credit lines (`build_balanced_gl_journal` in `backend/crates/payroll/domain/src/gl_journal.rs`) using `i128` totals, asserting exact `sum(debits) == sum(credits)` and per-line `gross_won == withheld_deductions + net_won` before emitting JSON or CSV.
- File downloads require a non-empty `export_purpose` (at most 200 characters; missing purpose refuses with 422 `export_purpose_required`), and every read or file export writes an audit event.

## 7.6 2027 provisional statutory rates and `Trunc10` rounding

Statutory contribution tables (`backend/crates/payroll/domain/src/statutory_rates.rs`) are effective-dated by assessment period and carry explicit statutory provenance:

- **2027 provisional cliff (`2027-01-01` to `2028-01-01`):**
  - National Pension employee share advances on the statutory schedule from `475/10,000` (4.75% in 2026) to `500/10,000` (5.00% in 2027).
  - Health Insurance remains `719/10,000` total (50/50 split) paired with a provisional 2027 carry-forward premium band pending promulgated 2027 band notices.
  - Long-Term Care (`1,314/10,000` ratio enacted from `2026-11-01`) and Employment Unemployment (`9/1,000` employee share) carry forward provisionally for 2027 so payroll pays on time and settles any variance after final 2027 notices are promulgated.
  - Industrial Accident remains employer-only (`0` employee deduction; employer industry tariff remains `NULL`/unverified until the annual industry notice is loaded).
  - Minimum wage advances from 10,320 KRW/hr (2,156,880 KRW/month at 209h in 2026) to 10,700 KRW/hr (2,236,300 KRW/month at 209h in 2027).
- **Statutory rounding (`Trunc10`):**
  - `RoundingUnit::Trunc10` (truncate below 10 KRW) is statutorily resolved for National Pension (National Pension Act Article 117), Health Insurance (National Health Insurance Act Article 107 / National Treasury Management Act Article 47(1)), and Long-Term Care (Long-Term Care Insurance Act Article 64).
  - For 50/50 split premiums (Health Insurance and Long-Term Care), the total premium truncates below 10 KRW (and clamps to the statutory band for Health Insurance), the employee half-share truncates below 10 KRW (`Trunc10`, protecting worker net pay), and the employer absorbs any 10-KRW odd residual.
  - Employment Insurance and Industrial Accident carry no statutory fraction rule in the Insurance Premium Collection Act and remain explicitly tagged `Rounding::Assumed(ExactWon)`.
