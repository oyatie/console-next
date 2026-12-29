<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Rust advisory exceptions

The enforced expiry dates live in `backend/deny.toml` and
`backend/.cargo/audit.toml`. `scripts/check-audit-ignores.mjs` rejects expired,
unreasoned, or unmirrored exceptions. Exceptions accept risk temporarily; they
do not count as remediation.

Two entries carry no date, because nothing is accepted: `rsa` (RUSTSEC-2023-0071) and
`libsqlite3-sys` (RUSTSEC-2026-0459) are in `Cargo.lock` through database drivers that no feature
enables, and are never compiled. Only `cargo audit`, which reads the lock file, ignores them.
`cargo deny` reads the graph of every feature and target without that exception, so it fails on
the day something compiles one of them. Both leave with sqlx 0.8 (the job queue's move to stable
apalis) and sqlx 0.9.1.

| Advisory | Affected dependency path | Rationale and remaining risk | Exit / review action |
| --- | --- | --- | --- |
| [RUSTSEC-2026-0441](https://rustsec.org/advisories/RUSTSEC-2026-0441.html) | pin-utils 0.1.0 via async-imap 0.12.0 (console-comms-adapter-imap) | Unmaintained, with no known hole and no version to move to: all versions are affected, and the newest async-imap still depends on it. The IMAP adapter is part of comms, which is not in the MVP. | Changes when a hole is reported or async-imap moves to core::pin::pin! / pin-project. Review by 2027-05-07. |
| [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) | chrono 0.4.46 via sqlx 0.8 (job queue), cedar-policy-core, calamine, async-imap and croner | Unmaintained, with no known hole and no version to move to: all versions are affected. The product's own dates use `time`. | Changes when a hole is reported or those libraries replace it. Review by 2027-04-16. |
| [RUSTSEC-2026-0555](https://rustsec.org/advisories/RUSTSEC-2026-0555.html) | chrono-tz 0.10.4 in the workflow schedules (console-app) and the on-call shifts (console-ops-domain) | Unmaintained, with no known hole and no version to move to: all versions are affected. No library pulls it in. | Changes when a hole is reported or those two uses move to jiff, which croner 5.1 already supports. Review by 2027-04-23. |

RUSTSEC-2026-0387 was removed from this ledger on 2026-11-03 after the curve
stack moved to crypto-bigint 0.7.10 through p256 0.14.0.

RUSTSEC-2024-0436 was removed on 2026-12-25: `paste` left the graph when the vendored
umya-spreadsheet stopped using it.
