# Backend build profiles

`backend/app/Cargo.toml` owns the feature lists. The default `mvp` profile includes
the always-on organisation and HR core plus attendance, leave, payroll, inbox, notifications, benefits, internal sales, evaluation, calendar, consulting, inspections, integrity, notices and the compliance catalog.
The `equipment-console` feature mounts the equipment register, imports, cost and quote endpoints and 3R rental operations. Provision the tenant’s equipment release module, then assign scoped access roles. The tenant setting can disable the module. Purchasing retains its separate build and permission requirements.
The default work-order profile serves enrolled tenants at `/work-orders` and `/work-plans`. Scoped grants distinguish branch-wide reads, assigned work, intake, assignment, review and planning. P1 alert delivery and employee responses run with the dispatch worker. The dispatcher queue, candidate search and forced assignment require the separate `dispatch` profile.
Inspection scheduling and mechanic rounds require tenant enrollment. Branch grants control who can manage schedules, and only the assigned active prevention mechanic can complete a round.
Consulting requires an active tenant enrollment, an enabled module setting and separate organization-wide read or management permission. Reviewing a new reference additionally requires access to its source.

The `reporting-boards` feature mounts the enrolled tenant KPI report and work diary. Scoped KPI access and daily plan review are independent. Operational summaries and workbook exports require the extended `reporting` feature.

The dedicated `calendar` feature mounts the internal calendar events route for enrolled tenants. The `polls` feature mounts internal ballots with a separate tenant enrollment and the `module.polls.enabled` opt-out. Mobile voting requires a passkey assertion bound to that ballot. Workflow studio and workspace workers require the separate `workspace` feature.
The default `support-desk` feature serves the enrolled staff queue and authenticated customer intake. The session supplies the tenant. The separate `support` profile owns field-site reads and the storefront intake route, which requires an explicit host tenant.

The benefit catalog requires an active benefits enrollment and an enabled
tenant setting. Catalog viewing and management retain separate permissions.
The `sales-internal` feature serves the authenticated listing and inquiry boards.
Sales management requires an active sales enrollment, an enabled tenant setting
and the sales management permission. The `sales` feature additionally mounts
the existing public storefront routes in deployments that select it.
`full` enables the other modules. A module compiled out of a profile exposes no
routes or periodic loops.
Migrations always apply to the shared schema, regardless of enabled features.
Privacy rights filing and own-history APIs are always-on self-service capabilities.
The default `compliance-catalog` profile includes catalog and evidence operations.
Location, compliance oversight streams and statutory loss codes require `compliance`.
Console route telemetry ingestion is available only in `full`; the default
release build exposes no telemetry ingestion route.

Before promoting a module into `mvp`, review its feature dependencies, route mounts,
worker loops and state initialization; test its routes and isolation, and confirm
the default build still excludes unrelated modules. `dev-auth` remains opt-in and
is excluded from `default`, `mvp` and `full`.

## Release toggles

`CONSOLE_RELEASE_TOGGLES` lists the screens released on a deployment; an unlisted or misspelt name stays off. While a toggle is off, the server also refuses the routes its release gate lists under that toggle with `403 feature_not_released`, after authentication, so an anonymous request still gets `401`. Routes the gate does not list answer as usual.

`attendance-self-clock` also decides what happens to a clock event of a month that payroll has locked. While it is off, the server refuses the event with `409 period_locked`. With it on, the server keeps the event. Where pay may be due for the day, it answers that HR takes it over and marks the day for the person and for HR, until a record holds it or HR keeps the record there is. Turn the toggle on only on a release where all of these hold:

- Each payroll run asks about every day clocked after its lock for which pay may be due, whether the day has no record or one that leaves the clocked time out. A run asks today only about planned days without any record, and only for people paid by the hour or the day.
- Overtime inside the schedule marks the day for fixed monthly pay too: a week past 40 hours, and a part-time contract with fewer hours than the schedule. The server marks every day clocked as scheduled in such a week, and such a day by itself where it is longer than the contract's.
- No press that records many days as scheduled takes a day that has clock times and no record. The month timesheet and the day board skip such days, name their number and leave them to HR. Times typed by hand, such as 9-18, go onto every selected day on purpose, clocked or recorded.
- Each payroll run lists the days off that somebody clocked and nobody recorded, with their minutes, for fixed monthly pay too: work on a day off is owed on top of it. The run leaves them out of pay and lists them again on every later run until they are decided. Today a close lets such a day through with no minutes, and no run names it.
- In a month that is still open, a record does not hide what was clocked after it. Today a day recorded as scheduled at noon does not show a clock-out at 20:00, and because that came before the close, no list names the day afterwards. Until then, record a day only once it is over and everybody has clocked out.

