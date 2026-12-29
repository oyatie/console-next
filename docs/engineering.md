<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Engineering guide

How to work in this repository: how a change is proved, how a screen is added, and the conventions the
checks enforce. Read it before a first change. The repository layout is in the [README](../README.md), the
test tiers in [testing/README.md](testing/README.md) and the browser-test strategy in
[testing/e2e.md](testing/e2e.md).

## Set up

- Node: the version in `.node-version`. Run `npm ci` at the root.
- Rust: the toolchain in `rust-toolchain.toml`. The backend workspace is `backend/`.
- `npm run check` needs two tools that `npm ci` does not install: `gitleaks` on `PATH` (the secret scan and
  the hygiene test run it) and the Playwright browsers (`npx playwright install chromium firefox`; unit
  tests and the state suite launch Chromium, the cross-browser runs use Firefox).
- Give `dev` an upstream once (`git branch --set-upstream-to=<remote>/dev dev`) and fetch it before
  running quality ratchets. They use that upstream, then `origin/dev` if `origin` is configured, then
  local `dev`. A nonempty `QUALITY_BASE=<ref>` overrides the base; an empty value uses the default.
- Database-backed backend tests need the Postgres topology that `.github/workflows/db-tests.yml` creates.
  Reproduce that job's setup locally rather than inventing one.

## A change, start to finish

1. Branch from `dev`. To pick up newer work, merge `dev` into the branch.
2. Write the test that fails without the change, then the change.
3. Run the checks for what you touched (below) before pushing.
4. Open a pull request against `dev`. Its description says what changes for a user or caller, why, and how
   it was checked, in plain words.
5. Required checks run on the pull request and again in the merge queue.

Database-backed backend tests run on pushes to `dev` and on pull requests changing the database workflow or
its test tooling. For Dependabot Cargo PRs that affect the backend, `ci-ok` also requires the database suite
before merge. The merge queue does not repeat it. After merging `dev` into your branch, run the full database suite with
`gh workflow run db-tests.yml --ref <branch>`. The result proves only that ref at the tested commit; it never
counts as a release green, and a red one refuses that commit for production. Production promotion requires
first-attempt success for the database, live browser and route-load workflows on `dev` at the candidate SHA. Of
the journey specs, a pull request runs one (`e2e/performance/home-inbox.spec.ts`) and the merge queue adds three
(`e2e/first-run-solo.spec.ts`, `e2e/authz/write-refusals.spec.ts`, `e2e/error-beacon.spec.ts`); the rest run in
the nightly production run (`.github/workflows/e2e-live.yml`).

Most database tests start from a copy of a migrated database: `scripts/backend-tests.mjs --db` applies the branch's
migrations once to `template1`, and sqlx then only compares checksums. Tests with `migrations = false` or a bare
`#[sqlx::test]` run first, on an empty one. A test that creates its own database names `TEMPLATE template0`, and a
query on `pg_locks` filters by database, because a table has the same id in every copy. A run fails when its copies
leave a server role changed. After a killed run, `node scripts/test-database-template.mjs empty` makes new databases
start empty again.

The nightly production run tests the `dev` tip at the moment it starts. A green `dev` push platform run wakes it as
soon as that run ends, so the tip is proven once its images exist; the wake plans only while that run's commit is
still the tip, and a wake from any other platform run plans nothing and queues alone. It is also scheduled at 10:07
and 14:07 KST as the backup for a dropped wake or a tip that moved on; scheduled runs often start hours late, and
GitHub can skip them. Then `gh workflow run nightly.yml --ref dev`, which takes no input, starts the same run at the
tip under the same rules, and on any other ref it calls no suite. Runs that plan queue one at a time, and a newer
one replaces one still pending, so a tip is never tested twice at once. Production moves at most once a night, and
the production host takes the proven candidate in its 00:00-05:59 KST window. Only its first attempt calls suites,
and it calls a suite only when all of these hold: the tip has a green first-attempt `dev` push platform run, and no
platform run there, from any event, is red or re-run (it waits up to 100 minutes for unfinished ones); the newest
`dev` push run of each release-gate workflow at the tip is a first attempt; no earlier nightly or suite run refused
the tip; production does not already carry the tip and was not published since 06:00 KST; no other nightly run is
still testing the tip, and the promotion after one that proved it has concluded without publishing (it waits for
that within the same 100 minutes); and the suite has no green `dev` push run there. It leaves the database suite to
a `dev` push run still in progress. So a quiet `dev` runs no suite once production carries the tip, a tip refused
for a red or re-run result is not tested again until `dev` moves, and one proven but not published is tested again
by the next run. So the schedule after a wake that proved the tip does nothing while that proof is published or may
still be; it proves the tip again only when its promotion ended without publishing, for example because the database
push run had not finished. When you add or change a database test or a journey spec, run it locally before pushing
(see the table), or its first failure shows on `dev` after the merge.

