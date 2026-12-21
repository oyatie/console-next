<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Persona audit: rubric and ledger

The persona audit replays the console's screens, hot paths and end-user workflows in a real browser against the
real backend, with the following accounts.

- **Persona A, the group payroll and HR admin.** Holds one tenant-made role over the whole tenant: a synthetic group
  of 1,000 people in three legal entities and eight workplaces, with a payroll run and an attendance month.
- **Persona B, a local administrator.** Holds the same role, granted over one workplace of 20 people (`B`), or over
  one department of 10 people inside it (`Bdept`). The role is identical on purpose. Anything B sees or changes
  outside the grant is a scope fault, never a missing capability.
- **Specialists and employee.** Local HR, payroll, a department manager, an approver, an auditor and an employee
  each use a distinct passkey and a limited grant or self-service access. They open their workspace and attempt
  to read another entity's payroll run.

The bar is enterprise production: comparable to or better than the large HR and payroll suites. This file is the
auditors' template. The specs fill the measured columns, and the auditors fill the rest by eye.

## Running it

| What | Command |
|---|---|
| Scope blindness (manual audit, not a CI gate) | `npx playwright test --config playwright.persona.config.ts e2e/persona/blindness.spec.ts` |
| Journeys | `npx playwright test --config playwright.persona.config.ts e2e/persona/persona-a.spec.ts e2e/persona/persona-b.spec.ts` |
| Release journeys | `E2E_PERSONA_REQUIRE_COMPLETE=1 npx playwright test --config playwright.persona.config.ts e2e/persona/persona-a.spec.ts e2e/persona/persona-b.spec.ts e2e/persona/specialists.spec.ts` |
| Self-check (no stack) | `npx vitest run --configLoader native e2e/persona/scope.test.ts` |

- The first spec that needs the world builds it, which takes several minutes. The world is cached in the slot's cache
  for as long as that database lives (`e2e/persona/world.ts`).
- A served run (`E2E_SERVED=1`) resets the database every time, so the world is rebuilt on each run.
- The scope suite uses the slot's local PostgreSQL fixture to enroll only its synthetic tenant in notifications
  and insert one identifiable notification per account. The readers keep their original grants.
- Each test attaches its evidence:
  - `blindness-<persona>`: every call with its verdict, and a summary of coverage, leaks, aggregate suspects,
    in-scope refusals and surfaces it could not judge.
  - `ledger-<persona>-<hot path>`: the journey's rows in the shape below.
  - Captures at 1440, 1280 and 390 px in both light and dark themes.
- The `persona-step` and `persona-missing` annotations repeat the measured numbers in the report.
- Release journeys fail after attaching the ledger if a required path or a requested data row was missing.
  Reviewing a draft run exercises preflight and a person's draft. Qualify approval and payment separately.

## Status: a manual audit, not a CI gate

No CI job runs the persona suites, so none of their results blocks a merge or a production promotion.

- **Owner:** the release owner who signs off the release revision.
- **Why it is manual:** the sweep needs the 1,000-person world on a served stack, which no CI job builds, and its
  required-view check still fails on in-scope refusals (a department reader's payroll detail and attendance month),
  which restrict too much but disclose nothing. Wiring it into a required job today would only make it red.
- **When it runs:** by hand, on the release revision of a change to scoped reads. Nothing enforces that run, and
  no setting holds scoped grants back: tenants can grant a workplace or department scope at any time. A leak it
  finds is a release bug, fixed with an HTTP scope test that pins it.
- **What gates automatically:** the database workflow's HTTP scope suites (`scope_ax5`, the approvals and org-change
  tests and the payroll register tests) assert out-of-scope refusals, counts and names on every `dev` push.

## What a scope leak is

The blindness suite fails on any of these:

1. Persona B is answered with an out-of-scope person, workplace, department, legal entity or account. A match is a
   whole id, an employee number or a full name, anywhere in a JSON, CSV or xlsx answer.
2. Persona B is answered on an out-of-scope record, or B gets exactly what A gets for the same out-of-scope URL.
3. A total or facet in B's unfiltered list differs from A's total for the same list filtered to B's node.
4. A search for an out-of-scope name or number finds anything.
5. A write aimed at an out-of-scope target is accepted, or A's reads of those targets change after B's writes.

The suite also blocks a run when an audited call still returns 429, a server error or no answer after retries.
These failures leave the result unknown. They are reported separately from confirmed disclosures.

The following do not fail the suite. They are reported apart, for an owner's ruling:

- **Accepted by ruling.** Answers ruled designed carry what they name, recorded in the evidence: who can grant
  access, and who read the persona's own record.
- **Aggregate suspects.** A count in B's own answer that equals A's number and exceeds B's headcount.
- **In-scope refusals.** B refused inside the grant.
- **Inconclusive calls.** A is not answered either, or the server refused the body before it judged the scope.

The suite fails softly when it cannot judge one of these surfaces:

- the facets, the search and the to-do band;
- the roster and worker-register exports;
- a person read by id, and the org chart;
- the access log and the notifications;
- the approval boxes and documents;
- the payroll run lines and the roster import runs;
- the attendance month.