Two toggles also hold role-line domains: `integrity-findings` (the integrity domain) and `leave-approval-grants` (the leave domain). Until a toggle is on, no role can be granted its domain. `leave-approval-grants` also opens the screens that use the leave domain: with `approvals` on, waiting leave requests appear in the approvals inbox and on Home for the people who can decide them, and can be approved there one by one or in bulk. People can then also withdraw their own request while nobody has decided it; a release from before that cannot list the leave of a person who withdrew one. Turn either toggle on only once the release that came before these domains is no longer a rollback target: that release fails the whole role list when a role holds a line in a domain it does not know.

## Tenant activation for additional modules

A module may become default-on for tenants whose plan includes it after its server routes, navigation, tenant isolation and opt-out have passed release qualification. Start with designated tenants. Preserve each tenant's explicit choice when the platform default changes. A missing entitlement, a disabled tenant setting or a failed policy read must withhold the module.

Resolve admission on the server before returning protected data, accepting writes or replaying receipts. The same decision governs discovery, exports and background jobs. Each operation still requires its own role, resource scope and effective date. Record who changed the tenant setting and when it took effect.

Location collection, external delivery, financial posting and other consequential effects require their own explicit authorization or activation. A tenant opt-out stops new work. Define how pending operations, historical records and legally required self-service access continue before promotion. Published candidate artifacts and Cargo features describe what the build can serve.

Payroll promotion decision (2026-11-02): the owner approved payroll in the
production build for closed alpha, enabled by default for all tenants. No tenant
override rows are created; existing overrides continue to apply. Readiness also
requires the payroll feature to be compiled in. Payroll APIs enforce module
admission through Cedar before their existing scope and operation decisions.
The shared inbox omits payroll reviews when the module is disabled or tenant
pay:edit is absent; legacy titles alone do not grant access.

Promotion review: payroll enables only the existing payroll REST and PostgreSQL
adapter dependencies. Its routes and route inventory use `cfg(feature = "payroll")`;
state is initialized at the route mount. Payroll adds no periodic loop: the
workflow outbox drainer still requires `workorder`, which remains outside `mvp`.
OpenAPI fragments and payroll integration tests remain part of the payroll REST
crate; the full OpenAPI drift suite checks the generated contract. Default-build
surface tests cover payroll availability and unrelated-module isolation; the
same tests without default features prove compiled-out payroll stays hidden.

Leave and inbox promotion review (2026-11-20): `leave` enables only the
`console-leave-rest` dependency (`console-leave-adapter-postgres` and
`console-leave-domain` were already non-optional for the HR core and
`LEAVE_COMMAND_DATABASE_URL`), and `inbox` enables only the `console-inbox-rest`
dependency (`console-inbox-adapter-postgres` and `console-action-inbox-application`
were already non-optional). `routes/people.rs` (`mount_leave`), `routes/comms.rs`
(`mount_inbox`), `routes/surfaces.rs` (`CONFIGURED_ROUTE_SURFACES`), and
`tests/openapi_drift/route_sources.rs` (`CONFIGURED_ROUTE_SOURCES`) gate both
surfaces under `cfg(feature = "leave")` and `cfg(feature = "inbox")`. Shared state
(`PgLeaveStore`, `PgInboxStore`, `LEAVE_COMMAND_DATABASE_URL`, and `policy_step_up`
for passkey receipt confirmation) is initialized at the route mounts and `TenantDeps`,
and neither module introduces any periodic loop in `run/worker.rs` or `run/serve.rs`.
`dev-auth` remains excluded from `default`, `mvp`, and `full` (verified by
`console-gate-dev-auth-absence`), and `mvp_build_surface` verifies `leave` and
`inbox` route availability in `mvp` alongside unrelated-module 404s and
`--no-default-features` compiled-out isolation.

Integrity promotion review (2026-12-09): `integrity` enables only the existing
`console-integrity` dependency, mounting `/api/v1/integrity/findings` and
`/api/v1/integrity/findings/{id}/triage` under `cfg(feature = "integrity")` with
no periodic worker loops. Admission requires tenant enrollment in
`release_modules` (`integrity`) and an enabled `module.integrity.enabled`
tenant opt-out setting (`TenantModule::Integrity`). Access is granted solely
through Cedar `integrity` domain/level tags (`integrity::view` and
`integrity::approve`) scoped by branch or tenant-wide (fixed role titles no
longer confer implicit access), and reviewers are always excluded from seeing or
triaging findings about themselves. Self-approval detection writes idempotently and best-effort inside a savepoint
via `run_best_effort_finding_tx` across org-change sole-holder approvals,
self-prepared attendance month closes, and self-prepared or own-line payroll
approvals so finding writes never block or fail a decision.

