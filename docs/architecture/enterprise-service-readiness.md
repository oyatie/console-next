<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Enterprise service readiness

**Decision on 21 December 2026 — hold general availability.** A tenant must be able to operate,
recover, get help and eventually leave with its records. Each claim needs a current result on
the release revision, permission boundary and production topology that the customer will use.
A missing result stays open. This extends the [workforce qualification](enterprise-readiness.md).

## What a customer encounters

The 06:54, 08:16, 10:00 and 13:00 UTC checks used anonymous HTTPS reads. Each found nine problems
among twelve checks. Google Public DNS also returned NXDOMAIN for both missing names.
At 14:03, 14:46 and 16:32 UTC the expanded probe found fourteen problems among
seventeen checks. All ten local preview artifacts passed at 16:32 UTC. Docs and
API still failed DNS resolution on each of four public paths. On Status, the history
was stale, active evidence was missing or expired, the two Korean feeds had the wrong
media types and both English feeds returned 404. The three successful checks were
Console HTML, the Ops identity challenge and the Status landing page.

The [publisher handoff](https://github.com/oyatie/console-infra/blob/9797453/docs/status-owner-steps.md)
was unchanged between `7f40196` and `9797453`. It assigns activation to the office cluster
owner. The cluster workload awaits the node mapping, signed image and Pages network
rules. The owner must verify secret custody before promotion. Keep the retired laptop
publication route disabled. The authenticated production interiors,
customer records, service commitments and provider consoles were outside the observation.

| Customer question | Answer and evidence | Demonstration still needed |
| --- | --- | --- |
| Can I trust [Status](https://status.cosskorea.com/)? | No. The page correctly says unknown. [History](https://status.cosskorea.com/status.json) was generated October 19 at 09:23 UTC, with zero samples. [Active health](https://status.cosskorea.com/active.json) had no evidence time or expiry. Korean Atom and RSS returned generic binary media types. Both English feeds returned 404. | Fresh probes from distinct locations, delivery and recovery during an origin failure, bilingual notices, scheduled maintenance, affected-component subscriptions and incident reviews. |
| Can staff run everything from [Ops](https://ops.cosskorea.com/)? | No. The public response was the Cloudflare Access challenge. [Screens](../../apps/ops/src/screens) cover incidents, alerts, changes, jobs, backup requests and drills. [Deployment](../../deploy/README.md), identity recovery, signing, secret custody and status publication also require independent systems. | Exercise each routine operation with a delegated on-call identity, including verification and rollback. Rehearse loss of Ops, the identity provider and the primary region separately. |
| Is [the API reference](https://api.cosskorea.com/) ready? | No public DNS record at the check. The [internal contract](../../backend/openapi/openapi.yaml) includes conditional and platform operations. The [Ops contract](../../backend/openapi/ops.yaml) has a separate audience. | Publish a versioned, reviewed tenant contract with examples exercised by authorized test accounts. Document provisioning, scopes, pagination, retries, limits, errors, webhooks, change notices and migration windows. |
| Can an operator rely on [Docs](https://docs.cosskorea.com/)? | No public DNS record at the check. Repository engineering notes do not establish findability. The candidate includes thirteen Korean and English tasks in the static preview and a searchable guide inside Console. | Verify task completion with first-time Korean and English readers, including mobile and keyboard users. Add release-specific troubleshooting, downloadable templates, role matrices, setup, offboarding, correction and escalation guides. |
| Is [Console](https://console.cosskorea.com/) qualified? | The public HTML loaded. [Local evidence](enterprise-readiness.md) covers real workflows and synthetic load. Department chart, monthly attendance and payroll detail now return the authorized rows in local tests. A billed production cycle, measured usability and recovery remain unverified. | Repeat allowed and denied reads, transfers and payroll reconciliation under production constraints. Verify representative operators finish without assistance. |
| Can a tenant run its entire business here? | There is substantial workforce functionality. Coverage of a supported business process requires its external handoffs, exceptions and closing controls. No complete enterprise operating cycle has that evidence. | Agree a tenant process inventory and system of record for HR, payroll, general ledger, procurement, receivables, inventory, tax, banking, identity, compliance, reporting and any industry-specific operations. Verify every retained external integration. |
| Can tenants open a vendor issue or request a feature entirely in Console? | The new [Console workflow](../../apps/web/src/features/platform-requests/ui/requests.tsx) supports both in the release candidate. Production availability is unverified. The [tenant desk](../../backend/crates/support/rest/src/desk.rs) serves a different audience. | Exercise both categories on a deployed test tenant, measure acknowledgement and resolution, and verify customer visibility during an incident. |

## Operator guide

Open **Account → Operator guide** in a tenant session. Search the guide in the current
Console language and expand a result. The [guide](../../apps/web/src/shell/console/operator-guide.tsx)
ships with the app and shares its [Korean and English source](../../packages/i18n/src/catalogs/tenant-reference.json)
with the Docs preview. Search runs locally. An eligible user can choose **Help and feature
requests** to open the existing private conversation screen. The search term stays out of
the request. Support sessions cannot submit requests on the tenant's behalf.

The guide covers selected tasks, including how to interpret missing dates after a transfer
and how to reconcile a scoped register. Search for `earning_code` to find the
hourly pay example, item and subtotal rounding, and final register comparison.
The same procedure is available in both languages. Search for `review.work_orders` to follow
the policy author and independent reviewer procedures in a test tenant. The example
checks two roles and explains when to reload and repeat a comparison. Switching
languages in the Docs preview keeps the selected topic when visible and leaves the
search text behind. The guide does not replace the full customer manual.
Release the public preview only after checking permissions and examples against the deployed
build. Keep the guide available to signed-in operators during a Docs outage.

## In-Console requests

In the account menu, choose **Help and feature requests → New request**. Tenant users,
including operators, choose support or feature, submit a message, keep the receipt and
return to the same conversation for replies. Each requester sees their own history. An
authorized platform operator opens **Customer requests → Awaiting a reply** in Console.
The worklist shows customer names from the active directory, receipt numbers and first
unanswered times. Choosing a receipt loads that customer's conversation. The customer
selector also leads to previously answered conversations.
The parties can reply or resolve. The requester can reopen. No email or second sign-in is
part of that workflow. A [support access session](../ops/support-access.md) still requires
a separate, explicit decision. The message itself is visible to the support team.

The [HTTP tests](../../backend/crates/platform/platform-rest/tests/platform_requests.rs)
exercise the database, account and tenant boundaries, retry, simultaneous replies, resolution,
reopening and access separation. The [browser tests](../../apps/web/src/features/platform-requests/ui/requests.browser.test.tsx)
exercise the account menu with simulated network responses, including a lost receipt and
an intervening reply. The [served browser journey](../../e2e/platform-requests.spec.ts)
passed on the local build with real passkey sessions and a fresh test database. A tenant
operator submitted a support question, a vendor answered and resolved it, and the operator
reopened the conversation and filed a feature request. The vendor saw both updates.
Repeat on a deployed test tenant before advertising availability.

The [worklist](../../backend/crates/platform/platform-rest/src/cases/waiting.rs) checks
live platform listing and support authority before returning at most 25 receipts. Every
customer's longest-waiting conversation comes first, oldest first, before any customer's
second, so one customer's many requests cannot push the others back. The worklist read audit
records a count; tenant identities, sender names and message text are excluded. Every staff
read of a customer's conversation is audited to that customer, with the conversation and the
number of events read and no message text. Follow-ups preserve the original wait. A vendor
response or resolution removes the receipt. Reopening starts a new wait. A suspended customer
stays in the queue and can still be answered; an archived customer disappears from the queue
and its saved conversation links stop working. Staff still refresh manually.

The [worklist migration](../../backend/crates/platform/db/migrations/20261221200000000_platform_request_waiting.sql)
is an expand: a new table and the function the request writer calls in its own transaction.
It ships with the [event table](../../backend/crates/platform/db/migrations/20261221160000000_platform_request_events.sql).
A writer that recorded requests without the worklist, a release that shipped the event table
alone, leaves no worklist rows. The [rebuild](../../backend/crates/platform/db/pending/20261221200000000_platform_request_waiting.contract.sql)
waits in `pending/` for the following release and restores them, oldest wait first. The
[rebuild test](../../backend/crates/platform/platform-rest/tests/platform_requests/rebuild.rs)
runs that previous writer and reader on today's schema and checks that the rebuild gives the
rows the current writer keeps. The [erasure test](../../backend/crates/platform/platform-rest/tests/erase_after_support_session.rs)
confirms removal of the derived row after approved tenant deletion, and removing an empty
tenant also removes its requests.

A requester can remove the text of their own conversation, and staff can remove a customer's,
for an erasure request or a message that shared too much. Every message becomes a fixed
placeholder; receipts, order and the audit trail stay, and the removal is audited to the
customer. One account can open at most ten new requests in a day; replies and retries are not
counted.

Use **Assignment** to find all unassigned waits, your own or another operator's.
Use **Minimum wait** to select at least one, four or 24 elapsed hours. These are
filters, independent of customer response terms. The server applies both before
the 25-row limit and computes elapsed minutes at read time. Returning from a
conversation preserves the filters and page. Focus returns to the receipt if it
still matches, otherwise to the list heading. A later page that has emptied goes back
to the last page with receipts. **Refresh** restarts from the first matching page and updates
ages. **Clear filters** restores the full queue. The filters apply before the fair order.

A claim can remove a receipt from an unassigned view. If a response is lost,
checking the outcome repeats the same claim. The server answers with the result
it already recorded, or refuses when a colleague claimed first.
The [test](../../backend/crates/platform/platform-rest/tests/platform_requests/triage.rs)
exercises a matching receipt after 25 excluded rows, including elapsed time, a
customer follow-up and two operators viewing the same assignment. Deploy the API
before the browser. Earlier servers reject unknown query fields, so clear both
filters when testing rollback.

Served Chromium, Firefox and WebKit journeys on the local build used separate
synthetic databases and passkey sessions. The operator claimed from the unassigned
list and released from the personal list. After resolution, the customer reopened
the original conversation and submitted a separate feature request. Both appeared
in the queue unassigned. A separate simulated test dropped the claim response at
a position above the client integer limit and confirmed recovery with one claim.

In **Customer requests → Awaiting a reply**, choose **Assign to me** before preparing
an answer. **Assigned to you** confirms the claim. Use **Release assignment** to
return it to the queue. Another operator sees that someone is handling the reply,
without the staff account or message text. Coordinate a handoff before answering
a claimed request. An authorized colleague can still answer if the owner is unavailable.
When the owner's account is disabled or loses its operator role, the reply returns to the
unassigned view. The next claim is audited with the previous owner.
Assignment gives no access to tenant records and sends no customer notification.

A customer follow-up preserves ownership and waiting time. A reply or resolution
ends the assignment. On reopening, a new waiting position prevents a late request
from changing the new assignment. If two people try to claim a reply, the first
committed change wins. Refresh before trying again. Retrying the latest change
with the same actor and version creates no additional audit event. The
[HTTP test](../../backend/crates/platform/platform-rest/tests/platform_requests/assignment.rs)
covers competing operators, account revocation, replay, privacy and reopening.

Apply the [assignment table](../../backend/crates/platform/db/migrations/20261222152000000_platform_request_assignment.sql)
after the worklist and before switching the API. The new browser hides assignment
controls for an older API. On rollback leave the table in place. Old writers still
clear assignments by deleting the parent wait. The platform audit retains the acting
operator, receipt, customer identifier, position, version and action, with no message
or sender name.

A platform reply or resolution creates a generic in-app notification in the same transaction
as the case event for an active requester. The notice has its own source, so muting it leaves account
security notices on. No message, receipt number or staff identity is copied. The tenant needs the notification UI enabled to
see it, and normal mute rules still apply. The private request history stays available without
that UI. Opening a case, a requester reply, reopening and idempotent replays produce no notice.
The operator worklist still requires refresh. No email or external ticket is created.
The served test followed the operator guide to the request form and checked the real
notification inbox after resolution. It received one unread notice without either
message. PostgreSQL tests also verified competing replies and an idempotent replay.

For a feature request, an authorized vendor operator can select **Feature decision**
when sending a reply or resolution. Choose **Under review**, **Planned**, **Delivered**
or **Not planned**, and explain the decision in the message. Use **Leave unchanged**
for a follow-up. Only report delivery after verifying that the feature is available
to the customer. The status of the conversation is independent of that decision.
Closing a ticket alone makes no delivery claim. A resolved feature request still takes a
later decision, for example from planned to delivered. It stays resolved.

The original requester sees the most recent decision on the list and conversation.
Each earlier decision remains attached to its original message. A follow-up or
reopening does not clear it. A tenant user cannot enter a product decision. Ordinary
support requests have no decision field. The [HTTP tests](../../backend/crates/platform/platform-rest/tests/platform_requests/decisions.rs)
check authority, competing content on retry, tenant privacy, revision history and
the audit record. A changed decision needs a new message. Retry an uncertain result
with the original content and identifier only. In served Chromium, Firefox and
WebKit tests, the vendor marked a feature as under review, the requester read it
and the next customer reply retained the decision. Separate browser fixtures
verified exactly one write after a dropped response.

Apply the [nullable decision column](../../backend/crates/platform/db/migrations/20261222153000000_platform_request_disposition.sql)
before deploying the API, then the web client. The client hides the decision control
on an older API. The previous writer can still append ordinary replies. Leave the
column in place on rollback and preserve the decision history. Rehearse the check
constraint on a production-sized copy before promotion.

Before general release qualify cross-shift handoff, decision visibility and response
times. Add escalation, agreed service levels and a retention period for resolved conversations.
Define a separate outage procedure for users who cannot sign in. Keep case content inside
Console and use public Status for communications during a service interruption.

## What an on-call operator can verify

In [Ops → Service health](../../apps/ops/src/screens/health-screen.tsx), compare the public
feed read with the publication, observation and expiry times. A successful read confirms
the collector could parse the feed. It can succeed for an empty publication. The panel
warns on missing evidence, an unsuccessful read, expired evidence and unknown components.
When the evidence is unavailable or expires, the last reported values are struck through.
Internal service metrics remain separate. Use **Refresh evidence** to read the current
snapshot after checking the probes and the publisher. Refreshing the panel does not
publish anything or signal incident recovery. A failed refresh keeps the last values on the
screen and reports the error above them. The publisher, the collector and the API keep their
own clocks, so a publication or read time up to 30 seconds ahead of the API's evaluation still
counts; further ahead is a clock fault and marks the evidence unverified.

In `active.json`, `publication_expires_at` is optional. Absent and `null` both mean the
publication sets no deadline of its own, and `evidence_expires_at` alone bounds it. Console and
the [external probe](../../scripts/check-enterprise-surfaces.mjs) read it the same way. When the
live connection drops and Console cannot verify service health from the feed, its staleness
notice links to Status.

The [browser regression](../../e2e/ops/ops-oc1.spec.ts) advances a mobile browser past
the deadline with the page still open. The warning appears without another request.
A fresh observation clears the warning and retains the reported degradation. Chromium,
Firefox and WebKit passed with simulated collector responses. Independent public checks
and a publisher recovery drill remain necessary.

## Operating model

Use Ops as the default control point for routine platform work. For each action show target,
freshness, impact, required approval, preflight result, idempotent execution, progress, receipt
and rollback. Route actions through constrained service identities. Keep tenant business payloads
in Console. A platform support operator should see only the information a requester deliberately
submitted. Any access to the underlying tenant records is a separate, scoped consent decision.

Keep emergency recovery independent of Ops. Test emergency credentials, infrastructure rebuild,
trust recovery, primary DNS failure, restore, recovery time and data loss against agreed limits.
Reconcile any emergency action into the audit trail after recovery. This follows the availability
rationale in [Microsoft's emergency access guidance](https://learn.microsoft.com/en-us/entra/identity/role-based-access-control/security-emergency-access)
and the lifecycle separation in [multitenant control plane guidance](https://learn.microsoft.com/en-us/azure/architecture/guide/multitenant/considerations/control-planes).

## Delivery and acceptance

| Order and owner | Work | Exit evidence |
| --- | --- | --- |
| 1 · Reliability | Activate the signed independent status publisher under infrastructure custody. Confirm the correct zone, HTTPS, origins, content types, bilingual feed paths, alert ownership and expiry. | Run the external probe from two networks. Inject an outage on a disposable origin. Record detection, customer notification, acknowledgment, updates, recovery and a retrospective. A stopped publisher must result in unknown. |
| 2 · Product support | Qualify the new authenticated requests and vendor queue. Verify ownership, waiting times, conversations, reopening and feature decisions. Add urgency, response targets, duplicate handling, linked incidents, export and retention. | A tenant submits once despite a retry. A second tenant and a support-session token cannot read it. An authorized operator responds. The sender can see progress without email. Measure time to first response and alert on overdue work. |
| 3 · Documentation and developer experience | Generate both public sites from reviewed sources. Give each supported task prerequisites, examples, expected outcomes, correction steps, affected roles, version and owner. Compare documented operations with the deployed feature set. | Deploy a preview before DNS cutover. Run link, search, accessibility, translation and example checks. Promote the exact reviewed files. Verify HTTPS and rollback to the previous artifact. |
| 4 · Tenant operations | Walk provisioning, identity federation and provisioning sync, custom roles, delegated reviews, entity setup, imports, moves, leave and time close, payroll, reporting, termination and account removal. | Record each independent approval, effective access before and after transfer, register and bank totals, corrective filing path, reversible failures and customer sign-off. No inaccessible assigned work or cross-scope disclosure. |
| 5 · Assurance and exit | Define plan entitlements, usage and billing reconciliation, service objectives and support terms. Verify retention, deletion and legal holds, privacy export, audit integrity, integrations, incident duties and supplier dependencies with the responsible owners. | Restore a tenant in isolation, export and reimport records, verify deletion after holds clear, exercise entitlement changes and produce an evidence packet. Obtain jurisdiction-specific review before making compliance claims. |
| 6 · Release management | Run the complete candidate through CI, migration and rollback rehearsal, preview, production test tenant and a limited customer cohort. | Meet the approved targets for 50,000 staff, 1,000 concurrent operators, API p99 below 500 ms, 99.5% availability, 99.5% of pages within two seconds, 95% unassisted completion and zero unauthorized disclosures. A local optimized benchmark is only a baseline. |

The communications model draws on [Atlassian Statuspage](https://support.atlassian.com/statuspage/docs/what-is-statuspage/)
and [Google SRE monitoring](https://sre.google/sre-book/monitoring-distributed-systems/).
The case lifecycle and separate diagnostic consent follow [Azure portal support](https://learn.microsoft.com/en-us/azure/azure-portal/supportability/how-to-manage-azure-support-request).
Use [Diátaxis](https://diataxis.fr/) to distinguish tutorials, procedures, reference and explanations.
Check the public pages against [WCAG 2.2 AA](https://www.w3.org/TR/WCAG22/). Use the
[OpenAPI specification](https://spec.openapis.org/oas/latest.html) and
[RFC 9745](https://www.rfc-editor.org/rfc/rfc9745.html) for machine-readable descriptions
and deprecation signals. These are benchmarks. No certification is implied.

## Reproduction and publication

Run from a clean checkout with locked JavaScript dependencies installed.

```sh
node scripts/tenant-reference/build.mjs
node scripts/check-enterprise-surfaces.mjs --preview .cache/tenant-reference
node_modules/.bin/vitest run --configLoader native scripts/enterprise-surfaces.test.ts
node scripts/check-enterprise-surfaces.mjs
```

Serve the generated `.cache/tenant-reference/docs` and `.cache/tenant-reference/api` as
**separate static roots** with their response headers. The reference selects twelve authenticated
read operations and their reachable definitions. The preview covers approvals, inbox,
notifications, organization structure, directory, attendance and payroll. The generator
checks the permission declarations, authentication scheme, example parameters and local
schema references. It excludes platform operations and write commands. Descriptions, examples
and extensions in the full contract are left out: only text reviewed in the generator is
published. Review the generated document before any public promotion. Do not publish the repository, the
full backend contract, Ops schema, credentials, customer examples or build logs.

Build from the exact release checkout with the locked dependencies available. Start
with clean output directories. The [artifact check](../../scripts/tenant-reference/publication.mjs)
regenerates the expected files in memory from that checkout. It compares all ten files,
including both header policies, byte for byte. An extra file, a subdirectory or a link
in either publication root blocks promotion. Keep previous versions in separate roots.

The last command reads the live sites without authentication or writes. For Docs and
API it checks eight public paths against the same reviewed bytes, including both guide
languages, scripts, styles and the complete tenant OpenAPI document. It checks media
types and the configured content security, caching, referrer and content sniffing
headers. A page address that the host redirects is followed once, on the same site only.
Disable transformations that change the payload. To verify rollback, run from
the previous release checkout. These checks cannot discover arbitrary unlinked files
on an origin. Keep the two publication roots isolated and upload only the verified files.

The external check exits nonzero for
missing DNS, a failed identity challenge, a broken feed, a missing page or unusable health
evidence. Run this after deployment from an independent monitor. Keep external availability
separate from deterministic pull request tests. Success only establishes the checks listed in
[the probe](../../scripts/check-enterprise-surfaces.mjs). Preserve the timestamp, revision,
site and recovery result with the release record.