A check that keeps a baseline (bundle size, standing text, design-system usage and others) lets the baseline
only go down; the one exception is a standing-text pin under an approved board, described below. When `dev`
lowers one, a branch cut earlier fails that check until it merges `dev`.

## Dependency updates

Dependabot opens weekly PRs against `dev`. Land any needed source fixes independently, then refresh the update.
Oxlint and the Node declarations each get their own PR. Review `metrics` and `metrics-exporter-prometheus` together
because they share the recorder trait. Check the resolved versions even in a group, since one release can still
be in cooldown when the other becomes eligible.

The **Dependabot queue review** workflow reports daily and on manual runs from `dev`. Review its summary before
enabling submissions. Only a single GitHub-signed Dependabot commit on the current base can qualify. The two
root npm files must exactly match a patch upgrade of `@types/node` with no other changes, and all checks must
have settled successfully. Other updates stay in manual review.

Manual runs and reruns always report only. An eligible scheduled run checks the PR, base, head and checks
again before requesting an App token. To opt in after reviewing the reports, use a private organization GitHub App
installed only on this repository, with Contents and Pull requests write access and no ruleset bypass.
[Configure workload federation](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/workload-federation-in-github-apps)
for the `schedule` event on `oyatie/console-next`, `.github/workflows/dependabot-queue.yml`, branch `dev` only.
Set the repository variable `DEPENDABOT_QUEUE_CLIENT_ID` to its client ID and `DEPENDABOT_QUEUE_ENABLED` to
`true`. Each scheduled run can submit one reviewed head to the normal merge queue. Clear the enable variable
to stop submissions. The workflow uses no stored App key.

## Proving a change

Every workflow and job declares a short English `name` describing its proof. Matrix names include only
meaningful values (shard, language, architecture, environment or repetition); timeout values belong in
`timeout-minutes`. `scripts/workflow-names.test.ts`, run by `npm test`, enforces explicit names and refuses
timeout expressions or whole-matrix interpolation. Job IDs remain stable for `needs` and output wiring.
The required contexts `ci-ok` and `Code scanning gate` keep their exact names. So does `platform-ok`, the one
result of the platform checks that run before a merge.

When renaming a check, inspect the active repository rulesets read-only and update its consumers together:

| Consumer | Name contract |
|---|---|
| `deploy/ci/promote.mjs` | Promotion reads the platform workflow's explicit job names and renders declared matrix fields; ambiguous names, unsupported expressions, missing or duplicate proofs fail closed |
| `deploy/gates.json` and `deploy/ci/gates.mjs` | Release evidence matches exact job display names and step names; native smoke checks use `Native image smoke test · amd64` and `Native image smoke test · arm64` |
| `deploy/gates.json` environment suites | Production selects suite runs by exact workflow filename |
| `scripts/pull-measured-evidence.sh` and `scripts/pull_measured_evidence_test.py` | Evidence ingestion matches **Collect release test evidence** and reports its job ID in diagnostics |
| `.github/workflows/promote.yml` | `workflow_run.workflows` and the proof job's `workflow_run.name` conditions match `Platform validation and images` and `Nightly production candidate` |
| `.github/workflows/nightly.yml` | `workflow_run.workflows` matches `Platform validation and images`, whose green `dev` push run wakes the nightly run |
| `.github/workflows/db-tests.yml`, `e2e-live.yml` and `route-load.yml` | Each concurrency group puts a run called by `Nightly production candidate` (its `github.workflow`) in the suite's nightly queue |
| `deploy/gates.json` `suiteCallers` and `.github/workflows/nightly.yml` | Production reads suite jobs under the calling job whose `uses:` names the suite, by its exact display name plus ` / `. Caller files are only added to `suiteCallers`, never removed |
| `.github/release-admission-policy.json` and `.github/release-admission.cjs` | The production signer binds dev pushes to the workflow name `ci` and path `.github/workflows/ci.yml`. Admission also checks the required job contexts |
| `deploy/ci/promote.test.mjs`, `deploy/ci/gates.test.mjs`, `scripts/ci-backend.test.mjs` and `scripts/workflow-names.test.ts` | Fixtures and contract checks use the same display names, including reusable-workflow prefixes; dependency wiring still uses job IDs |