The tenant log must contain events for A. A local reader must receive 403 with `scope_tenant_wide_only`
and still be able to read their own log. For notifications, both readers must receive their own marker and
every returned notification must belong to the signed-in account. For approval documents, the group reviewer
must receive the exact pending document with a current step. The local reviewer must receive that document
for their scope and a 404 with `not_found` for the other entity. A refusal on the local document still fails the audit.
Department directory searches use two linked accounts in neighboring departments at the same workplace.
A must find both accounts. The department reader must see only the local colleague without any branch IDs.

## The ledger

One row per screen, persona and hot path. The journey specs write the first six columns. Auditors fill the rest.

| Column | Filled by | How |
|---|---|---|
| route | spec | Path and query when the step settled. |
| persona | spec | A or B. |
| hot path | spec | The journey's name, such as `roster-import`, `payroll-run` or `out-of-scope`. |
| clicks | spec | Presses and selections made through the journey (`click`, `select`, `press`). Clicks inside shared set-up helpers are not counted. Where a step's count looks low, check whether a helper made it. |
| time to first row | spec | Milliseconds from the step's first action to the first data row of the main table or grid. Agent time on a shared host, so an upper bound. Compare runs on one host, never across hosts. |
| shifts | spec | Layout-shift score since the previous step, and how many shifts moved a control. The budget is 0.02 per screen. Any control that moves fails (`e2e/stability.ts`). |
| missing paths | spec and auditor | What the persona needed and the screen did not offer. The spec records the paths it tried. The auditor adds the ones it never tried. |
| buttons to challenge | auditor | Controls that should not be there: a step the system could decide itself, a confirmation with nothing to confirm, a second way to do the same thing, or a control that does nothing in this state. |
| slop | auditor | Text explaining the self-explanatory, a decorative status that is not live, filler empty states, or numbers without a source. |
| verdict | auditor | `ideal`, `acceptable`, `fix` or `block`. A `block` names the fault and the release it blocks. |

Template, one row per screen:

| route | persona | hot path | clicks | time to first row (ms) | shifts (score / controls) | missing paths | buttons to challenge | slop | verdict |
|---|---|---|---|---|---|---|---|---|---|
| | | | | | | | | | |

## How to judge a screen

Score each screen against the following. Write the finding in the row, with the capture's file name as evidence.

**Efficiency.** Estimate human time with the keystroke-level model:

- 1.3 s per click;
- 0.28 s per typed key;
- 0.4 s per move between keyboard and pointer;
- 1.35 s per decision and per new screen.

Reading time is not counted, so the estimate is a floor. A hot path that a person repeats daily should cost no more
clicks than its decisions.

**Heuristics.** Score the screen against Nielsen's ten heuristics, severity 0 to 4, with the matching ISO 9241-110
principle:

- visibility of status;
- match with the real world;
- control and freedom;
- consistency;
- error prevention;
- recognition over recall;
- flexibility;
- minimal design;
- error recovery;
- help.

**Working across records.**

- Review work is a list with a side panel.
- Next and previous inside the panel follow the filtered order.
- Esc returns to the same list position.
- Filters and sort live in the address, and come back with the scroll on return.

**Overlays.**

- A page for creating or editing a record, or for anything with a table.
- A side panel for review beside a list.
- A modal only for one short decision.
- An alert dialog only for an irreversible step.
- Esc closes the top layer only, focus returns to the trigger, and no modal opens another.

**Long work.** Import, payroll calculation and export run as jobs, with visible progress and a notification when
they finish. The person keeps working meanwhile.

**Grids.**

- Multi-row paste from a spreadsheet, with a preview and an undo.
- The spreadsheet key model: arrows, Tab, Enter, F2, fill down.
- Frozen identity columns.
- Validation in the cell, as an icon and text.
- 2,000 rows virtualised within the page-load budget.

**Honesty.**

- No permission never looks like no data.
- Loading, empty, failed and refused each say what happened and what to do next.
- For persona B, a refusal names nothing outside the grant: no out-of-scope name, count or link.

## Capability questions for the comparison

Ask each question of the console as a yes, partly or no, with the screen and capture that show it. The comparison
with the large suites is made on these capabilities. Do not record claims about another vendor's product here: an
auditor who checks one cites its public documentation in the finding itself.

| Capability | Question |
|---|---|
| Mass change | Can A change one field for 1,000 people in one action, with a preview of each change, a reason and an effective date, and undo it? Is the limit on one command stated before it is hit? |
| Effective dating | Does every change to a person, a unit or a grant take a future or past effective date? Does the record show the value in effect on any date, and its source? |
| Audit trail | Can A see who changed what, when, on whose authority and why, for a person, a unit, a payroll run and a grant? Is every read of personal data in the access log with its purpose? |
| Delegation | Can an approver hand their approvals to someone for a period, so the route still resolves? Does the delegate see only what the approver could? |
| Bulk at 1,000 rows | Do list, select-all, bulk edit, import and export stay usable at 1,000 people? That means virtualised, server-counted, no time-out, and a job with progress where it is long. |
| Keyboard | Can each hot path be done without the pointer? That covers a command palette, list navigation, decisions, and Esc and Enter where they are expected. |
| Export | Can every list and register be exported with the filter applied, a stated purpose, and personal data masked or not by choice? Does persona B's export hold only their scope? |
| Scope by grant | Does a local admin's grant narrow every list, count, search, export, notification and approval, with no fixed roles? |
