<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Design D enterprise qualification

**Hold customer activation.** The local evidence below covers synthetic tenants. A reconciled
production payroll cycle, representative usability trials and capacity on the deployment
budget are still required. No statutory rates, authority credentials or customer data are
supplied by this work.

## Integration and coverage

The original baseline is `public/dev` at `c08b472eb1503ffaab55f20c5172cb3d4f4a304a`.
The December 21 scope follow-up used an isolated checkout at `aaeac59fc8933999fb7c8a8af1ba9722ea009eaf`.
The original patch applied cleanly over the five intervening commits. The earlier
performance, browser and payroll measurements below belong to the original integration.
The enterprise draft (#999, `043ea9644e`) predates changes already on that baseline.
The candidate incorporates individual domain changes, including payroll work at
`d4ad7f0c56`, with release-9 as a reference for conflicts. It preserves the current precision,
professional review and step-up requirements. The migrations add storage and projections.
Existing migration checksums remain unchanged. Missing historical severance coverage
holds the exit for review. Copying a later rate into an unverified historical period
would change the result.

| Surface | Local inventory | What the check establishes |
| --- | --- | --- |
| Design D | 13 patterns, 203 screens, 5,925 text blocks | Pattern inventory and standing text limits |
| Navigation | 58 route access entries, 58 read mappings plus one alternative, 114 operation requirements | Generated feature requirements and route guards |
| Default application | 77 configured surfaces, 656 paths, 25 private HTTP probes | Inventory and authentication at selected mounted routes |
| OpenAPI | 880 paths, 1,037 operations, 8,724 resolved references | Broader contract, including feature-gated routes |
| Access inventory | 1,185 REST references, 723 reads, 234 web references, 2,539 model references | Four existing static findings remain |
| Web build | 141.1 KB gzip initial load, 145.211 KB budget | Local production bundle size |

The reach check retains 52 existing gaps and 66 uncalled release operations. The request
body census resolves 277 of 514 entries and lists 237 exceptions. A passing inventory
cannot establish that a role can complete a task or that all responses are safe.

## Behavior to preserve

- The attendance workplace, month, readiness response and receipt must agree. Changing
  selection invalidates the prior check. A refused payroll close check must offer a retry
  and prevent confirmation. The live fixture separates attendance operators from their
  own rows and approval requesters from decision makers.
- Attendance and payroll register visibility intersect current and historical placements.
  A partial payroll view recalculates totals before pagination, removes whole-run details
  and withholds decisions and exports. Changing a grant must take effect on the next
  request. The inbox uses the current request's verified identity for consent, audit
  and recipient binding. Legal receipt confirmation still requires a fresh passkey.
- An active department grant on the directory permits a linked account only where
  Cedar allows that department and the current assignment agrees with its workplace
  and legal entity. The count, page and user details share a database snapshot.
  Department access supplies no branch IDs. Explicit branch filters still require
  branch authority. An employee transfer invalidates a stale department link.
- For every employee, linked to an account or not, a live assignment decides which
  readers reach them: a department left over from another site reaches nobody, and
  only a person with no assignment is reached through their department alone.
- Roster imports retain staged facts, contact provenance and reversal information.
  Scoped history includes only confirmed inserts with both original and current
  placement evidence. The server filters before keyset pagination and withholds
  filenames, actors, free text, rollback actions and outcomes without a proven owner.
  The full receipt remains available to tenant managers.
  Setup cancellation and exit reports accept a server-resolved selection, persist item
  outcomes, check live authority at batch boundaries and replay the original submission.
  See [bulk jobs](bulk-jobs.md) for progress, retries and cancellation.
- A whole-tenant setup reset rechecks the requester's active tenant grants when reading
  the preview, queuing and executing the job. Execution verifies the saved actor against
  the job owner. The current dialog submits all five counts. The service compares them
  after taking the lock and again before removing records. For compatibility with
  `public/dev`, a zero-byte POST takes its snapshot at submission. It cannot detect a
  change between an older dialog opening and the operator submitting it. Empty JSON
  objects, null, malformed or untyped nonempty bodies cannot select this fallback.
- Retroactive adjustments, provisional settlement, payroll approval steps, wage ledger
  and bank handoff have separate controls. A preview, a generated export and a decision
  in the approval inbox do not establish external acceptance or payment.

## Local measurements

The database was disposable PostgreSQL 18. The tests use synthetic employees, real
database operations and the restricted serving role for HTTP reads. Setup time is
excluded from the following measurements.

| Workload | Observation | Interpretation |
| --- | --- | --- |
| 2,000 employees, served production web build, three visits per screen | Home first rows took 324.6, 340.2 and 269.4 ms. Inbox reads took 198.3, 193.0 and 178.1 ms during the four-request burst. Directory first rows took 401.3, 422.5 and 432.8 ms. | Both Chromium checks passed. These measure first rows from navigation response and inbox request duration. They do not establish the 99.5% largest contentful paint target. |
| 50,000 registrations across 50 entities and 550 workplaces | One setup cancellation snapshot accepted in 401.57 ms. Execution took 316.39 s. The 1,264 concurrent progress reads had p99 of 4.77 ms. | All 50,000 outcomes matched. Replay returned the original job. This measures a background cancellation, separate from the five-minute open or clock target. |
| 1,000 concurrent recipients opening 50 unique payslips each, debug build with other tests running | 50,000 valid responses in 47.49 s, p99 of 1,992 ms | Latency failed. |
| Same debug build without overlapping test runs | 50,000 valid responses in 23.48 s, p50 of 460.50 ms, p99 of 538.01 ms | Throughput passed and latency failed. |
| Optimized build with four connections while other test and build work ran | 50,000 valid responses in 31.33 s, p99 of 792.65 ms | Latency failed under contention. |
| Optimized build, four connections | 50,000 valid responses in 18.95 s, p50 of 370.48 ms, p99 of 452.57 ms | No idle connection in 896 of 948 samples. |
| Optimized build, 14 connections | 50,000 valid responses in 11.37 s, p50 of 225.21 ms, p99 of 280.48 ms | No idle connection in 518 of 569 samples. |
| Optimized build, 14 connections while a 50,000-person setup cancellation ran | 50,000 valid responses in 11.93 s, p99 of 295.99 ms. The snapshot took 291.05 ms and the job ran for 268.45 s. The 1,073 progress reads had p99 of 0.89 ms. | All outcomes matched. The two workloads shared PostgreSQL and used separate SQLx databases. |
| Restore into an empty database | 50,000 documents, 1,000 recipients, matching document and migration digests | Row security remained enabled and forced. An unscoped runtime connection saw zero documents. |

The payslip test exercises the in-process Axum router with four executor threads and
1,000 distinct sessions. Each recipient opens 50 unique documents. It checks each
response and rejects a foreign document. The 14-connection comparison uses one API
process's share in `registry_defaults_size_the_a1_box`. No deployment limits changed.
Samples every 20 ms found the four-connection pool full most of the time. Increasing
the pool to 14 reduced p99 in the sequential comparison. These samples cannot separate
query time from wait time. Measure both on the target configuration with the production
connection reset, network and ingress. A local restore and the legacy
writer migration tests cover only part of a blue-green rollback rehearsal.

The [application workload](../../backend/app/tests/payslip_capacity.rs) uses the
full API router, direct serving login and normal connection reset and identity
checks. An independent owner connection seeds a disposable database with synthetic
issued rows and samples the number of serving connections and lock waits every
100 ms. Each of two tenants has 500 signed-in recipients. The test checks document
identity and a distinct per-person amount on all opens. Before and after the burst
it requests another recipient’s document from both the same and a different tenant.
Both requests must return 404 and omit the payload. The application reports
runtime pool size and idle connections directly. Login totals can also include
queue and realtime connections. The owner samples activity and waits across all
four serving and command roles. Samples cannot isolate acquisition delay.

On December 21 the synchronized burst through the full router served 2,056
requests and returned 47,944 responses with HTTP 503 in 14.42 s. The p99 across
all responses was 124.87 ms and includes those fast refusals. This fails the
successful-open requirement. The [overload layer](../../backend/app/src/http/overload.rs)
admits 64 concurrent database-bound requests per process and immediately refuses
overflow. The runtime pool had no idle connections in 38 of 46 samples. The peak
sample had 15 runtime logins, 18 connections including command logins, three
active queries and no sampled lock wait. Other builds were active on the host.
The counters cannot attribute each refusal to a specific cause.

A second profile schedules one request every 4 ms, one per recipient every four
seconds. Its clock starts before the readers start and includes dispatch delay
and earlier slow responses. It does not retry, reduce the arrival rate after a
refusal or omit unsuccessful requests. The two profiles share the same response,
isolation, time and p99 assertions. A pass at this rate cannot clear the burst
failure.

With 50,000 background registration cancellations on the same database server
and other local builds active, the paced run took 200.001 s. There were 49,454
successes and 546 HTTP 503s. The success rate of 98.908% failed both the 99.5%
availability target and the requirement to open all 50,000 documents. The
median was 7.56 ms and p99 was 303.43 ms across all statuses. The runtime pool
was full in 225 of 1,999 samples. Peak counts were 15 runtime logins, 18 total
connections under the four logins and 13 active queries. One sample included
a lock wait. Both before and after the workload, requests for another person's
document returned 404 without a payload. The two workloads used separate
disposable databases on the same PostgreSQL instance. The same-tenant and
cross-tenant denials cover the exercised paths only.

The same optimized binary and pacing were repeated later in the background
job. The 200.00 s measurement crossed the end of that job. There were
49,987 successful opens and 13 HTTP 503s. Median latency was 5.96 ms and p99
was 43.10 ms across responses. All runtime connections were busy in 24 of
2,000 samples. Peak counts were 15 runtime logins, 18 total connections and
13 active queries. One sample showed a lock wait. The 99.974% success rate
exceeded 99.5% for this run. Thirteen documents still failed to open, so the
test failed. Neither run establishes production availability. Keep both
results and repeat on the deployment topology with an external load driver.

On the stack through exact prorated quantities, a third paced run without the
HR job took 200.02 s. It served 47,861 documents and returned 2,139 HTTP 503s
(95.722% success). Median latency was 20.58 ms and p99 was 514.26 ms. The
14-connection runtime pool was busy in 360 of 2,001 samples. Peak counts were
15 runtime logins, 18 total connections and 13 active queries. No sampled
connection waited on a lock. The isolation checks passed. The host was still
running other builds. These results fail both availability and latency and
cannot establish how much delay came from the host, process or database.

### Five-minute delivery window

Fifty thousand opens in 300 seconds requires an average of 166.67 successful
opens per second. The separate window profile schedules one every 5.9 ms,
about 169.49 per second for 295 seconds. Each recipient has one request every
5.9 seconds. This leaves five seconds for the final readers. The original
five-minute deadline, p99 below 500 ms, full response checks and zero missing
opens apply to every profile. Keep the faster 250-per-second and simultaneous
burst results when evaluating headroom.

The [load driver](../../backend/app/tests/payslip_capacity.rs) now prints p99
from the intended start for every response, the time from scheduled start to
dispatch for all requests and two additional percentiles for successful opens.
One measures from the intended start. The other starts just before sending to
the router. Their difference cannot be interpreted as a measured percentile
of queue time. Requests on the same user session run in sequence, so a late
dispatch can include time waiting for a previous response as well as timer
delay or host contention.

On December 21 at about 17:00 UTC the optimized full router returned all
50,000 documents to their recipients in 295.02 s without a retry or refusal.
Median latency was 8.86 ms. Scheduled p99 was 30.52 ms and the p99 from send
was 29.18 ms. Dispatch p99 was 3.99 ms. The runtime pool was fully busy in
2 of 2,951 samples. Peak counts were 15 runtime logins, 18 total connections
and 12 active queries. No sampled connection waited on a lock.

This run used the same 60-connection local PostgreSQL instance, with no HR
job or additional builds started by the driver during measurement. It does
not isolate the effect of the arrival rate from changes in competing work.
Repeat on the target topology under concurrent background load. A successful
in-process response does not measure the network or page-rendering budget.

A repeat ending at 17:08 UTC on the same server overlapped local builds
and two 1,000-person HR comparisons in a separate database. The router
completed 49,870 opens and refused 130 with HTTP 503 in 295.00 s. Median
latency was 7.03 ms and scheduled p99 across all responses was 50.37 ms.
Successful p99 was 50.48 ms from schedule and 49.07 ms from send. Dispatch
p99 was 2.32 ms. The pool was fully busy in 22 of 2,950 samples. One sample
included a lock wait. The time budget was met but the delivery check failed.
These short HR jobs cover only part of the window. The required simultaneous
50,000-person run on the production topology is still open.

### Bulk submission and completion

Keep a single authorized request for the full workforce. Measure the time
to persist the selection and return a job ID separately from progress reads
and the time to finish all outcomes. Repeat each size enough times on the
target installation to estimate the acceptance percentile. The 500 ms
assertion on each local submission is a regression check. A single sample
cannot establish the API p99. Keep the 500 ms API objective and the five-minute
clock or payslip goal in force.

[SAP Employee Central](https://help.sap.com/docs/successfactors-employee-central/managing-mass-changes-in-employee-central/configuring-data-import-settings?locale=en-US)
recommends batches of 100 records within an employee import and accepts up
to 250,000 records in a file. [Oracle's cutover guidance](https://docs.oracle.com/en/cloud/saas/human-resources/faigh/guidelines-for-batch-loading-workers.html)
recommends at most 100,000 workers per migration batch. These numbers refer
to different units of work. Neither establishes a deadline for a registration
cancellation. [Microsoft's asynchronous request pattern](https://learn.microsoft.com/en-us/azure/architecture/patterns/async-request-reply)
describes a prompt acknowledgment and a status endpoint. [Google's SRE guidance](https://sre.google/sre-book/service-level-objectives/)
distinguishes request latency from throughput and end-to-end processing time.

For payroll specifically, [Oracle's manual payroll settings](https://docs.oracle.com/en/cloud/saas/human-resources/fapuk/parallel-processing-parameters.html)
describe a benchmark-derived default of 20 assignment actions per transaction.
[Oracle's automatic tuning](https://docs.oracle.com/en/cloud/saas/human-resources/faigp/optimize-performance-of-multi-threaded-processes.html)
adapts parallelism and chunk size to the job. Treat 20 payroll actions and
100 employee import records as starting points for separate measurements.
A payroll relationship can involve several assignments. The operator still
submits the entire authorized population. Reconcile each entity and pay group
before measuring successful completion.

Console [sizes each transaction](../../backend/crates/hr/adapter-postgres/src/bulk_job/mod.rs)
for five seconds of work. It currently starts with up to 60 registrations or
110 exits and [reduces the size](../../backend/crates/hr/adapter-postgres/src/bulk_job/resume.rs)
after slow steps. Use 100 as a comparison point for imports. Preserve the
operator's original selection, recheck permissions as work resumes and give
each person one outcome.

The [comparison](../../backend/crates/hr/adapter-postgres/tests/emp_create/bulk_job_enterprise.rs)
uses release binaries, filter-based selection, replay of the same submission
and an audit count against every completed item. It excludes employee setup
from elapsed time. The smaller cases ran while the 50,000-person job was
active. All three shared the host with unrelated builds. The larger run used
the existing 50,000-person test before the separate replay and worker timers
and deterministic site distribution were added.

| People | Acceptance | Replay | Worker | Elapsed including replay | Progress p99 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 188.67 ms | 74.79 ms | 2.34 s | 2.61 s | 16.11 ms over 10 reads |
| 1,000 | 547.72 ms | 41.51 ms | 22.16 s | 22.77 s | 58.03 ms over 89 reads |
| 50,000 | 4.70 s | Not isolated | Not isolated | 960.59 s | 29.56 ms over 3,824 reads |

Only the first submission met the local 500 ms check. All three cases
verified that the same key returned the original job and that each person
had a single cancellation event. An initial **proposal** for this operation
is to finish 100, 1,000 and 50,000 registrations within 5 s, 30 s and
10 minutes respectively, including queue time. Finishing 50,000 in 10 minutes
requires an average of 83.34 people per second. Earlier local runs took
268–316 s. The concurrent run at 960.59 s missed this proposed target.
Check repeated trials under expected competing traffic and include
all refusals and failures before agreeing to service targets. Measure payroll
calculation, imports, exports and exit processing independently.

The two 1,000-person comparisons during the five-minute repeat took 21.20 s
and 9.75 s, including replay. Acceptance took 932.28 ms and 34.05 ms.
Progress p99 was 26.26 ms over 81 reads and 2.60 ms over 39 reads. Both
verified a single outcome per person. Only the second passed the acceptance
check. Two observations cannot establish a submission percentile.

A later local run kept the 50,000-person cancellation active throughout the
five-minute application profile. The two tests used separate databases on
the same PostgreSQL instance. The cancellation covered 50 entities and 550
workplaces, returned a job ID in 363.81 ms, replayed it in 1.76 ms and
finished in 457.19 s. The worker processed 109.45 people per second. All
50,000 outcomes reconciled and progress p99 was 27.33 ms over 1,828 reads.
All 50,000 scheduled opens returned HTTP 200 in 295 s, with p50 of 6.12 ms
and p99 of 79.44 ms from scheduled arrival. The application used the small
synthetic payslip fixtures described above. This single overlapping trial
met the proposed completion time. The slower trials and refusals still count
when assessing capacity. Production routing, payloads and contention need
separate verification.

For a repeatable comparison, use a fixed workload mix at each size and report
acceptance p99 across repeated submissions, completion p95, queue delay,
throughput, recovery time after interruption and refused or missing outcomes.
If a large selection needs preparation, show progress while freezing the
authorized selection and recheck authority on submission. Include preparation
in the operator's elapsed time. Never start the timer after the expensive
part of an existing API request. These are proposed measurement practices.
Changing an approved release objective requires a separate decision.

Ten timing tests are opt-in. Each is named with the limit it asserts in
[one list](../../scripts/backend-measurements.mjs), and
`node scripts/backend-measurements.mjs` runs all of them in release builds, one at a
time. Three of them stand behind the most people that one promotion set, one bulk
lifecycle request and one exit request may carry: such a request has to finish within a
third of the 30 s request deadline. Run the list on a quiet machine so that a concurrent
build cannot determine a capacity decision. The simultaneous payslip burst is not on
the list. It fails for the reason given above, so it keeps an owner and a review date,
January 27, 2027.

All ten were within their limits on December 24, 2026 (20:20 to 20:51 UTC), on a
machine that ran nothing else (load 4 to 9):

| Measurement | Result | Limit |
| --- | --- | --- |
| 50,000 opens spread over five minutes, full router | All opened in 295.0 s, p99 of 5.3 ms | 300 s and 500 ms |
| 50,000 opens at 250 a second, full router | All opened in 200.0 s, p99 of 6.4 ms | 300 s and 500 ms |
| 50,000 opens by 1,000 recipients, four connections | 17.04 s, p99 of 457 ms | 500 ms |
| The same with 14 connections | 11.57 s, p99 of 278 ms | 500 ms |
| 50,000-person setup cancellation | Accepted in 263 ms, worked off in 203 s, progress p99 of 0.45 ms | 500 ms for acceptance and progress |
| 1,000-person setup cancellation | Accepted in 53 ms, worked off in 8.8 s, progress p99 of 2.0 ms | 500 ms for acceptance and progress |
| 100-person setup cancellation | Accepted in 60 ms, worked off in 0.87 s, progress p99 of 2.1 ms | 500 ms for acceptance and progress |
| Promotion set of 500 lines | 3.24 s, 3.9 s for the 600 a set may hold | 10 s |
| Bulk lifecycle request for 500 people | 1.77 s, 1.9 s for the 550 a request may name | 10 s |
| Exit reports for 500 people | 3.53 s, 1.4 s for the 200 the web sends | 10 s |

The payslip tests and the 50,000-person job used a native PostgreSQL 18.6, the others
PostgreSQL 18.4 in a container. Both had 60 connections and wrote through to disk.
Reach the database directly: through the SSH port forward of a container the
four-connection test took 126 s in place of 17 s.

## Reproduction

Use an isolated test database configured for the repository's SQLx harness. Run the
large tests separately. The payslip test fails at p99 of 500 ms or above, or when the
batch takes longer than five minutes.

```sh
cd backend
cargo test --locked -p console-app --test mvp_build_surface -- --nocapture
cargo test --locked -p console-app --features full --test openapi_drift
cargo test --locked -p console-platform-db --test enterprise_expand_upgrade
cargo test --locked -p console-identity-rest --test org_setup directory
cargo test --locked -p console-hr-adapter-postgres --test import2 mixed_import_receipt
cargo test --locked -p console-hr-adapter-postgres --test import2 setup_start_over
cargo test --locked -p console-hr-rest --test setup_start_over_http
cargo test --locked -p console-payroll-domain -p console-payroll-adapter-postgres -p console-payroll-rest --tests
cargo test --release --locked -p console-hr-adapter-postgres --test emp_create setup_cancellation_comparison -- --ignored --nocapture --test-threads=1
cargo test --release --locked -p console-hr-adapter-postgres --test emp_create enterprise_workforce_snapshot_and_live_progress -- --ignored --nocapture
cargo test --release --locked -p console-inbox-rest --test api enterprise_issued_payslip_opens -- --ignored --nocapture
cargo test --release --locked -p console-inbox-rest --test api enterprise_api_pool_payslip_opens -- --ignored --nocapture
```

For the full router test, use a dedicated local PostgreSQL 18 instance with
`max_connections=60`. Use the [SQLx harness](../../.github/workflows/db-tests.yml)
and [test role provisioning](../../deploy/dev/postgres-init.sh), retaining normal
disk durability. Supply the four disposable passwords in `CONSOLE_TEST_RUNTIME_PASSWORD`,
`CONSOLE_TEST_LEAVE_PASSWORD`, `CONSOLE_TEST_ONTOLOGY_PASSWORD` and
`CONSOLE_TEST_FORCE_PASSWORD`. Use `CONSOLE_APALIS_OWNER_DATABASE_URL` for the
disposable migration owner on the same instance. Supply a fresh test-only key for account recovery.
Keep the credentials outside the checkout. The test derives
the database address from SQLx, authenticates the serving and command pools
separately and checks the 14-connection API share. It never changes server settings.

```sh
CONSOLE_RECOVERY_CONTACT_MASTER_KEY="$(openssl rand -base64 32)" SQLX_OFFLINE=true \
  cargo test --release --locked -p console-app --features full,test-postgres \
  --test payslip_capacity -- --ignored --nocapture --test-threads=1
```

For the overlapping case, prebuild both binaries with `--no-run`. Start the workforce
test first. When it reports snapshot acceptance, start the 14-connection test in a
second terminal and verify that it finishes before the workforce job. For the
paced full application profile use the same invocation with
`--test payslip_capacity enterprise_payslip_serving_capacity -- --ignored --nocapture`.
Use `enterprise_payslip_serving_burst` for the synchronized profile and
`enterprise_payslip_five_minute_window` for the 295-second arrival schedule.

From the repository root, use the isolated persona stack described in the
[persona rubric](../../e2e/persona/RUBRIC.md). Require completion so that a logged
refusal or missing step fails the run.

```sh
E2E_PERSONA_REQUIRE_COMPLETE=1 E2E_WORKERS=1 node_modules/.bin/playwright test \
  --config playwright.persona.config.ts e2e/persona/persona-a.spec.ts e2e/persona/specialists.spec.ts \
  --reporter=html
node_modules/.bin/vitest run --configLoader native e2e/persona/scope.test.ts
E2E_SERVED=1 node_modules/.bin/playwright test --config playwright.persona.config.ts e2e/persona/blindness.spec.ts --reporter=html
E2E_SERVED=1 E2E_WORKERS=1 node_modules/.bin/playwright test --project=parallel e2e/performance
```

## Verification limits

With a fresh lockfile install, all 1,096 web test files passed with 9,146 tests
passing and two skipped. The separate Node suite passed 243 with one skip.
The shared installation resolved minimatch 11.0.1 for the mutation runner where
the lockfile specifies 11.0.10. The shared dependencies were left untouched.
After the last change to the import receipt, the 40 targeted tests passed again.
The targeted browser
checks passed 126 Chromium, 56 Firefox and 25 mobile WebKit cases.
They cover selected attendance and payroll workflows, including workplace handoff in
both themes. The live group administrator and specialist tests use a synthetic
1,000-person tenant. The payroll test reviews a draft. It cannot certify a payment.

The strict live Chromium run passed 13 of 14 journeys. After import, a scripted
history change to the roster moved the Access and Settings controls by 45 px.
The corrected journey clicked the receipt's roster link, reached the grid and
confirmed all 1,000 employees through the API. It passed on rerun. The original
history change remains a separate navigation case to investigate. Across the 14
latest passing results, 33 steps produced 198 captures at 1440, 1280 and 390 px
in both themes. The largest recorded step shift was 0.0113, with zero recorded
control shifts. The close board took **2,891 ms** to show its first row. This
timing includes the journey step and differs from largest contentful paint.
Automated walkthroughs do not measure unassisted completion by real users.

The initial workplace sweep found the name of the same out-of-scope operator in seven
responses. The second sweep found none of those names after scoped projections removed
them from schedule, time entry, setup receipt, revision and change-request responses.
The audit records retain the underlying attribution. The recovery notice also exposed
the active account count. Its member view now limits the count unless the caller is the
tenant operator or has tenant-wide account management authority.

**Both live scope audits are manual pre-activation audits, not CI gates.** No CI job runs them,
so their results block neither a merge nor a production promotion. Owner: Jason Lee. They need the
1,000-person persona world on a served stack, and their required-view check still fails on in-scope
refusals that disclose nothing. Run them by hand on the release revision of a change to scoped
reads. Nothing enforces that run and no setting holds scoped grants back, so the database workflow's
HTTP scope suites are the only automatic gate. The December 17 sweeps blocked their revision.
They exercised
the corrected register and roster probes. The department's sibling employee belongs to
the same workplace. The foreign register now uses another populated workplace and
branch in the same entity. Compound CSV filters use the employee's actual assignment.
Combining an unrelated workplace with that employee previously produced identical
header-only exports for both roles. Both scoped roles now receive 200 for their own
register, 403 for the other workplace and a filtered result for the mixed import.

| Local role | Conclusive operations | Required views without a verdict |
| --- | --- | --- |
| Workplace administrator | 230 of 543 | Tenant-wide access log (403), disabled notifications (403), expected approval document (404) |
| Department administrator | 212 of 543 | The same three plus directory search, organization chart, payroll detail and attendance month (all 403) |

Neither sweep detected a confirmed disclosure or an unanswered request after retries.
The 41 workplace count warnings were 20 recognized-minute totals, 20 planned-minute
totals and one scheduled-day count compared with a headcount. Both sweeps retain the
rubric's explicit exceptions for grantor names and the caller's own access log.
Dedicated HTTP tests confirm inbox membership is required for an approval document,
notifications are recipient-scoped when enabled and managers are restricted by branch.

### December 21 scope follow-up

The updated audit uses the same URL under both the tenant and local accounts.
The tenant-wide log must contain events for the tenant administrator. Each local
reader must get the precise `scope_tenant_wide_only` refusal with no log rows or
totals and retain access to their own log. The fixture enrolls its disposable
tenant in notifications and seeds distinct recipient markers. An empty list,
another account's notification or an unavailable module fails the check.

The control run before the directory change confirmed these checks for both roles.
The workplace reader had one unresolved view and the department reader had five.
The tenant reviewer could open each pending approval with a current step. Both
local readers received 404 on the document for their own area and 404 on the
other entity's document. Only the latter is the expected outcome.

The directory previously required at least one branch even when Cedar permitted
a department. The HTTP regression test verifies a one-row page and total, no
sibling department or branch identifiers, loss of visibility on transfer and
refusal after revocation with the same bearer. In the live paired searches,
the tenant administrator found both linked accounts. The department reader
found the local colleague with no branch IDs. The neighboring department's
account in the same workplace returned zero rows and a total of zero.

Both final sweeps failed. Each used the updated build and its own synthetic tenant.
The workplace seed needed one retry. No audited call needed a retry. Neither
sweep recorded a confirmed disclosure, an out-of-scope change or an unanswered
request. The workplace sweep again flagged 41 time and day totals for comparison
with headcount. Operations without a conclusive verdict remain unverified.

| Local reader | Conclusive operations | Required views still unresolved |
| --- | --- | --- |
| Workplace | 245 of 543 | Local approval document (404) |
| Department | 225 of 543 | Local approval document (404), organization chart, payroll detail and attendance month (403) |

The identity integration suite passed all 110 tests.
The four directory cases passed again after moving the
test under account-link coverage. Ten audit unit tests, TypeScript, both web
builds, the full E2E backend build, Rust formatting, targeted Clippy and all
13 local backend gates passed. These results do not cover a production deployment.

### Local approval follow-up on December 21

The [step resolver](../../backend/crates/orgchange/adapter-postgres/src/store/step_authority.rs)
now checks read and approval grants on the target and all organizational nodes in
the proposal. Named steps, delegation, independent review and step-up still apply.
The inbox and the decision transaction use the same rule. A delegate cannot
pool partial grants from different delegators. A local reviewer cannot use the
document to look up the drafter. The concurrency fingerprint covers the original
snapshot before the participant fields are hidden.

The first local run exposed a drafter name on three reads. After concealing
participant fields, both synthetic reviewers opened the seeded pending document
(200) and could not open the other entity's document (404). Neither run reported
a leak or an unanswered request. The workplace check passed (245 of 543 operations
conclusive, 41 aggregate comparisons outstanding). The department check still
failed (225 of 543 conclusive) on the organization chart, payroll detail and
attendance month. Unexercised and inconclusive operations remain unverified.
The database and HTTP suites cover a real decision, mixed proposals, live
revocation, unchanged fingerprints and refusal without a write.

### Department chart follow-up on December 21

The [current chart](../../backend/crates/entity/rest/src/department_chart.rs) now evaluates
department and workplace pairs under Cedar in the same tenant snapshot as the chart read.
The projection keeps the path to each permitted department, removes other branches, and
restricts membership before counting. A parent label grants no access to the corresponding
workplace record. Department-only readers see structural names and current totals. Leadership
identities, change details, historical dates and recording cutoffs remain unavailable. The
[Console view](../../apps/web/src/features/structure/ui/department-chart.tsx) searches this
projection without fetching the legal entity register, workplace details or change history.

The real HTTP regression first returned 403 for a department without a branch. It now
passes for the permitted unit, both parent totals, sibling exclusions, dated refusals and
revocation. The 1,000-person department sweep confirmed a 200 response and matched all three
levels against the independently seeded roster. Of 545 relevant operations, 227 had a conclusive
result, 181 were outside the exercised set and 137 remained inconclusive. The sweep recorded
zero disclosures, unanswered requests or aggregate discrepancies. It still **failed** two
required reads. A mobile-width route fixture also passed on Chromium, Firefox and WebKit.

### Department records and recovery on December 21

The [dated assignment migration](../../backend/crates/platform/db/migrations/20261222151000000_dated_department_access.sql)
resolves department ownership from the effective employment history. The department must
belong to the authorized workplace. A department grant needs the employee's current
placement and the record owner on the attendance date or at payroll period end. For
someone who has left, the current placement is the last one held. An
unverified department on a copied payroll line cannot establish that history. Overlapping
workplace and department grants count a permitted line once. Whole-run actions retain
their own checks.

The [attendance view](../../apps/web/src/features/attendance/ui/scoped-month.tsx) displays
the dates returned by the grid. A full person-month still requires access on every date.
The [register](../../apps/web/src/features/payroll/ui/scoped-register.tsx) uses authorized
subtotals across all pages. Neither view requires setup data. The mounted browser fixture
checked 390, 1280 and 1440 pixels in both themes on Chromium, Firefox and WebKit. The
initial bundle measured 140.8 KB gzip against the existing 145.211 KB budget. The static
inventory at this follow-up covered 206 screens and 5,940 text blocks.

Four attendance database tests and three payroll HTTP tests covered transfer, rescission,
revocation, missing history and visibility of a mixed run. A separate dump and transactional
restore to PostgreSQL 18 preserved 1,000 synthetic employees. Under the runtime role the
restored register returned ten distinct department employees, twenty for their workplace
and twenty for the union. Mismatched workplace, absent grants and a different tenant
returned zero. This exercise covered the synthetic roster and payroll data. It did not
rehearse a production traffic switch.

The first repeat of both roles returned 200 on each previously blocked view, 404 on
the other entity's payroll run and 403 on another person's attendance. A timed-out
attendance write left that seed incomplete. The revised audit requires every seed stage
to finish, checks recorded minutes for every local employee and keeps the original
idempotency key on retries. It also distinguishes a sibling department at the shared
workplace from another populated workplace in the same entity.

Both roles passed the stricter repeat on the 1,000-person fixture. The attendance
seed contained 21,000 entries. The workplace and department each received 200 on the
permitted attendance month, payroll list and register, 404 on the other entity's run
and 403 on the out-of-scope person's month.

| Scope | Conclusive out of 545 | Not called | Inconclusive | Recorded leaks |
| --- | ---: | ---: | ---: | ---: |
| Workplace, 20 people | 246 | 181 | 118 | 0 |
| Department, 10 people | 227 | 181 | 137 | 0 |

Every required surface ran. Each exercised check had a verdict. The aggregate detector
raised 41 and 21 warnings respectively. All were attendance measurements compared with
headcount. Each employee had 10,080 planned minutes and 10,080 recognized minutes
over 21 scheduled days at 480 minutes per day. The summary also reported 21 scheduled
days. The detector remains in place. Uncalled and inconclusive operations still need
coverage before any claim of complete isolation.

### Attendance schedule lookup on December 22

The month close and the grid evaluate employee days using the same schedule rules.
The [lookup](../../backend/crates/attendance/adapter-postgres/src/schedule/universe/index.rs)
indexes the active rules by scope type and ID for the lifetime of the tenant read.
Every lookup uses the placement on the day in question. It preserves department
depth, source order, the exclusive end date and the existing tie break. A repeated
department in the bounded ancestry walk contributes once at the closest depth.

The [comparison](../../backend/crates/attendance/adapter-postgres/src/schedule/universe/index/tests.rs)
loads 50,000 person rules, 550 workplace rules, 50 legal entity rules, two department
rules and one crew rule. At 51 employee IDs it compares both an original and a
changed placement with a linear scan. All 102 comparisons matched. Across five local
unoptimized runs the median index build took 29.41 ms and the median for 102 lookups
was 0.66 ms. The scan took a median 51.60 ms for those lookups. A short read can
spend more on construction than it saves. Other tests were running on the host.

The existing 2,000-person issue pagination test took 2.09 s during a concurrent
release build and missed its 2 s limit. On an isolated rerun it took 1.04 s with
the same assertion. Neither result establishes the end-to-end page-load target.

From `backend` run
`cargo test --locked -p console-attendance-adapter-postgres --lib schedule::universe::index::tests -- --nocapture`.
This checks rule selection in memory. It excludes SQL, day evaluation, network
and rendering. Re-measure the original 2,891 ms close-board journey and collect
page-load percentiles on the release candidate.

### Policy Studio follow-up on December 21

The [condition editor](../../apps/web/src/features/access/ui/policy-conditions.tsx)
writes the existing Cedar blocks on both create and edit. Every condition must match.
Owner and branch comparisons support equality and exclusion. The subject account can
stand in for an owner ID. Legal hold uses a boolean. Role and clearance checks test
set membership. A missing optional resource property fails the comparison, including
an exclusion. A recognized condition outside the visual options remains read-only.
A malformed condition makes the draft unavailable for editing until the response
can be read safely.

[Simulation](../../apps/web/src/features/access/ui/policy-simulation.tsx) compares an
example against the active catalog and against that same catalog plus the saved draft.
The [store](../../backend/crates/platform/authz-rest/src/store/simulation.rs) reads
both inputs in one read-only, repeatable-read transaction under tenant isolation. It
releases the connection before evaluating Cedar. A comparison includes the active
decision, proposed decision and draft timestamp. Without a draft the response
continues to carry a single decision.

The tenant comes from the current authorization context. Roles and clearance keys
are hypothetical operator inputs. Editing the example or draft hides prior results.
Console offers a reload if the draft version differs or the server cannot produce
a paired result. The [publication test](../../backend/crates/platform/authz-rest/tests/cedar_authoring/simulation.rs)
changes the catalog while its read is blocked and checks the following read as well.
A comparison describes one point in time and one scenario. Tenant-wide impact and
the decision to activate the policy require separate verification.

Deploy the API before the web client. The API accepts an optional draft timestamp
on edits and reviews. Console sends the timestamp it opened for that change, and
the store compares it under a row lock. Older clients that omit the timestamp keep
their prior behavior. To recover from a conflict, compare the draft with the saved
version and retain any work you need before discarding local changes and reloading.
The [runtime-role test](../../backend/crates/platform/authz-rest/tests/cedar_authoring/review.rs)
checks stale edits and reviews and verifies one recorded result from concurrent
decisions. Approval leaves a draft ready for a separate promotion step. It grants
no new access by itself.

Draft review excludes the creator and everyone who successfully edited or submitted
the draft, including on earlier revisions. It compares people, not accounts: another
account of the same person is refused, and so is a review when the reviewer’s or a
contributor’s account is not linked to a personnel record. Reading a draft,
validating the saved content or attempting an edit that rolled back does not count
as a contribution. The detail response adds only the signed-in reader’s contribution
flag. The server checks the stored author and editor and the tenant’s append-only
edit and submission events again under the draft lock for both approval and
rejection. This also applies when an older client omits the timestamp. The database
test covers reopening, unrelated drafts, cross-tenant reads and competing decisions.

The [two-account browser journey](../../e2e/policy-independent-review.spec.ts)
passed locally against a served web build and a disposable database in Chromium,
Firefox and WebKit before accounts were compared as people. It now links both
accounts to personnel records first; run it again before relying on it. The author
created a conditional work-order draft and submitted it. The author could neither
approve nor reject. The reviewer saw a proposed change from deny to allow for
dispatch and two denials for an observer. After approval the stored state was
`approved_for_promotion`. A fresh authorization for the dispatch example still
returned deny. Repeat this on the deployment candidate before relying on it in
production.

### Itemized wage sources and independent register checks

In Payroll, close attendance, then open the calculation sheet. Download the template
for the displayed employees. The earlier flat templates remain supported. Use a
separate row for each earning code. Repeat the employee ID, revision, source
reference, tax method, employer assessment and control amounts exactly. Keep a
code unique within the employee's source and suitable for an employee statement.
Keep private notes and customer identifiers out of codes. An extra interval can
have blank earning columns once the employee's items are present. Repeat the
original imported gross on every row when reconciling intervals.

| CSV columns | Rule |
| --- | --- |
| `earning_code`, `earning_bucket` | Use a distinct code and one of `BASE`, `PREMIUM`, `MEAL`, `ALLOWANCE`. Record premiums as `PREMIUM` so the existing time review still applies. |
| `rate_won`, `supplement_won`, `rate_divisor` | The effective rate is the first amount plus the second divided by the positive divisor. For a flat allowance, enter its value, zero supplement and divisor 1. |
| `earning_units`, `earning_factor` | Use up to six and four decimal places respectively. A fixed allowance uses 1 in both columns. The API accepts millionths of a unit and basis points. |
| `earning_units_divisor` | Optional positive integer, default 1. For half an hour on an hourly rate, enter 30 units and divisor 60. Prorate a period amount with the eligible days and agreed period length. |
| `item_rounding`, `subtotal_rounding` | Choose `EXACT` to keep fractions until the bucket is settled. An exact subtotal must be whole won. For rounding at either boundary use `NEAREST_WON`, `UP_WON`, `DOWN_WON`, `NEAREST_TEN`, `UP_TEN` or `DOWN_TEN`. Half ties round up. |
| `monthly_gross_pay_won`, base, overtime and meal amounts | Optional cross-checks on an itemized source, before retroactive adjustments. Gross is mandatory for a flat source. |
| `expected_gross_won`, `expected_deductions_won`, `expected_net_won` | Supply all three final register amounts together or leave all blank. The comparison follows adjustments. It never changes a tax, rate or entitlement to match the register. |

To compare the register column by column, also supply all eight values below on
every row for the person. Use zero where the approved register shows no amount.
Use signed whole won, including negative refunds. A blank group skips this
additional comparison. Once supplied, retain the split on later revisions.

| Column | Register value |
| --- | --- |
| `expected_national_pension_won` | Employee pension |
| `expected_health_insurance_won` | Employee health premium |
| `expected_long_term_care_won` | Employee care premium |
| `expected_employment_insurance_won` | Employee employment insurance |
| `expected_income_tax_won` | Income tax withheld |
| `expected_local_income_tax_won` | Local income tax withheld |
| `expected_provisional_settlement_won` | Recovery or refund of a provisional difference |
| `expected_other_deductions_won` | Other itemized deductions |

The eight columns must sum to the final deduction total. Console compares each
with the actual calculation lines. It cannot use an unexplained residual as
another deduction. Moving one won from tax to insurance fails the comparison
even when total deductions and net pay still agree. Expected amounts do not
create a deduction, authorize a refund or appear on a payslip. If the register
and calculation differ, check the period, individual bases, rates, signed
settlements, rounding and adjustment records before revising the source.

Before calculating, compare the [file preview](../../apps/web/src/features/payroll/ui/register-preview.tsx)
with the reviewed register for the same people. It sums only the expected amounts
in the selected CSV. Repeated earning and interval rows count once per employee.
File totals require all three controls for each employee. Per-column totals require
all eight deduction columns for everyone. A missing control is never a zero.
The preview keeps signed integer precision even when a column sum exceeds the
safe JavaScript number range. The server still verifies each individual amount.
A file subtotal cannot prove full coverage of a run or authorize payment.

For a synthetic example, a rate of 12,000 with a supplement of 20,900 divided by
209 produces 12,100 per hour. Applying 1.5 hours and a factor of 0.5 produces
9,075 won. These are arithmetic examples. Confirm the actual terms, eligibility
and any statutory floor independently. A source can have at most 100 items.
The CSV upload accepts 1,000 rows up to 1 MiB. It does not yet cover a
50,000-person submission.

For one minute at 15,000 won per hour, enter 1 unit with quantity divisor
60 and factor 1. The result is exactly 250 won. Rounding to 0.016667 hours
first and then rounding up to whole won would produce 251. Keep the rate
divisor for supplements separate from the quantity divisor. For 17 eligible
days out of an agreed 31, a 200,000 won allowance rounds to 109,677 at the
nearest won. These examples do not establish a tenant's proration policy.
Without a time adjustment, a quantity divisor greater than 1 selects
`earnings_version` 2. A blank divisor or 1 retains version 1 and its original
wire format. The payroll run counts calculation revisions separately.

For an approved adjustment to time already counted in a base item, use
another `BASE` row. Enter the original earning code in `time_offset_for`,
give the adjustment its own code, use positive time and factor 1, and supply
the reviewed `base_pay_won` after the adjustment on every row for that person.
For example, if the original base includes 30 minutes to reverse at 15,000
won per hour, use 30 units and divisor 60. The statement shows the original
amount, the adjustment of −7,500 won and the code it adjusts. Check eligibility,
attendance evidence and applicable pay terms with the reviewer before use.
The calculation does not decide whether an absence is paid or permit a
penalty, a tax override or an adjustment to a premium.

Time adjustments select version 3. The [calculation](../../backend/crates/payroll/domain/src/earnings/offsets.rs)
rounds each magnitude according to its item rule before subtraction. Each
base item must settle to whole won. The combined reduction cannot exceed
the named original item. A second adjustment cannot name the first one.
A missing code, grouped base, zero adjustment, changed subtotal after rounding
or mismatch with the reviewed base stops calculation. Unrelated earnings
cannot cover a shortfall. Older readers cannot verify a signed breakdown.
Upgrade readers, exporters and calculation writers before using version 3.

The [calculator](../../backend/crates/payroll/domain/src/earnings.rs) uses checked
fractions. The [HTTP test](../../backend/crates/payroll/rest/tests/support/earnings.rs)
covers replay and transaction rollback. An inconsistent register or a difference
in any of the three final amounts refuses the calculation. Compare the dates,
scope, items, rounding, adjustments and deductions before submitting a revised
source. Keep the original worksheet and review record under tenant custody.
A revision cannot silently drop existing itemization or comparison amounts.

The calculation stores employee-facing codes and amounts on the calculated
revision. Issuance uses that snapshot even when a source is later superseded.
The on-screen and print views show each whole-won item separately. When only a
bucket settles to whole won or rounding changes its total, employees see the
group of codes and one amount. Never assign the rounding difference to an
arbitrary item. Retroactive adjustments appear separately. Source references,
review metadata, formula inputs and expected totals stay out of the employee
payload. Existing statements retain their original breakdown.
If the client receives an inconsistent item list, it shows gross earnings
with a warning and disables PDF export. Ask payroll to check that revision.
A denied or missing document cannot display cached amounts or this warning.

Apply the nullable column migration before upgrading calculation and issuance.
Upgrade all calculation writers before using itemized inputs. Older writers reject
the new fields and cannot enforce stored control amounts during recalculation.
Pause affected calculations during rollback until compatible writers return.
The workflow still requires a verified tax source and applicable payroll review.
It does not evaluate arbitrary workbook formulas, infer missing time, adjust a
deduction to force agreement, or establish professional validation, bank acceptance
or a reconciled production cycle.

### Employee withholding review on December 21

In **Payslip → Past payslips → Review yearly withholding**, an employee selects
a payroll attribution year. The [review](../../apps/web/src/features/payslip/ui/annual-withholding.tsx)
starts with the selected payslip. It shows separate employers even when their names
match. Each group expands to the issued months and calculation revisions. Links
open statements available in the current inbox page. The server computes the full
year independently of that page. The [operator guide](../../packages/i18n/src/catalogs/tenant-reference.json)
and the tenant API preview include a procedure and an authenticated example.

The [read](../../backend/crates/payroll/adapter-postgres/src/annual.rs) requires the
original document recipient, a matching current employee link and a Cedar self-read
in one tenant snapshot. Support sessions cannot use it. Each issued document must
match its run, month, line, calculation revision, tax table, gross, net and deductions.
When the calculation includes earning items, the employee copy must also match
the original codes, groups, amounts and retroactive adjustment. Issuance and
annual review check the grouped amounts against base, premiums, meal allowance
and final gross. A missing or extra breakdown or a changed item makes the
receipt unresolved. Statements issued before itemization remain eligible.
The employer must match the name on the payroll line. An unresolved
`UNKNOWN_COMPANY` label blocks the review even if both records agree on it.
Explicit zero tax lines are valid. Missing or ambiguous tax, unknown employer, absent
attribution and unreconciled amounts prevent publication of **any** employer total
for the year. A receipt missing its month counts against its period-end year.
Callers must check `unresolved_count` before interpreting an empty employer list.
Only exact integer won within the supported client range can be returned.

This is a cross-check of amounts already withheld. It cannot establish complete
earnings across employers or produce an annual refund, payable, statement or filing.
For Stage 2, review each tax year's declaration and supporting evidence rules under
[Income Tax Act Article 140](https://www.law.go.kr/LSW/lsLinkCommonInfo.do?lsJoLnkSeq=1029626653),
and independently validate settlement under
[Article 137](https://www.law.go.kr/LSW/lsLinkProc.do?efYd=20261008&joNo=013700&lsNm=%EC%86%8C%EB%93%9D%EC%84%B8%EB%B2%95&mode=11)
and [Local Tax Act Article 103-15](https://www.law.go.kr/lsLinkCommonInfo.do?lsJoLnkSeq=1024382889).
Compare the [SAP Korea workflow](https://help.sap.com/docs/HR_RENEWAL_SPV/6c05e0ac25014beb95faac71496f892e/79047647402e4af8b83971bb2f8b928a.html)
with employee evidence collection, correction, employer review and payroll adjustment.
These steps and final statements remain release gates.

Local PostgreSQL and HTTP tests exercise employer separation, historical revisions,
unlinked accounts, malformed records and other tenants. Simulated 390 px browser
journeys in Korean and English exercise year changes, recovery and reopening an
issued statement in Chromium, Firefox and WebKit. No production payroll was accessed.

### Original release checks

The PostgreSQL and HTTP checks included 398 payroll tests, 235 import tests, 20 bulk
job tests, 91 attendance tests and 41 tests for access, reviews, approvals, replay,
notifications and scoped records. The separately timed workforce job is excluded
from the bulk job count. The local deployment harness passed 86 tests for admission,
source verification, restore, prior release selection, canary analysis and rollout
deadlines. The database-backed schema checks included an older migrator on a newer
ledger and rejection of checksum drift. No production traffic was switched.

The local checks passed the default application release build, both web builds, TypeScript,
lint, Rust formatting, selected Clippy checks, 13 backend gates, 24 OpenAPI drift tests
and 26 API compatibility tests. The pinned comparator found no breaking change from
`public/dev` for the main or operations contract. Making the reset body mandatory had
failed this comparison. The HTTP test now covers both versions and malformed bodies.
The local Rust advisory database dated 2026-12-15 reported no vulnerabilities among
825 locked dependencies. The local secret scans covered the candidate changes and
both built applications.

Checks ran across successive revisions during integration. Repeat the complete matrix
on one immutable release revision, including the full browser and security suites.
The local checks do not certify the remote code-scanning check or deployment.

### Payroll test evidence

The baseline payroll script could not run because its text checker and payroll
specification were missing. The [replacement](../../scripts/check-payroll-release-gate.mjs)
checks fresh nextest results. The first backend unit shard must show ten named
calculation and review cases. The database workflow must show sixteen named cases
covering import restrictions, payroll approval and isolation, professional review,
register reconciliation, exports, payment controls and delivery. It checks each
shard against the same plan and its assigned cases. A missing, skipped, failed
or duplicated required case fails the check, even if the test also disappeared
from discovery. The script also refuses a required name that the Rust source no longer
declares as a test in that binary. Both checks passed on locally generated reports for those cases.
Repeat on the complete candidate. Database checks run on the database workflow's
existing triggers and on changes to this script.

From the repository root, use the current run's unit reports and downloaded
database artifacts. Keep each database shard in its own artifact directory.

```sh
node scripts/check-payroll-release-gate.mjs --domain backend/target/nextest/ci
node scripts/check-payroll-release-gate.mjs --database .cache/db-test-results
```

### Independent payroll comparison

Use the reviewed spreadsheet as an independent calculation reference. Run
Console from the same approved attendance, pay terms and adjustments. Freeze
the period, entity, pay group, employee population, rule versions and workbook
revision. Keep names, account details, workbooks and receipts in controlled
storage. Record only authorized evidence references in the review.

Compare each earning and deduction, each employee's gross and net, and then
the group and entity totals. Check when each side rounds fractional amounts,
including whether it rounds before or after summing. A difference needs an
explanation and a repeatable test. If a valid local rule cannot be represented,
record the gap and hold the affected run. Never use a balancing adjustment to
make the reference match. Repeat after corrections, as in
[SAP's parallel payroll guidance](https://learning.sap.com/courses/managing-human-capital-management-implementations-with-sap-activate/conducting-parallel-payroll-testing_f024400d-f0e5-4c71-87c8-ccad11133f87).

Passing test reports establish case execution only. Retain the independent
reviewer's decision and reconcile the actual approved run, issued statements,
bank confirmations, filing receipts and corrections before signing off a
production cycle.

## Remaining release gates

1. Exercise all critical journeys across roles and devices, including state restoration,
   keyboard and Korean input, 44 px touch targets and WCAG 2.2 AA. Measure unassisted
   completion against 95%, mistakes, recovery and elapsed time. Require zero lost
   selections or incorrect commits and layout shift at or below 0.02.
2. Extend the visual editor to remaining policy types. Repeat the two-account review on the
   deployed candidate, compare tenant-wide impact on one version and rehearse
   audited activation and rollback. Verify mixed import and audit records, exports,
   notifications, searches, delegated access and background jobs across transfers
   and revocations. Resolve every disclosure before rollout.
3. Extend the selection and recovery model to remaining operations and partition
   parent submissions by entity and pay group with independent approvals and reconciliation.
4. Qualify Stage 1 against independently reviewed payroll examples, effective policies,
   statutory sources, reconciled payment and filing outputs, receipts and corrections.
   Native year-end settlement and direct filing require their own implementation and
   qualification. Keep direct submission disabled until each authority is verified.
5. Pass all release checks including code scanning on one revision. Demonstrate p99
   below 500 ms, 99.5% availability and 99.5% of page loads within two seconds with
   simultaneous background work on the actual budget.
6. Rehearse previous-version traffic, restore and blue-green rollback. Verify preview
   and the production test tenant before any designated customer or wider activation.
   Watch authorization errors, latency, payroll differences and backlogs, prove automatic
   rollback and complete one reconciled production payroll cycle.