The database workflow display name is `Database tests` (formerly `db-tests`), and shard checks are
`Database tests · shard <number>` (formerly `db-tests (<number>)`). Its workflow filename, job IDs,
artifact names and timing lookups remain stable. Repository settings are managed separately.

CI runs `check:static` apart from the unit tests and splits their files into three parts of equal measured time
(`scripts/web-test-timings.json`). When one part takes clearly longer than the others, renew the table from the logs of
its three jobs in a green run: `node scripts/web-test-parts.mjs <log> <log> <log>`.

A workflow uploads an artifact through `./.github/actions/upload` and fetches one through
`./.github/actions/download`. Each tries a second time when the first one fails. A job without a checkout, such as
`ci-ok`, writes out the same two tries.

| Touched | Run |
|---|---|
| Web client | `npm run check`: `npm run check:static` (contract, types, lint, build, secret scan, licence headers), then the unit tests |
| A screen | also its state and mock specs: `npm run e2e:states -- e2e/states/<area>.spec.ts e2e/mock/<screen>.spec.ts`, or by test title, `npm run e2e:states -- --grep '<screen key>: '` (see below). Without a filter the command runs every mock and state spec, far more than its ten-minute limit allows on one machine; CI runs them in shards |
| A journey | the spec you changed, against the [local stack](../deploy/dev/README.md) (Docker Compose and a backend built with `full,e2e-test-support`): `npx playwright test e2e/<spec>.spec.ts --project=parallel` |
| Backend code | in `backend/`: `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings` for the touched packages, and their tests |
| Database-backed tests | with `DATABASE_URL` set to the database from Set up: `bash scripts/with-test-seaweedfs.sh node scripts/backend-tests.mjs --db`. It needs `cargo-nextest` and runs the whole database selection, which CI splits into shards; see [rust-testing.md](architecture/rust-testing.md) |
| A `sqlx::query!` macro, or a column one reads | in `backend/`: `cargo sqlx prepare --workspace` (from `sqlx-cli`) with `DATABASE_URL` pointing at a database that has every migration applied, then commit `backend/.sqlx`. CI compiles with `SQLX_OFFLINE=true`, so a query missing from the cache fails the build there even when it compiles locally against a live database. See [the database crate README](../backend/crates/platform/db/README.md) |
| Backend structure | each gate under `backend/ci/gates`: `cargo run -q --locked -p console-gate-<name>` |
| The API contract | the steps in "The API contract" |

A test that fails only under machine load is rerun alone before it is called broken. A test that fails
again is fixed, not rerun.

## The API contract

`backend/openapi/openapi.yaml`, `backend/openapi/ops.yaml` and these files in `packages/api/src` are
generated: `schema.d.ts`, `ops-schema.d.ts`, `pay-group-schema.ts`, `job-title-schema.ts` and
`otp-format.ts`. Never edit them.

1. Edit the fragments of the owning crate: `backend/crates/<domain>/rest/openapi/`.
2. Register a new path or schema file by hand; files are not discovered. Add an `include_str!` entry to
   `backend/crates/contracts/src/gen_registry.rs`, the list the generator composes from, and the same
   entry to the crate's `rest/src/openapi.rs`. Ops fragments are registered in
   `backend/crates/contracts/src/ops_registry.rs`. An unregistered file changes nothing and the generator
   still reports success. The registry's "do not edit" header names `backend/openapi/split_openapi.py`,
   which rewrites the fragment directories from the composed contract; do not run it to register a file.
3. Regenerate the contract: `cargo run --locked --manifest-path backend/Cargo.toml -p console-contracts --bin console-openapi-gen`.
4. Commit the backend change.
5. Regenerate the client types: `npm run gen:api`. It reads the committed contract, which is why step 4
   comes first.

New optional request fields and new optional response fields are compatible. A new required request field
is not: the `api-compat` check compares the contract with the released one, not with `dev`, and refuses it,
because released clients do not send the field. A response enum that may gain values is declared with
`x-extensible-enum`, because adding a value to a closed enum breaks released clients.

