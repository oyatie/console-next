<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Bulk acts as background jobs

A bulk act on people (a setup registration cancel and an exit report so far; dated personnel orders, contract
renewal and change sets to follow) runs as a background job on the server. The browser no longer splits a selection into requests sized
to the 30 s request deadline. This is the pattern mass actions and batch APIs elsewhere use: submit once and get a job
back, then follow its progress and read its receipt.

## Shape

- **Submit.** The act's own endpoint with `Prefer: respond-async` and an `Idempotency-Key` answers `202` and the job,
  with a `Location`. The body names the people by id, or by `selection`: the roster's filter minus exclusions. The
  server resolves the selection under the caller's branch scope, binds it to the count the caller confirmed (`409
  bulk_selection_changed` otherwise) and freezes it into the job's items. The same key and body answer the same job;
  another body under the key is `409 idempotency_key_reused`. A key is the submitter's own, as the command middleware
  keys it. Each act's endpoint keeps its own authorization
  annotation, validation and synchronous path, which released clients still use.
- **Storage.** `employee_bulk_jobs` holds one row per job: the act, its parameters, the submitter's stored principal,
  their authorization versions, the state and the counts. `employee_bulk_job_items` holds one row per person with
  their outcome (`pending`, `done`, `refused`, `failed`, plus the code and message).
- **Driver.** Each step is one transaction. It takes a per-tenant, per-act advisory lock, so one job of an act runs
  per tenant and the others wait queued. It claims the running job, or starts the oldest queued one, and claims the
  next batch of pending items with `FOR UPDATE SKIP LOCKED`. It applies the act to each person under a savepoint: a
  4xx is that person's refusal. Any other error leaves the person pending, to be tried again after the rest of
  the job's pending people and once a wait has passed (30 s after the first failure, 60 s after the second; when
  only such people are left, the job waits for the schedule loop's next pass); the third failure is final. It writes each outcome in the same
  transaction as the change, so a crash rolls back both and the resumed job applies each person once. Batch size is
  the act's worst measured cost per person against a 5 s target: a sixth of the serving role's 30 s statement
  timeout and a ninth of its 45 s transaction timeout. The driver then sizes each next batch from how long the last
  one took, never above the measured size, and a job whose steps have failed restarts at half the size per failure,
  so a slower database still gets batches near the target. No serving cap
  is lifted.
- **Batch-level checks.** Before any person, a batch takes the act's tenant-wide checks (for a cancel: the recording
  lock, the setup phase, no import applying). A passing refusal (an import applying or rolling back) leaves the job
  waiting for the next pass, for 30 minutes at most since its last batch; then it ends `failed bulk_job_wait_expired`. Any other refusal ends the job as `failed`, with the people not reached left pending
  and untouched. A whole-tenant condition never becomes a thousand per-person refusals.
- **Authority.** The driver acts as the stored principal, so a job outlives a restart. The submit and every batch read
  the submitter's grants live, as a request would, and a batch refuses the act once they no longer cover it. Each
  batch also compares the submitter's subject version and session generation with those stored at submit, so an
  account deactivated, or ended by a due exit, stops the job. Either way the job ends `failed` before the next person,
  with the rest left pending. The setup cancel's authority is tenant-wide, so one check covers every person in the
  batch. Signing out does not stop a job, by design and as batch APIs elsewhere behave: a job acts on the authority
  its submitter holds, which the live grant check reads, not on a browser session.
- **Resume.** A job whose last batch is older than 60 s (its driver died, or no driver slot was free at submit) is
  driven again by the schedule loop on any replica. Because every batch commits its own outcomes, the resumed job
  goes on from what committed. A step that fails outside any one person, whether or not it had claimed a job yet,
  is counted against the job it claimed or would have claimed and retried a minute later; the third such failure in
  a row ends the job `failed`. Bulk jobs have their own two driver slots per process, so they never take
  a slot another job kind needs. This replaces the old lifecycle job's rule of never re-running and finishing
  interrupted jobs as failed.
- **Control.** `POST /employees/bulk-jobs/{id}/stop` cancels a queued job at once. A running job is marked
  `stopping`; the stop waits on the job row, which the batch in flight holds, and the driver ends the job as `stopped`
  at the next batch boundary, with the remainder listed as `pending`. The job records who stopped it, and its events
  name them.
- **Reads.** `GET /employees/bulk-jobs` lists the caller's jobs, so a screen left mid-job finds it again.
  `GET /employees/bulk-jobs/{id}` returns the job and `GET /employees/bulk-jobs/{id}/items` its people, a page at a
  time. A job is readable, and stoppable, by its submitter or a holder of its act's key over the whole tenant (the
  directory's manage key for a cancel, the exit report key for an exit); to anyone else it is a 404. An item's name
  shows when the reader's live grants let them read that person. The realtime `bulk_job` door is a hint that a job
  changed, given to tenant-wide directory managers; the read it prompts is gated per act.
- **Audit and realtime.** Each person has their act's own event, as today. Every batch writes an
  `employee.bulk_job.progress` event, mapped to the `bulk_job` realtime topic, which re-reads the job on the shell's
  event stream instead of polling. The act's batch event (`employee.setup_delete.bulk`, `employee.exit.bulk_report`)
  is written once, when the job ends, with the whole job's counts. The realtime door and the command receipt for a
  job are decided on the reader's live grants, as the REST reads are: a built-in role on the session without the
  grant receives nothing. The submitter has a door of their own: a trigger copies each `bulk_job` change to a
  `bulk_job_own` change keyed by the submitter's account, which only that account reads (as a workspace change
  reaches its owner), and the receipt admits the submitter by the job's `requested_by`.

## Exit report

`POST /hr/exit-cases/bulk` with `Prefer: respond-async` takes the same body as one request: one last working day,
note and reason for everyone, and the people as items (the employee id alone: an exit tied to a branch or an absence
alert is reported on its own) or as a selection, resolved as the caller's roster counted it (their reach and live
visibility for reading it, so the count they confirmed is the count resolved); each batch then refuses anyone outside
their reach to report an exit. The entity close sends its people as the entity's filter. The submit refuses a caller
whose live grants reach nobody for reporting exits (403), and a bad date, note or reason (422), before any job
exists. A batch first checks that the submitter's grants still reach someone (else the job ends `failed forbidden`)
and that the reason is still offered. It then reports the whole batch at once with the synchronous path's checks and
writes, each person's scope read from the submitter's grants as they stand (a person outside is refused
`out_of_scope`). A part that fails as a whole is rolled back to its savepoint and split in two, each half reported
on its own, down to one person: a person the server fails on costs a few tries of the people around them (not a
try per person, whose access reads would not fit the batch's time), is tried again later in the job, and never holds
back the rest. Batches are 110 people,
from the measured 42.50 ms a person.

## Why a new table, not `employee_lifecycle_bulk_jobs`

That table and its stale-job pass assume one all-or-nothing batch per job. During a rollout an older binary still
runs that pass beside the new one, and it would finish this design's running rows as `bulk_job_interrupted`. Its
CHECKs also tie `result` to `done`. A new pair of tables is an additive expand migration that an older binary never
reads. It reuses the lifecycle job's pieces: `Prefer: respond-async`, a per-process driver slot cap (its own count), the job row with its
heartbeat, the schedule loop's stale pass and the progress event as the realtime topic. The old table stays for
released clients of the lifecycle job until that act moves here and a later contract migration retires it. The
act column is free text, checked by format, so a new act needs no migration. A binary that does not know an act
leaves its jobs alone.

## Open for the next acts

- A bulk personnel order is all-or-nothing today, by design. As a job, the order is the unit of decision and the
  person the unit of execution: every person is checked first with no writes, and one refusal applies nothing and
  lists the refusals. When all pass, the people are applied in resumable batches, a passing failure retried until
  done, and the order shows as issued only once every person is applied.
