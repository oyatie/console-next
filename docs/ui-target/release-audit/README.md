# Console Design D release audit

Snapshot on 2026-11-28. PR 930 was open at `aa58f9ae0d60b5fdf5696ec5a66d5f056c5221fe`. PR 931 was originally inspected at `f3eccfae9dd770dc86a8c68c41bb7b373140ca61`. The follow-up reviewed `a764a7a264`. The dev revision under review was `c88215197712c45bd92b21d2b1fd704b4cf74d20`.

PR 931 merged into dev at `d27db78437` on November 28, 2026. All six automatic push workflows passed on that revision, including the four PostgreSQL shards and their reconciliation. [Database run](https://github.com/oyatie/console-next/actions/runs/46144110892)

The promotion run for `d27db78437` published the preview revision. The production job recorded `PROMOTE_SUITES` and declined publication because its database run was still in progress and its full-browser and route-load runs were missing. The production channel subsequently resolved to `992ca2db93`. [Promotion run](https://github.com/oyatie/console-next/actions/runs/46147298574)

## Current release scope

On November 29, the product owner excluded the public forklift catalog and customer inquiry pages (entries 307 and 308) from this release. The internal sales workflow remains in scope. The coverage inventory below retains the original board counts.

### Internal support desk and customer intake, November 29

Entries 309 and 310 run in the default `support-desk` build for enrolled tenants. Staff can open, triage, assign, link and transition requests, distinguish internal notes, and record a customer's acceptance or decline. Authenticated customer intake uses the session tenant and returns a receipt without exposing queue records.

The real PostgreSQL and HTTP suites exercise session binding, cross-tenant and branch isolation, named choices, customer response history and opt-out. The two browser experiences exercise form validation and receipt clearing, the staff workflow, explicit link removal, failed-read recovery and access refusal.

Staff can revise an open ticket’s category or priority with a reason. A priority change uses the configured service window measured from the original receipt time. The staff history records the previous and revised classification and deadline. A comment’s original author can append a reasoned correction in its original audience. Customer acceptance evidence and original comment text are retained. A stale revision requires a fresh read. PostgreSQL tests cover concurrent edits, author and tenant refusal, confidentiality of audit snapshots and append-only permissions. Changes and history were exercised in both browser experiences.

Tenant settings now define the support retention trigger (resolution or closure), period in days, and covered fields and disposition. A tenant must declare all three before a lifecycle reviewer can act. A ticket links to its hold and retention record. A reopened request waits for the configured event to occur again. A reviewer can redact the customer’s name and contact, redact contact and all ticket, conversation and evidence text, or erase the full ticket and its child records. The cutoff is calculated from the configured event. Legal holds and later retention dates block every disposition. The transaction removes affected replay payloads while preserving command identity, receipt, policy version identifiers and audit history. Both browser experiences exercise hold release, execution and receipt retrieval. The privacy-policy owner selects the tenant’s duration, scope and purpose, including any separate statutory retention. [Personal Information Protection Act, Article 21](https://www.law.go.kr/lsLinkCommonInfo.do?chrClsCd=010202&lsJoLnkSeq=1029334901)

### Internal sales implementation, November 29

Entry 286 opens the customer inquiry worklist at `/sales/inquiries`. It supports paging, status filters, contact details and status changes. Entry 287 opens the listing register at `/sales/listings`. Operators can draft listings, edit individual fields and withdraw a listing while retaining its record. The internal register cannot make a private record visible on the public catalog.

The default build includes the six authenticated operations under `sales-internal`. Discovery and the server both check sales enrollment, the effective tenant setting and sales management authority. The production deployment status requires release and host receipts. The CSV build, source and board metadata retain the original November 28 snapshot.

Local PostgreSQL tests exercised the production runtime role, tenant and role refusal, cross-tenant isolation, unavailable equipment, duplicate delivery, tenant opt-out before replay and the default profile's public-route 404. Chromium exercised both Console and Classic for create, edit and withdrawal with a refreshed listing and contact review followed by inquiry triage. [HTTP integration](../../../backend/app/tests/internal_sales.rs) · [Browser journeys](../../../apps/web/src/features/sales/ui/sales.browser.test.tsx) · [Build profiles](../../ops/mvp-build.md)

### Evaluation cycle management, November 29

Entry 94 opens the cycle record from the evaluation register in the default build. Organization-wide readers can inspect progress, outstanding conditions, assigned reviews and finalized grade history. Evaluation managers enroll employees, choose a linked manager, set goals and advance the cycle. Calibration requires a different person from the submitting manager. Changing the manager’s grade requires a reason. Each transition checks the current prerequisites inside the write transaction. The tenant enrollment and effective opt-out apply to every route. [Application tests](../../../backend/app/tests/evaluation_cycle_api.rs) · [Enrollment and isolation](../../../backend/app/tests/evaluation/enrollment.rs) · [Browser journeys](../../../e2e/mock/evaluation-management.spec.ts)

### Compliance catalog and evidence qualification, November 29

Entries 65 and 66 run in the default `compliance-catalog` profile for enrolled tenants. The catalog covers the four registers and six catalog commands, including regulation links and control coverage. Authorization follows the tenant or branch of the requested obligation. A supplied source audit event must belong to the tenant. Evidence reviewers must be different people from the proposer. Concurrent acceptances produce one decision and one audit record. The full `compliance` profile retains personal location collection, consent exports, the insurance loss-code list and covert audit streams. [Catalog tests](../../../backend/app/tests/compliance_catalog_api.rs) · [Evidence and enrollment checks](../../../backend/app/tests/compliance_evidence_admission.rs) · [Catalog browser tests](../../../e2e/mock/compliance-catalog.spec.ts) · [Evidence browser tests](../../../e2e/mock/compliance-evidence.spec.ts)

### Inspection scheduling and mechanic rounds, November 29

Entries 85 and 111 provide separate destinations for the scheduling operator and the assigned mechanic in an enrolled organization. The register searches authorized equipment and the mechanics assigned to its branch. Mechanics can record findings on a phone, mark a follow-up, and supply an actual completion time in Korea time. Schedulers can revise or cancel pending schedules with a reason. A conflicting edit requires a fresh read before submission. Both boards filter by due date, page through schedules, and can include cancelled records. The record keeps the latest change reason and shows saved inspection outcomes and findings after reload. [Browser journeys](../../../e2e/mock/inspection-boards.spec.ts) · [HTTP admission and isolation](../../../backend/app/tests/inspection_admission.rs)

Entries 121 and 122 provide a tenant notice board and publication record. Publishers can draft, revise and publish to the organization or selected branches. They can discard a draft, withdraw a publication or issue a linked correction to its original recipients. Corrections retain prior text and acknowledgment evidence and require a separate acknowledgment. Members can read published history. Managers can page and filter receipts. [Browser journeys](../../../e2e/mock/notice-board.spec.ts) · [Publication, receipt and tenant isolation tests](../../../backend/app/tests/notice_lifecycle.rs)

## Coverage

The supplied local board export has SHA-256 `3e8cd3ad65f3c7d83c81b6546f213f60055ec861b5452561dc91cf4a134caceb`. Git does not track that HTML at the reviewed PR revision. Its embedded records contain 373 entries and 161 distinct board definitions. Of the 296 non-deferred entries, 12 carry the “Approved board” label, 171 “Proposed board”, 10 “Layout brief”, 6 “State proposal” and 97 “Shared view”. The other 77 are marked “Deferred”.

The [coverage inventory](coverage.csv) includes all 373 entries in the export’s original order, preserving repeated addresses for distinct states and views. It uses the English titles from the bilingual source to identify entries. It records each board’s source and screenshot references, literal address matches in checked-in route sources, and exact method/path matches in the tenant and operator OpenAPI documents. An empty literal-source cell can also arise from nested route declarations. All 857 listed method/path occurrences exist in the bundled API documents. This checks contract coverage. A passing user journey also requires a mounted handler, enabled feature, authorized session, working persistence and usable screen.

271 non-deferred entries reference a built screenshot. The other 25 comprise 15 proposed boards and 10 layout briefs. The screenshot records do not identify a tested Git revision. All six planned screens have route declarations in the PR. The export, PR body and route inventory provide insufficient evidence to certify every non-deferred screen or twelve end-to-end backend capabilities as shipped.

## Release claims

| Claim | Verified evidence |
|---|---|
| Console is the default | The server setting and browser defaults select Console on the PR. Existing preferences can select Classic. |
| Emergency rollback is platform-wide and instant | The API command is tenant-scoped and requires role-management authority. At the reviewed revision the Design D shell does not consume the emergency setting. PR 932 contains the cross-session repair, verified below. Per-browser persisted selection also means a remote change needs to reach the browser before it can take effect. |
| Merge automatically deploys production | Release admission and platform validation run on dev. The promotion workflow requires a successful platform run and release-gate evidence for its candidate revision. Both environment descriptors select the host target. This repo publishes the release revision for a host consumer. Successful host receipt, rollout and recovery require separate operational evidence. |
| Continuous Classic and Console parity | The scheduled and manually triggered live workflow exercises Chromium and Firefox suites. The release tests include explicitly marked Classic journeys. An assertion of full parity across every board would require an experience-by-journey coverage matrix. |
| Six wording changes are all that remains for counsel | The source annotations also ask for decisions that can change behavior. In p4 the exit-settlement date is one day apart under the two proposed counting rules. Another p4 entry leaves applicability and deadlines of workplace-closure filings open. The export establishes neither approval nor that each decision can be implemented by replacing one translated string. |
| Nine worktrees can be removed safely | Nine matching worktrees exist. The production-cutover worktree contains eight modified files at this snapshot. A clean worktree can still have unique commits, so reachability from the final merged history must be verified before removal. |

The hosted PR 930 run at this revision failed the web job, three UI-state shards and core browser journeys. The core job recorded a ten-minute Home benchmark timeout and a WebKit registration timeout. PR 931’s hosted web job also recorded a jump-palette timeout. A green local suite or an earlier run cannot establish release readiness for either revision. [PR 930 CI](https://github.com/oyatie/console-next/actions/runs/46095042337) · [PR 931 CI](https://github.com/oyatie/console-next/actions/runs/46098511014)

## Deferred implementation

The inventory enumerates all 77 deferred entries. The first implementation slice is the audit evidence register. It uses the existing tenant-scoped evidence list, detail, verification and hold operations. Six PostgreSQL runtime-role checks have passed for this slice, including digest mismatch, tenant isolation, cursor stability and distinct approvers on release. Browser qualification and PR integration are tracked separately from the design status recorded in the CSV.

## Follow-up evidence

- [Cutover fixes, PR 932](https://github.com/oyatie/console-next/pull/932) contains the tenant emergency rollback repair. A release-backend Chromium test used two independent passkey sessions. Both observed the override. An open draft survived activation, reloading retained Classic, and the authorized operator cleared the switch from Classic Settings. The saved personal Console choice returned without a reload. A fresh browser with no cached tenant state learns the setting at its first authenticated workspace read.
- [Evidence register, PR 933](https://github.com/oyatie/console-next/pull/933) implements the four evidence operations. Five Chromium and five Firefox journeys passed, alongside six database tests. All 409 tests in the eleven files flagged by the first broad local run passed when rerun with two workers and their original timeouts.
- [Payroll outlook, PR 934](https://github.com/oyatie/console-next/pull/934) at `258acc7a3e` forecasts from explicitly entered historical KRW totals. The default build omits analytics. The analytics-enabled build checks the caller’s KpiRead authority. Eight browser journeys and real API tests with both builds passed.
- The product disposition for regions retires standalone creation and renaming. The command validator enforces this decision before insertion, and legacy closure remains a compatibility operation. The board lists those actions as future work. Entry 153 is superseded by the accepted workplace model. Existing identities and supported closure commands retain their historical meaning. [Product disposition at the reviewed revision](https://github.com/oyatie/console-next/blob/aa58f9ae0d60b5fdf5696ec5a66d5f056c5221fe/docs/product/capability-dispositions.md#organization-changes)

- The [deferred inventory](deferred.csv) records the results of dispatching each of the 363 listed HTTP operations to real compiled routers. The full build mounted all 363. The default build mounted seven, covering object lifecycle and legacy regions. A mounted write still requires appropriate authority and applicable state. The inventory identifies each method, build feature and product disposition.
- [Findings triage, PR 935](https://github.com/oyatie/console-next/pull/935) adds the deferred audit worklist. Two simultaneous PostgreSQL decisions previously both reported success. The repair records one decision and one audit event, and returns a conflict for the competing decision. The feature branch exercised 12 browser journeys.
- The cutover Home benchmark originally waited for ten minutes even with employee rows rendered. Three fresh measurements from the production build, with 2,000 imported employees, reached the first rendered rows in 351–664 ms against the existing 2,000 ms limit. The WebKit first-run journey now passes registration and checks the actual outcome of a closed filing on a compact screen.
- The Ops promotion board describes optional sign-off. The service at the reviewed head reports Watching with zero sign-offs and requires an affirmative verdict before reporting Ready. This release audit preserves the implemented requirement. Missing freeze samples could previously report Ready, and a direct request could generate a hand-off for a digest outside the preview. The service in [PR 932](https://github.com/oyatie/console-next/pull/932) checks the preview digest, release gates, operator feedback, sign-off and fresh freeze evidence before writing a hand-off. The regression tests cover empty, future, stale and invalid measurements, a mismatched digest and the absence of a receipt on refusal.
- The first hosted release-gate run on PR 932 refused four migration classifications. The declarations now identify the affected access, workflow, recovery and realtime behavior. The full migration-safety test suite passed locally with these changes.


## Verified follow-up work on 2026-11-28

| Surface | Verified result | Review |
|---|---|---|
| Dev directory performance | The previous Firefox mark could fire while the roster was hidden. The visibility-aware hosted check measured 2,072 ms against a 2,000 ms limit. The saved-draft journey also raced its receipt navigation. A delayed Firefox replay failed before the receipt change and passed afterward. | [PR 931](https://github.com/oyatie/console-next/pull/931) |
| Desk clock-out | The write handler now resolves the employee’s current attendance policy. The self endpoint reports that same decision to both experiences. A failed attendance read previously offered a clock-in action. PostgreSQL and HTTP tests cover default refusal, inheritance, a person override and command replay. | [PR 932](https://github.com/oyatie/console-next/pull/932) |
| Team and dispatch | The direct team uses the linked organizational unit ID. Counts and contract end dates use the scoped query before pagination. Dispatch links open the addressed offer. | [PR 936](https://github.com/oyatie/console-next/pull/936) |
| Pay group membership | A later hire prevented a two-group payroll preview. A dated assignment now makes the hire payable. A separate test reproduced retroactive reassignment of an employee already present on a closed, historical sole-group roster. The repaired command refuses the reassignment. | [PR 938](https://github.com/oyatie/console-next/pull/938) |
| Personnel request links | A link to a request outside the first 20 rows silently lost the selected record. Both experiences now query that ID under the existing server access rules. PostgreSQL and browser tests cover unavailable records and recovery after a failed read. | [PR 939](https://github.com/oyatie/console-next/pull/939) |

Fourteen of the 77 original deferred entries have implementations on the cutover branch. Entry 153 is superseded by the workplace model. The remaining 62 need implementation and qualification. The personal evaluations route passed seven PostgreSQL tests, eight browser journeys across devices and experiences, and the full local web gate. The restricted register requires a signed-in tenant session and explicit clearance. [Personal evaluations](https://github.com/oyatie/console-next/pull/944) · [Restricted register](https://github.com/oyatie/console-next/pull/945) · [Deferred inventory](deferred.csv)

At 07:00 UTC on November 28, the published cutover head still had six failed checks. The published #931 head had passed its web build and core browser journeys. Database and UI qualification remained open. The dev database run failed three shards at `c882151977`. Local integration checks covered 421 route and authorization cases and the full-feature Rust lint pass. Combining the payroll branches also exposed two locale catalogs over the repository's 300-line limit. [Cutover CI](https://github.com/oyatie/console-next/actions/runs/46095042337) · [#931 candidate](https://github.com/oyatie/console-next/actions/runs/46110644578) · [dev database suite](https://github.com/oyatie/console-next/actions/runs/45874449397)

The four hosted PostgreSQL shards on #931 at `9f160691fa` all passed. The candidate still failed UI shard 2. The follow-up at `3016d62c6e` carries the phase-banner repair. The hosted Firefox directory benchmark on the export experiment recorded 1,833 ms and 2,143 ms against the unchanged 2,000 ms requirement. [Database qualification](https://github.com/oyatie/console-next/actions/runs/46110644512) · [Firefox measurement](https://github.com/oyatie/console-next/actions/runs/46119354999)

The roster and exits list fetched sensitive employee detail when a pointer rested on a row or keyboard focus moved through the list. Their backend handlers record successful reads as personnel access. Four browser cases reproduced the unsolicited reads. The repair passed five cases in Console Chromium and five in Classic Firefox, including a permission change before selection. [Personnel access repair](https://github.com/oyatie/console-next/pull/946)

The hosted release gate for personal evaluations also identified a branch check inherited from the consent register. The navigation hint now checks for overlap between the effective grant and the employee's branch scope. The ledger and CSV handlers still authorize the requested branch. Nine PostgreSQL or HTTP tests and seven service tests passed, including disjoint and insufficient grants. [Consent register](https://github.com/oyatie/console-next/pull/940) · [Hosted gate evidence](https://github.com/oyatie/console-next/actions/runs/46117410206/job/140897808155)

Evaluation cycle administration requires organization-wide authority. A PostgreSQL HTTP test reproduced a branch-only administrator receiving the navigation grant before the correction. Evaluation now requires enrollment, an effective tenant preference and permission for the object or assignment. Fifteen application tests across the two build profiles passed, along with seven settings registry tests, four settings database tests and 24 full-profile OpenAPI checks. [Policy PR 949](https://github.com/oyatie/console-next/pull/949)

The benefit catalog enforces resource scope for branch items and organization-wide scope for changes to organization-wide items. Calendar publishing allows personal events, requires the target branch for department events and requires organization-wide authority for tenant or team publication. Twelve calendar journeys passed across Chromium and Firefox. [Benefit catalog](https://github.com/oyatie/console-next/pull/947) · [Calendar](https://github.com/oyatie/console-next/pull/950)

The combined #930 repair and #931 rehearsal passed 7,819 frontend assertions in 886 files and 216 downstream checks. Two frontend assertions and one downstream check were skipped. At 09:33 UTC, #930 still had six hosted failures at its published head, the current #931 candidate and database workflows were unfinished, and the original dev database run still had three failed shards. The required request-contract gate proposed for dev passed all 118 local checks on the original dev inventory. [Cutover](https://github.com/oyatie/console-next/pull/930) · [Dev repair](https://github.com/oyatie/console-next/pull/931) · [Request contract gate](https://github.com/oyatie/console-next/pull/951)

### PostgreSQL regressions found during cutover

The four-shard run on `20560f367a` exposed failures that the web and backend unit suites had passed. [Database run](https://github.com/oyatie/console-next/actions/runs/46143142057)

| Surface | Failure and verified repair |
|---|---|
| Document retention | Closing a legal entity made its retained settings and those of its workplaces unreadable. The historical query now resolves their tenant-owned scope chain. The live registry and database write guard still reject closed scopes. |
| Attendance policy | Ordinary members received the registry’s clock-out setting in addition to the employee-specific decision on the attendance endpoint. Both Console and Classic read the employee-specific decision. The registry now keeps this setting behind settings access. |
| Access catalog | The overtime decision feature was missing from the PostgreSQL catalog, preventing an explicit grant. A forward migration registers the key. Its upgrade test verifies that existing role permissions survive and the new permission can be granted explicitly. |
| Inbox deadlines and paging | The inbox changed statutory dates after the source had calculated them, including moving a Saturday due date to Monday. A setup item could also produce a cursor the API refused on the next page. The inbox now retains the source date and accepts the cursor it emits. |
| Privacy and imports | The privacy intake fixtures omitted the independently verified identities required for the decision. The HR import fixture supplied an empty dry run. The repaired tests exercise both authorization outcomes and verify the stored event and audit result after an acknowledged import. |

### Cutover database and merge-queue findings

The insurance filing rank repeatedly looked up the same employee roster when loading the inbox. The hosted 2,000-person fixture measured 313 ms p95 against its 300 ms budget. After the query change, all 3,785 hosted database tests passed, including the original latency, pagination and tenant-isolation assertions. A separate shard had exhausted its two-hour job limit after cold builds took 82 minutes. The matrix now allows 150 minutes for builds and tests. [Database failure](https://github.com/oyatie/console-next/actions/runs/46157140358) · [Passing database suite](https://github.com/oyatie/console-next/actions/runs/46169325215)

The first-run and support-reference journeys on Chromium run in the merge queue. The queue reported three control movements on the same source tree that passed the PR workflows. [PR checks](https://github.com/oyatie/console-next/actions/runs/46169325320) · [Queue browser evidence](https://github.com/oyatie/console-next/actions/runs/46180687717/job/141091315002)

| Area | Verified behavior and repair |
|---|---|
| Workspace tabs | Reusing a tab for a route with a different title moved its close button by 20 px. A stable width now keeps the close and new-tab controls in place. |
| Employee card | Loading unit navigation moved the record actions by 229 px in a controlled browser run. The switcher now appears beside the breadcrumbs. Actions wait for the required reads, and the correction group again has an accessible name. |
| Operator support lookup | On an empty tenant list, the lookup action moved 202 px while loading. A second, collapsed disclosure inside the dialog also hid its input. The action keeps its position, and opening either platform lookup dialog now exposes the form immediately. |
| Tenant group invitations | A signed-in employee outside the tenant ops group received a passkey challenge for an action they could never take. The endpoint now checks membership before requesting the assertion and rechecks it when recording acceptance. PostgreSQL integration tests distinguish a forbidden employee, an invalid session, an eligible holder who still needs to step up, and successful acceptance. |

### Tenant module controls under review

Evaluation, benefits and the internal calendar each require operator enrollment, an effective tenant-wide preference and the caller's existing authority. The preference defaults on for enrolled tenants. Enrollment migrations activate zero tenants. Calendar creation persists an internal event and its two audit records. The policy starts no invitation, mail or delivery worker. A disabled calendar removes its events from the workbench. A disabled benefits catalog also closes the catalog item's generic lifecycle endpoints. The 24 combined Chromium and Firefox journeys and the PostgreSQL admission and replay tests passed locally. [Evaluation policy](https://github.com/oyatie/console-next/pull/949) · [Benefits and calendar admission](https://github.com/oyatie/console-next/pull/952)

Entry 65 adds the compliance framework, regulation, obligation and control registers. The six catalog commands retain separate management authority. Branch-scoped users can work with obligations in their authorized branch. The service checks the selected site belongs to that branch. Personal rights and statutory reads keep their independent access.

### Consulting entries 67 and 68

The default build mounts the register and engagement record for enrolled tenants with the module enabled. An organization-wide read grant opens stored engagements. The independent management grant allows creation and recording diagnostics, findings, initiatives, observations and stage changes. A create-only operator receives a receipt. The register lists authorized customers. Operators review exact document versions, admissible evidence originals, effective published ontology instance revisions and versioned reporting KPI definitions using each source's permission. A reviewed revision retains its tenant, reviewer, timestamp and audit record. Retrying the same revision returns its binding. Governed tenant role versions can grant engagement reads and management separately under the platform’s existing approval and effective-date rules. Corrections to a diagnosis or finding append an immutable version and reason, preserving earlier material and the records that relied on it. Transitions requiring approval use the selected engagement's unused four-eyes approval.

PostgreSQL verification covered both build profiles, cross-tenant isolation, evidence kinds and option pagination, independent read and manage grants, approval consumption, terminal-state concurrency and replay. The previous terminal trigger allowed a parent to close with a child transaction still open. A shared parent lock now protects that check through commit. A measured engagement can record its first observation and close after evidence arrives. A transition can attach an approval only while consuming the corresponding four-eyes decision.

Entry 66 adds the compliance evidence worklist. Tenant-wide reviewers can inspect binding provenance. Proposers can link evidence to a control, and authorized managers can accept a proposed binding. The service records one audited transition on acceptance and preserves its original reference and digest.

### Reporting entries 282 and 283

The default build serves the internal KPI register and work diary for enrolled tenants with an effective reporting setting. Each board uses its own scoped permission. KPI totals cover approved work orders, scheduled inspections and emergency dispatches in the selected UTC period. Each diary keeps the generated source notes, the revision reviewed by the operator and the confirmed content. The database enforces separate diaries for each organization, date and branch scope.

Local PostgreSQL checks exercised concurrent first reads, stale saves and confirmations, command replay after enrollment withdrawal and a 10,001-row report. Chromium exercised editing, confirmation, lost replies, stale drafts, read failures, layout and accessibility in Console and Classic at 390 and 1440 pixels. [Routed PostgreSQL tests](../../../backend/app/tests/report_board_admission.rs) · [Large-volume KPI test](../../../backend/crates/reporting/adapter-postgres/tests/support/kpi_totals.rs) · [Chromium workflows](../../../e2e/mock/report-boards.spec.ts)

### Korean product decisions approved November 29, 2026

| Area | Accepted product behavior | Qualification |
|---|---|---|
| Recorded work after rejected overtime | Preserve the request and time record, resolve the disputed amount per employee, and pay undisputed amounts on schedule. | Exercise payroll cutoff, correction and replay against actual pay inputs. [Overtime work rule](../../product/overtime-work-rule.md) |
| Exit settlement | Use the company’s applicable settlement or payroll schedule for each payable amount. A regular pay date inside the legal window stands. When that payment would arrive too late, require an earlier off-cycle payment that clears within the legal limit. Keep the statutory outer deadline separate from the scheduled payment date. An unresolved item must leave undisputed amounts on schedule. | Verify the effective legal rule, including the midnight exception and end-of-period holidays, before labeling a date legally due. [Labor Standards Act Article 36](https://elaw.klri.re.kr/eng_mobile/viewer.do?hseq=75092&key=&type=new) · [Civil Act Article 157](https://www.law.go.kr/lsLinkCommonInfo.do?chrClsCd=010202&lsJoLnkSeq=1019421805) |
| Workplace closure | An internal team closure creates zero filings. Closing a registered establishment creates a checklist against its actual tax and insurance registrations. Each applicable filing has an owner, a deadline source and a receipt. | Verify each registration’s filing rule, including the tax authority’s “without delay” rule for an actual business closure. [National Tax Service](https://www.nts.go.kr/nts/cm/cntnts/cntntsView.do?cntntsId=7780&mi=2371) |

Imported overtime and approved attendance for the same employee, interval and pay component must settle once. A verified difference posts as a linked adjustment. A monthly total alone requires reconciliation. [Overtime settlement decision](../../product/overtime-work-rule.md)

These decisions establish product intent. Legal verification and end-to-end implementation evidence are separate release records.


### November 29 candidate verification

Entry 95 now opens the assigned employee or manager review from My evaluations. The workflow covers manager goals, draft grades, supporting evidence, submission and a receipt. A reload rereads the task list. Chromium and Firefox exercised both assignments against a mocked service. The evaluation-enabled server passed its cycle, task-access and navigation suites against PostgreSQL.

Payroll transfer scheduling starts with the company run’s pay date and accepts a future transfer time that day. Income tax uses the withholding date. Pension uses its assessment month. A June period paid July 1 retains the June pension cap in PostgreSQL. Legacy runs with no pay date retain their existing calculation basis. The run console also pages through exceptions and payslip deliveries. Its browser regression opens the 51st employee’s overtime exception and returns to the first page.

Exit settlement now uses the company pay calendar and the verified outer deadline for each payable component. Payroll creates a dedicated run from the reviewed statement and receiving destination. An independent approver reviews the amount, and an operator records the bank result. Only a paid receipt updates the matching exit item. [Exit payment service](../../../backend/crates/hr/adapter-postgres/src/exits/payment_run.rs) · [Receipt verification](../../../backend/crates/payroll/adapter-postgres/src/pay_groups/exit_payment_receipts.rs)

The payroll run accepts verified wage sources for named employees, checks an overtime interval against attendance evidence, and records its component, imported amount, entitlement, prior payment and amount due. A PostgreSQL journey pays ₩50,000 once, rejects a simultaneous second claim and links a later ₩5,000 correction to the original payment. Operators can download these receipts from the employee preview. [Settlement ledger](../../../backend/crates/payroll/adapter-postgres/src/lifecycle/overtime.rs) · [Runtime journey](../../../backend/crates/payroll/rest/tests/support/run_overtime_settlement.rs)

Local verification uses test data. Payroll production qualification requires the signed, effective rate-table validation and release evidence.

Entry 274 serves enrolled tenants at `/polls`. A PostgreSQL lifecycle test covers audience authority, option revisions, repeat voting, closure and anonymous history. Six Chromium journeys on Classic and Console cover the author workflow and a member recovering their saved selection after reload on desktop and phone. The mobile browser checks mock the passkey ceremony.


## Equipment registers

Entries 87–92 use the registry, financial, work-order lookup and 3R rental services in the default tenant image. The equipment module requires tenant enrollment. The tenant setting can suspend access, and administrators assign register, import, ledger, quote or rental workflow grants through access roles. Existing authorized roles retain their server-side permissions within the enrolled module.

The register supports exact lookup, search, profile changes, version rollback, passkey-governed actions, substitutions, ownership approval, costs and quotes. An XLSX import reports individual row findings. Rental unit and case registers filter by authorized branch before searching and paging. The original organization-wide list remains available to authorized integrations. Rental operators can register units, quote cases, obtain independent approval, record delivery, conduct inspections, assess an outcome and close the case. The API verifies branch scope for each write and checks the observed revision before applying a Design D equipment profile change.

The native admission, 3R, registry API, work-order lookup and equipment-admin tests exercise an isolated PostgreSQL instance. The equipment and equipment-finance browser suites cover both shell modes with deterministic API fixtures. Site-specific enrollment, permissions and operational data come from the tenant.

## Work orders and daily plans

Entries 320, 321 and 323 serve enrolled tenants in both shells. Branch-wide grants and assigned-worker grants use the same visibility rules for list counts, detail, related requests, workflow context and plan choices. A work order supports classified intake, mechanic and approver assignments, reports, rejection, bound-passkey approval, target changes, outsourcing, P1 initiation and cost settlement. The server checks the displayed revision before applying a Console intake, priority or assignment change. Settlement review requires a different user from the submitter. Final completion uses the recorded evidence verification state.

Daily-plan authors select named people and work orders within their authorized branch. Organizers can prepare plans for a mechanic with plan review authority in that branch. Employees submit their own plan for review, and reviewers approve or return it. An approved plan can be confirmed. The native admission and maintenance tests cover PostgreSQL permissions, transitions, conflicting edits and durable readback. The work-orders and work-order-decisions Chromium suites use deterministic API fixtures in Console and Classic.

Entry 322 retains its separate dispatch profile. An eligible worker can respond to a P1 offer in the default image. Timer processing, the configured push delivery service and genuine evidence storage are deployment dependencies.

## Post-cutover updates (2026-12-09)

- **Classic and Warm clear retirement:** Both Classic (`baseline`) and Warm clear (`warm-clear`) shells, stylesheets, tokens, and browser suites have been retired from the shipped web application. Console is the sole shipped experience; `apps/web/src/experience/dom.ts` resolves any legacy persisted preference (`baseline`, `warm-clear`, `control-room`) to `console`.
- **Removed and synthetic-only routes:** `/payroll/outlook` has been removed from the web application. `/stream-order` is a Vitest-only synthetic test route (`apps/web/src/routes/session-stream.test.ts`) verifying loader/stream ordering and is not part of the production route tree.
- **Shipped enterprise Console surfaces:**
  - **Organization, governance, and integrity:** dated head appointments with acting and co-head roles, approval policy configuration with business-day due rules and delegations, approval return flow, organization change undo, and the branch-scoped integrity module with self-approval finding detection.
  - **People, onboarding, inbox, and communications:** as-of employee roster queries, extended personnel card fields, onboarding step owners, inbox comments, notifications bell promotion, leave workflow refinements, and audit log exports.
  - **Attendance and payroll:** attendance punch batch import, month-close guard, planned-vs-actual summaries, payroll documents/bulk/print actions, retroactive pay adjustments, Labor Standards Act Article 48 wage ledger, bank transfer batch export, balanced double-entry GL journal export, and 2027 provisional statutory rate tables.