## Database migrations

- Add a new file under `backend/crates/platform/db/migrations/`, named `YYYYMMDDHHMMSS[mmm]_name.sql`.
  A migration on `dev` is immutable: the gate refuses editing, renaming or deleting one, because databases
  record each applied version with its checksum. Its header declares `-- migration-class: expand` or
  `-- migration-class: contract — <reason>`. A new table with its row-level security, policies, grants,
  indexes, triggers and seed rows is expand.
- A contract names its expand with `-- contract-of: <version>`. The gate refuses a contract whose expand is not
  already on `dev`, and production promotion refuses one whose expand production does not carry yet
  (`PROMOTE_CONTRACT`): the release production runs must keep working on the contracted schema. Land the
  contract only after its expand has shipped. A contract that landed too early is on every later `dev` tip, so
  production holds until the owner lists it in `contractsWithExpand` in `deploy/ci/promote.mjs`, with why the
  running release is safe on the contracted schema.
- The name is a UTC timestamp later than the newest migration on `dev`, and not in the future. CI compares
  against the `dev` that GitHub merged your branch into for the run, so when `dev` gains a newer migration first,
  rename yours after merging `dev`.
- The migration-safety gate checks that order, immutability and `contract-of` only when `MIGRATION_BASE`
  names the base. CI sets it; a plain local run skips the check and still passes. After fetching, run it in `backend/` as
  `MIGRATION_BASE=<remote>/dev cargo run -q --locked -p console-gate-migration-safety`.
- The running release keeps serving during an upgrade, so a migration sets a short `lock_timeout` for the tables
  it alters. When a lock is refused, by that limit or by a deadlock, the installer rolls the migration back,
  waits five seconds and goes on from it, at most ten times in one run. A `-- no-transaction` migration is not
  tried again: a refused index build leaves an INVALID index, which somebody has to drop first.
- A table that holds tenant data has row-level security, forced. The gates under `backend/ci/gates` check
  this, tenant isolation, personal-data classification and migration safety; run them after writing one.

## Adding a settings key