Notifications promotion review (2026-12-10): `notifications` enables only the
existing `console-notifications-rest` dependency (`console-notifications-adapter-postgres`,
`console-notifications-application`, and `console-notifications-domain` were
already non-optional for HR and workflow sinks), mounting the nine
`/api/v1/me/notification*` endpoints under `cfg(feature = "notifications")` with
no periodic worker loops. Admission requires tenant enrollment in
`release_modules` (`notifications`) and an enabled `module.notifications.enabled`
tenant opt-out setting (`TenantModule::Notifications`): unenrolled or opted-out
tenants receive `403 module_disabled` on `/api/v1/me/notification*` and
`/api/v1/me/authz` omits `served_notification_center`. Every route binds the
recipient strictly from the authenticated principal so users only list, read,
mark, or configure mute policies for their own notifications. `mvp_build_surface`
verifies unenrolled `403 module_disabled`, enrolled `200`, and `--no-default-features`
compiled-out `404` isolation.

## Optional module enrollment

An installation serving the evaluation build admits evaluation requests only for an enrolled organization. The tenant-wide setting `module.evaluation.enabled` defaults to true for that organization. An administrator can schedule an opt-out in Settings → Operations. Cycle management and cross-person ledger access require organization-wide authority, which a tenant grants as a role with an evaluation line held over the whole company. A review needs no grant: the subject's own account and the reviewer named at enrollment work on that subject's reviews, provided the account is linked to an employee. No workplace membership is needed either, and the reviewers read only their own review: the other review, the calibration and the final grade stay with cycle readers. A cycle reader enrolled as a subject reads their own subject, or another record of the same person, only as its reviewer does, and cannot calibrate it. The My evaluation tasks entry appears only to an account that an enrollment in a cycle not yet finalized or archived names as subject or manager; the list itself answers every account, empty when nothing names it. Enrollment creates no cycles, assignments or notifications.

The benefits catalog and internal calendar are separately enrolled as `benefits` and `calendar`. Each enrolled tenant can opt out using `module.benefits.enabled` or `module.calendar.enabled`. The feature routers, their navigation, the benefits lifecycle routes, and the calendar section of the workbench use the same enrollment. Other lifecycle types, collaboration polls and personal tasks keep their own access. Calendar and catalog enrollment creates no event, benefit, worker, notification, invitation or mail.

Deployments built with the `mail` feature expose tenant mailbox configuration at `/settings/mail` to operators with `MailAccountManage`. Configure incoming and outgoing connections separately. Changing a server, port, security mode or login requires a new credential for that connection. Operators can test the saved connections from the same screen.

The release operator uses an individually attributable database session with deployment privileges and the approved change reference to record enrollment. The realtime service suppresses maintenance events from a direct login as the migration account `console_app`. Bind the organization UUID, module key, decision and reference from the approved change. Execute this transaction with psql variables `org`, `module`, `enabled` and `change_ref`. Release migrations register supported module keys in `release_modules` after their tenant opt-out settings exist. The initial keys are `evaluation`, `benefits` and `calendar`. A later release inserts its own key without modifying other registrations. Check the returned decision against the request. Reusing a reference for a different decision requires a new change. The operator role must have access to the confirmed tenant. The application runtime can only read that tenant's history.

```sql
BEGIN;
SELECT set_config('app.current_org', :'org'::uuid::text, true);
SELECT id FROM organizations WHERE id = :'org'::uuid FOR UPDATE;
INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref)
VALUES (:'org'::uuid, :'module', :'enabled'::boolean, :'change_ref')
ON CONFLICT (org_id, module_key, change_ref) DO NOTHING;
SELECT enabled, change_ref, recorded_by, recorded_at FROM tenant_module_enrollments
WHERE org_id = :'org'::uuid AND module_key = :'module'
ORDER BY revision DESC LIMIT 1;
COMMIT;
```

Withdrawal appends a disabled decision using a new reference. Requests admitted after that commit, including retries carrying an earlier command key, are refused. In-flight requests can finish. Historical evaluation, benefit and calendar records are preserved. No tenant is enrolled by the migration.

The default `compliance-catalog` feature serves the catalog and evidence-binding API to organizations enrolled in `compliance`. The tenant-wide preference `module.compliance.enabled` defaults to true after enrollment. Catalog enrollment creates no obligation, control, evidence record or notification. Privacy-rights intake, personal location consent, oversight, and the statutory register keep their existing permission and build requirements.