Declare the key in `console-settings-domain`, then add only its row to `setting_definitions`
in a new forward-only migration. In `backend/`, generate the INSERT with
`cargo run -q -p console-settings-domain --example setting_definitions -- <key> [<key> ...]`.
Head the migration `-- migration-class: contract — <reason>` (definition INSERTs and UPDATEs
are data writes). Never regenerate or replace `setting_definition()`; its signature is the shared lookup contract.
For an existing key, generate its row again in a new migration; the generated
`INSERT … ON CONFLICT (key) DO UPDATE` replaces that key’s definition.
Keep override data and the lookup signature compatible with older binaries; prove both the
upgrade lineage and a fresh install. Against a disposable test database configured as in
[Set up](#set-up), run from `backend/`:
`cargo test -p console-platform-db --test setting_definitions` and
`cargo test -p console-settings-adapter-postgres`.
The guard compares the migrated database with the live Rust registry, including bounds,
defaults, code order and governance. The non-DB check
`cargo test -p console-settings-domain --test migration_rows` compares every definition value
with the latest generated INSERT row before merge.
Read-only infrastructure keys need no new SQL row; existing SQL rows remain for older binaries.
When removing a registry key, set its row’s `retired_at` in the same release; keep it readable
for older binaries and delete it after the next release. A removal migration needs a leading
`-- setting-definitions-removal: <compatibility reason>` header; this never permits rebuilding the function.
Use the [settings brief template](templates/settings-brief.md) when planning the change.

## Adding or changing a screen

A screen is proved in five steps, each cheaper than the next.

1. **Compose it from the design system.** Components come from `apps/web/src/ui`, values from
   `@console/tokens`. The design-system check refuses raw colours and one-off look-alikes. The
   [design-system guide](design-system/README.md) has the working rules and a page for each documented component.
2. **Show every state in the gallery.** Put a `<name>.gallery.tsx` beside the component. It default-exports
   a demo that renders the component with fixture data and no network. Entries are discovered
   automatically and served at `/_gallery` in development and test builds.
3. **Add it to the state matrix.** Each area keeps a typed list of screen records in
   `e2e/states/<area>.ts`: key, route, primary read, the states the screen must handle, its screen-registry
   id and the journey spec that proves it against the real server. The spec beside it,
   `e2e/states/<area>.spec.ts`, walks every state at 1440 and 390 pixels wide and ends with `fits` and
   `expectAxe`. `e2e/states/registry.ts` and `screens.spec.ts` are that pair for home, people and the org
   chart, with the shared states: empty, loading, failed, refused, populated, long text and large data.
   `screens.spec.ts` asserts those three screens by key, so a new screen gets its own list and spec, not a
   row there; add its record type to `Screen` in `registry.ts` when the spec passes it to `mockScreen`. See
   [e2e/mock/README.md](../e2e/mock/README.md).
4. **Drive the behaviour with mock specs.** A spec under `e2e/mock` that loads a screen calls `mockScreen`,
   which answers the shell and the screen's supporting reads; the spec adds its own replies with
   `mockRoute`. Any other request under `/api` gets a 501 and is recorded in the `unexpected` list that
   `mockScreen` returns. End each test by asserting that list is empty: that assertion is what stops a
   screen quietly depending on an endpoint the spec does not know about. A new supporting read goes into
   `e2e/mock/screen.ts` or the area's `e2e/mock/<area>.ts`.
5. **Then the journey.** A change that finishes a user task extends the journey specs under `e2e/`, which
   run against the real server; the table above gives the local command.

Also required for a screen:

- **Copy.** Text lives in `packages/i18n`, never in a component. Every message id is defined in the `en`
  catalog, the source, and the `ko` catalog must define every id.
- **Standing text.** Each screen has a pinned count of always-visible text blocks, and a pin only goes
  down. A new screen adds its total to `scripts/standing-text-baseline.json` and its six category counts
  (`FACT`, `REFUSAL`, `EMPTY`, `LEGAL`, `RECEIPT`, `EXPLANATION`) to
  `scripts/standing-text-new-screens.json`; one file under `scripts/standing-text.d/` may carry both
  instead. The counts must sum to the pin, and `EXPLANATION` must be 0: a new screen ships no explanatory
  text. An existing screen's pin may rise only when that file also cites, under `boards`, a board that
  `docs/ui-target/release-audit/coverage.csv` marks "Approved board", and classifies the new total the same way.
- **Bundle budget.** A new route declares its page type in `scripts/bundle-budget.json`.
- **Both widths, both themes, both browsers.** 1440 and 390 pixels, light and dark, Chromium and Firefox.
  The state suite runs in Chromium unless `E2E_XBROWSER=1` selects Firefox; CI runs it in Chromium on pull
  requests and in Firefox in the nightly production run when it calls the live browser suite.
- **Honest states.** Loading, empty, failed and refused each say what happened and what to do next. No
  permission never looks like no data.

## Conventions

- **English** in code, comments, documentation, API text, commit messages and pull requests. Korean
  appears as interface copy in the `ko` catalog, in the server's frozen error-message table, in legal
  documents, in statutory data and in test data.
- **Text stands on its own.** Comments, API descriptions, test names, commit messages and pull requests
  state the rule or reason itself. They do not cite ticket numbers, decision numbers or internal labels,
  which mean nothing to a later reader.
- **Comments say why**, not what the code does.
- **Commit subjects** follow `type: what changes` or `type(scope): what changes`, with `feat`, `fix`,
  `perf`, `test`, `docs`, `refactor`, `build`, `ci`, `style`, `revert` or `chore`. Git's default
  `Revert "..."` subject is also accepted. Every non-merge commit a pull request adds is checked, so reword
  `wip` and `fixup!` commits before pushing. The body says why.
- **Licence header** on the first line of every new source file, in the comment form of its language.
- **Synthetic data only.** No real person, company or identifier in code, tests, fixtures or screenshots.
- **Server messages** carry a stable code and an English message at their source. A new code gets catalog
  copy, defined in `en` and translated in `ko`, as `common.failed.code.<code>` or as the screen's own
  refusal ids, and the interface shows that copy first. For a failed command whose code has no catalog
  copy, the interface shows the server's message, which the server rewrites into Korean for
  `Accept-Language: ko` from a frozen table (`backend/crates/platform/request-context/src/error_i18n`).
  Never reword or drop an English key in that table. A code with neither shows a Korean reader only a
  generic sentence, and nothing checks for that.
- **Refusals are tested.** Every way the server can refuse a request has a test that asserts the status,
  the code, and that nothing was written.
