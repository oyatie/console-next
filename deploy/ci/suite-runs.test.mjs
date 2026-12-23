// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { callerName, suiteRunsFixture } from './fixtures/suite-runs.mjs';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const {collectSuiteRuns, planningJob} = await import(pathToFileURL(resolve(root, 'deploy/ci/gates.mjs')));
const sha = 'a'.repeat(40);
const candidate = {sha, repository:'example/console'};
const databaseJob = fixture => fixture.testsJob(fixture.database);
const suiteGate = (fixture, options) => collectSuiteRuns(fixture.github, 'production', candidate, {root, ...options});
const accepted = (workflow, run) => ({workflow, id:run.id, run_attempt:1, html_url:run.html_url});

// Direct suite runs at the candidate: a red, unfinished or rerun one of any event refuses; only a green dev push counts.
for (const [reason, change, refused] of [
  ['a missing run', fixture => fixture.runs['db-tests.yml'].pop(), 'db-tests.yml (missing candidate run)'],
  ['another SHA', fixture => { fixture.database.head_sha = 'b'.repeat(40); }, 'db-tests.yml (missing candidate run)'],
  ['another branch', fixture => { fixture.database.head_branch = 'main'; }, 'db-tests.yml (missing candidate run)'],
  ['a branch whose name contains dev', fixture => { fixture.database.head_branch = 'dev-hotfix'; }, 'db-tests.yml (missing candidate run)'],
  ['a green partial live browser push without a nightly run', fixture => {
    fixture.runs['nightly.yml'] = [];
    Object.assign(fixture.liveBrowser, {event:'push', path:'.github/workflows/e2e-live-partial.yml'});
  }, 'e2e-live.yml (missing candidate run), route-load.yml (missing candidate run)'],
  ['a green live browser push of a file whose name ends in the suite file name', fixture => {
    fixture.runs['nightly.yml'] = [];
    Object.assign(fixture.liveBrowser, {event:'push', path:'.github/workflows/partial-e2e-live.yml'});
  }, 'e2e-live.yml (missing candidate run), route-load.yml (missing candidate run)'],
  ['a fork run', fixture => { fixture.database.head_repository.full_name = 'other/console'; }, 'db-tests.yml (missing candidate run)'],
  ...['pull_request', 'merge_group', 'workflow_run', 'schedule', 'workflow_dispatch'].map(event => [`a lone green ${event} run`,
    fixture => { fixture.database.event = event; }, 'db-tests.yml (missing candidate run)']),
  ['green dispatches of the suites the nightly run did not prove', fixture => { fixture.runs['nightly.yml'] = []; },
    'e2e-live.yml (missing candidate run), route-load.yml (missing candidate run)'],
  // A red run at the commit refuses it on whichever branch it ran; a merge group tests the very commit dev receives.
  ['a red merge group run', fixture => {
    Object.assign(fixture.addRun('db-tests.yml', 'merge_group'), {head_branch:`gh-readonly-queue/dev/pr-7-${'b'.repeat(40)}`, conclusion:'failure'});
  }, 'db-tests.yml (failure)'],
  ['a red dispatch on another branch at the commit', fixture => {
    Object.assign(fixture.addRun('e2e-live.yml', 'workflow_dispatch'), {head_branch:'feature', conclusion:'failure'});
  }, 'e2e-live.yml (failure)'],
  ['a red push followed by a green pull request', fixture => {
    fixture.database.conclusion = 'failure';
    fixture.addRun('db-tests.yml', 'pull_request');
  }, 'db-tests.yml (failure)'],
  ['an unfinished run', fixture => { fixture.liveBrowser.status = 'in_progress'; }, 'e2e-live.yml (in_progress)'],
  ['a missing run conclusion', fixture => { fixture.database.conclusion = null; }, 'db-tests.yml (missing conclusion)'],
  ['a newer failed dispatch', fixture => { fixture.addRun('e2e-live.yml', 'workflow_dispatch').conclusion = 'failure'; }, 'e2e-live.yml (failure)'],
  ['an older failed run followed by green', fixture => {
    fixture.liveBrowser.conclusion = 'failure';
    fixture.addRun('e2e-live.yml', 'workflow_dispatch');
  }, 'e2e-live.yml (failure)'],
  ['an older cancelled run followed by green', fixture => {
    fixture.routeLoad.conclusion = 'cancelled';
    fixture.addRun('route-load.yml', 'workflow_dispatch');
  }, 'route-load.yml (cancelled)'],
  ['a green dispatch that skipped Firefox', fixture => {
    Object.assign(fixture.testsJob(fixture.liveBrowser), {name:'firefox-states', conclusion:'skipped'});
  }, 'e2e-live.yml (job firefox-states: skipped)'],
  ['a successful rerun of a failed job', fixture => {
    fixture.liveBrowser.run_attempt = 2;
    const job = fixture.testsJob(fixture.liveBrowser);
    fixture.jobs.get(fixture.liveBrowser.id).push({...job, run_attempt:2});
    job.conclusion = 'failure';
  }, 'e2e-live.yml (expected first attempt)'],
  ['a green second attempt', fixture => {
    fixture.liveBrowser.run_attempt = 2;
    for (const job of fixture.jobs.get(fixture.liveBrowser.id)) job.run_attempt = 2;
  }, 'e2e-live.yml (expected first attempt)'],
  ['an unknown run attempt', fixture => { delete fixture.database.run_attempt; }, 'db-tests.yml (expected first attempt)'],
  ['an invalid run ID', fixture => { fixture.database.id = 0; }, 'db-tests.yml (invalid run ID)'],
  ['a noninteger run ID', fixture => { fixture.database.id = 1.5; }, 'db-tests.yml (invalid run ID)'],
  ['an empty job list', fixture => { fixture.jobs.get(fixture.routeLoad.id).length = 0; }, 'route-load.yml (missing jobs)'],
  ['another job SHA', fixture => { databaseJob(fixture).head_sha = 'b'.repeat(40); }, 'db-tests.yml (job identity mismatch)'],
  ['another job run', fixture => { databaseJob(fixture).run_id = fixture.routeLoad.id; }, 'db-tests.yml (job identity mismatch)'],
  ...[undefined, 0, 2].map(attempt => [`a job with attempt ${attempt}`,
    fixture => { databaseJob(fixture).run_attempt = attempt; }, 'db-tests.yml (job identity mismatch)']),
  ['an unnamed job', fixture => { databaseJob(fixture).name = ''; }, 'db-tests.yml (job identity mismatch)'],
  ['a nonstring job name', fixture => { databaseJob(fixture).name = 1; }, 'db-tests.yml (job identity mismatch)'],
  ['a run without status', fixture => { delete fixture.database.status; }, 'db-tests.yml (unfinished)'],
  ['a job without status', fixture => { delete databaseJob(fixture).status; }, 'db-tests.yml (job Database tests · shard 1: unfinished)'],
  ['an unfinished push reporting cancellation beside a green push', fixture => {
    Object.assign(fixture.database, {status:'in_progress', conclusion:'cancelled'});
    fixture.jobs.set(fixture.database.id, []);
    fixture.addRun('db-tests.yml', 'push');
  }, 'db-tests.yml (in_progress)'],
  ['a failed push with no jobs beside a green push', fixture => {
    fixture.database.conclusion = 'failure';
    fixture.jobs.set(fixture.database.id, []);
    fixture.addRun('db-tests.yml', 'push');
  }, 'db-tests.yml (failure)'],
  ['a cancelled push with jobs beside a green push', fixture => {
    fixture.database.conclusion = 'cancelled';
    fixture.addRun('db-tests.yml', 'push');
  }, 'db-tests.yml (cancelled)'],
  ...['push', 'schedule', 'workflow_dispatch'].map(event => [`only a ${event} cancelled before its jobs started`, fixture => {
    Object.assign(fixture.database, {event, conclusion:'cancelled'});
    fixture.jobs.set(fixture.database.id, []);
  }, 'db-tests.yml (missing candidate run)']),
  ['a red push behind a zero-job cancelled push and a green push', fixture => {
    fixture.database.conclusion = 'failure';
    const cancelled = fixture.addRun('db-tests.yml', 'push');
    cancelled.conclusion = 'cancelled';
    fixture.jobs.set(cancelled.id, []);
    fixture.addRun('db-tests.yml', 'push');
  }, 'db-tests.yml (failure)'],
  ['a cancelled push whose only job was cancelled beside a green push', fixture => {
    fixture.database.conclusion = 'cancelled';
    fixture.jobs.set(fixture.database.id, [{...databaseJob(fixture), conclusion:'cancelled'}]);
    fixture.addRun('db-tests.yml', 'push');
  }, 'db-tests.yml (cancelled)'],
  ['a cancelled rerun of a run that never started beside a green push', fixture => {
    Object.assign(fixture.database, {conclusion:'cancelled', run_attempt:2});
    fixture.jobs.set(fixture.database.id, []);
    fixture.addRun('db-tests.yml', 'push');
  }, 'db-tests.yml (expected first attempt)'],
  ['a skipped job past the first page of jobs', fixture => {
    const jobs = fixture.jobs.get(fixture.liveBrowser.id);
    jobs.unshift(...Array.from({length:100}, (_, shard) => ({...jobs[0], name:`shard ${shard}`})));
    fixture.testsJob(fixture.liveBrowser).conclusion = 'skipped';
  }, 'e2e-live.yml (job Chromium journeys · 1: skipped)'],
  ['a failed run past the first page of runs', fixture => {
    fixture.database.conclusion = 'failure';
    for (let run = 0; run < 100; run++) fixture.addRun('db-tests.yml', 'push');
  }, 'db-tests.yml (failure)'],
  ['an unfinished job', fixture => { databaseJob(fixture).status = 'in_progress'; }, 'db-tests.yml (job Database tests · shard 1: in_progress)'],
  ...['failure', 'skipped', 'cancelled', null].map(conclusion => [`a job with conclusion ${conclusion}`,
    fixture => { databaseJob(fixture).conclusion = conclusion; }, `db-tests.yml (job Database tests · shard 1: ${conclusion ?? 'missing conclusion'})`]),
  ['missing and red suites together', fixture => {
    fixture.runs['db-tests.yml'].pop();
    fixture.testsJob(fixture.liveBrowser).conclusion = 'cancelled';
    fixture.routeLoad.conclusion = 'failure';
  }, 'db-tests.yml (missing candidate run), e2e-live.yml (job Chromium journeys · 1: cancelled), route-load.yml (failure)'],
]) test(`production suite gate refuses ${reason}`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  change(fixture);
  const {refusals} = await suiteGate(fixture);
  assert.deepEqual(refusals, refused.split(', '));
});

for (const event of ['push', 'schedule', 'workflow_dispatch']) test(`a green push qualifies beside a ${event} cancelled before its jobs started`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  Object.assign(fixture.database, {event, conclusion:'cancelled'});
  fixture.jobs.set(fixture.database.id, []);
  const pushed = fixture.addRun('db-tests.yml', 'push');
  const {runs, refusals} = await suiteGate(fixture);
  assert.deepEqual(refusals, []);
  assert.deepEqual(runs.map(run => run.id), [pushed.id, fixture.caller.id, fixture.caller.id]);
  // Whether the cancelled run started any job is read from its first attempt, the only one the gate accepts.
  assert.ok(fixture.requests.every(({params}) => params.attempt_number === undefined || params.attempt_number === 1));
});

test('the database push run and the nightly run at the candidate prove production; a red fork run is ignored', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  Object.assign(fixture.addRun('db-tests.yml', 'pull_request'), {head_branch:'feature', head_repository:{full_name:'other/console'}, conclusion:'failure'});
  assert.deepEqual(await suiteGate(fixture), {refusals:[], pending:[], runs:[accepted('db-tests.yml', fixture.database),
    accepted('e2e-live.yml', fixture.caller), accepted('route-load.yml', fixture.caller)]});
  for (const {route, params} of fixture.requests) {
    assert.equal(params.owner + '/' + params.repo, candidate.repository);
    assert.equal(params.per_page, 100);
    if (route === 'GET /repos/{owner}/{repo}/actions/runs') {
      // Caller runs are found by commit across the repository, so a renamed or moved caller still lists its runs.
      assert.deepEqual(params, {owner:'example', repo:'console', per_page:100, head_sha:sha});
    } else if (params.workflow_id) {
      // Suite runs are listed on every branch, so a red run at the commit anywhere is seen.
      assert.deepEqual(params, {owner:'example', repo:'console', per_page:100, workflow_id:params.workflow_id, head_sha:sha});
      assert.equal(route, 'GET /repos/{owner}/{repo}/actions/workflows/{workflow_id}/runs');
    } else {
      assert.equal(route, 'GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}/jobs');
      assert.equal(params.attempt_number, 1);
    }
  }
});

// The shards of one workflow job share their step objects, so a row edits a fresh copy of one job's steps.
const liveSteps = (fixture, name) => {
  const job = fixture.jobs.get(fixture.liveBrowser.id).find(job => job.name === name);
  return job.steps = job.steps.map(step => ({...step}));
};

// A green dev push run proves its suite only with the complete inventory a nightly run must show.
for (const [reason, change, refused] of [
  ['live browser push missing a planned shard', fixture => {
    fixture.liveBrowser.event = 'push';
    const jobs = fixture.jobs.get(fixture.liveBrowser.id);
    jobs.splice(jobs.findIndex(job => job.name === 'Firefox UI states · shard 8'), 1);
  }, 'e2e-live.yml (expected one job Firefox UI states · shard 8, found 0)'],
  ['live browser push whose states shard 8 skipped its test step', fixture => {
    fixture.liveBrowser.event = 'push';
    liveSteps(fixture, 'Firefox UI states · shard 8').find(step => step.name === 'Firefox mocked states shard').conclusion = 'skipped';
  }, 'e2e-live.yml (job Firefox UI states · shard 8: step Firefox mocked states shard: skipped)'],
  ['live browser push whose states shard 8 lacks its test step', fixture => {
    fixture.liveBrowser.event = 'push';
    const steps = liveSteps(fixture, 'Firefox UI states · shard 8');
    steps.splice(steps.findIndex(step => step.name === 'Firefox mocked states shard'), 1);
  }, 'e2e-live.yml (job Firefox UI states · shard 8: expected one step Firefox mocked states shard, found 0)'],
  ['live browser push whose shard plan step failed', fixture => {
    fixture.liveBrowser.event = 'push';
    liveSteps(fixture, 'Build browser test application').find(step => step.name === 'Planned browser shards · 8/8/8').conclusion = 'failure';
  }, 'e2e-live.yml (missing or invalid live shard plan)'],
  ['database push missing a shard', fixture => {
    const jobs = fixture.jobs.get(fixture.database.id);
    jobs.splice(jobs.findIndex(job => job.name === 'Database tests · shard 4'), 1);
  }, 'db-tests.yml (expected one job Database tests · shard 4, found 0)'],
  ['database push with an added job', fixture => {
    fixture.jobs.get(fixture.database.id).push({...databaseJob(fixture), name:'Extra database probe'});
  }, 'db-tests.yml (unexpected job Extra database probe)'],
]) test(`production suite gate refuses a green ${reason}`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  change(fixture);
  assert.deepEqual((await suiteGate(fixture)).refusals, [refused]);
});

test('a green dev push with its complete inventory proves its suite', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  fixture.runs['nightly.yml'] = [];
  fixture.liveBrowser.event = 'push';
  assert.deepEqual(await suiteGate(fixture), {refusals:['route-load.yml (missing candidate run)'], pending:[],
    runs:[accepted('db-tests.yml', fixture.database), accepted('e2e-live.yml', fixture.liveBrowser)]});
});

test('a green dispatch is neither evidence nor held to the inventory', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const jobs = fixture.jobs.get(fixture.liveBrowser.id);
  jobs.splice(jobs.findIndex(job => job.name === 'Firefox UI states · shard 8'), 1);
  assert.deepEqual((await suiteGate(fixture)).refusals, []);
});

for (const status of [401, 403, 404, 429, 500]) {
  for (const endpoint of ['runs', 'jobs']) test(`suite ${endpoint} API propagates HTTP ${status} unchanged`, async () => {
    const fixture = suiteRunsFixture(sha, candidate.repository);
    const error = Object.assign(new Error('suite API unavailable', {cause:new Error('upstream error')}), {status});
    const {paginate} = fixture.github;
    fixture.github.paginate = async (route, params) => {
      if (route.endsWith('/' + endpoint)) throw error;
      return paginate(route, params);
    };
    await assert.rejects(() => suiteGate(fixture), actual => actual === error);
  });
}

test('suite jobs API error while checking a cancelled run propagates unchanged', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  fixture.database.conclusion = 'cancelled';
  fixture.addRun('db-tests.yml', 'push');
  const error = Object.assign(new Error('jobs unavailable'), {status:502});
  const {paginate} = fixture.github;
  fixture.github.paginate = async (route, params) => {
    if (params.run_id === fixture.database.id) throw error;
    return paginate(route, params);
  };
  await assert.rejects(() => suiteGate(fixture), actual => actual === error);
});

test('production suite gate propagates a programming error unchanged', async () => {
  const error = new TypeError('invalid jobs response');
  const github = {paginate:async () => { throw error; }};
  await assert.rejects(collectSuiteRuns(github, 'production', candidate), e => e === error);
});

test('suite gate fails for an environment without an explicit policy', async () => {
  await assert.rejects(() => collectSuiteRuns({}, 'candidate', candidate),
    {name:'AssertionError', message:/^PROMOTE_ENVIRONMENT: candidate has no suite policy$/});
});

// Nightly caller runs at the candidate. Any earlier one refuses it when it was re-run or any job in it neither succeeded
// nor was skipped, without reading names.
const floor = (fixture, detail) => `nightly.yml (run ${fixture.caller.id}: ${detail})`;
for (const [reason, change, refused] of [
  ['a red suite job', fixture => { fixture.callerJobs(fixture.caller, 'e2e-live.yml')[1].conclusion = 'failure'; },
    fixture => floor(fixture, `job ${callerName('e2e-live.yml')} / Chromium journeys · 1: failure`)],
  ['a failed planning job outside every suite', fixture => { fixture.jobs.get(fixture.caller.id)[0].conclusion = 'failure'; },
    fixture => floor(fixture, 'job Plan the nightly production candidate: failure')],
  ['a calling job that failed before calling its suite', fixture => {
    Object.assign(fixture.jobs.get(fixture.caller.id).find(job => job.name === callerName('db-tests.yml')), {conclusion:'failure'});
  }, fixture => floor(fixture, `job ${callerName('db-tests.yml')}: failure`)],
  ['a cancelled job', fixture => { fixture.callerJobs(fixture.caller, 'route-load.yml')[1].conclusion = 'cancelled'; },
    fixture => floor(fixture, `job ${callerName('route-load.yml')} / Route load performance budgets: cancelled`)],
  ['an unfinished job', fixture => {
    Object.assign(fixture.callerJobs(fixture.caller, 'route-load.yml')[1], {status:'in_progress', conclusion:null});
  }, fixture => floor(fixture, `job ${callerName('route-load.yml')} / Route load performance budgets: in_progress`)],
  ['a job without a conclusion', fixture => { fixture.callerJobs(fixture.caller, 'route-load.yml')[0].conclusion = null; },
    fixture => floor(fixture, `job ${callerName('route-load.yml')} / Build route performance application: missing conclusion`)],
  ['a re-run nightly run', fixture => { fixture.caller.run_attempt = 2; }, fixture => floor(fixture, 'expected first attempt')],
  ['a nightly run without a known attempt', fixture => { delete fixture.caller.run_attempt; }, fixture => floor(fixture, 'expected first attempt')],
  ['an invalid nightly run ID', fixture => { fixture.caller.id = 0; }, () => 'nightly.yml (invalid run ID)'],
  ...[{event:'workflow_dispatch'}, {head_branch:'feature'}].map(change => [`a red nightly run with ${JSON.stringify(change)}`, fixture => {
    Object.assign(fixture.caller, change);
    fixture.callerJobs(fixture.caller, 'e2e-live.yml')[0].conclusion = 'failure';
  }, fixture => floor(fixture, `job ${callerName('e2e-live.yml')} / Build browser test application: failure`)]),
  ['a red nightly run beside a newer green one', fixture => {
    fixture.callerJobs(fixture.caller, 'e2e-live.yml')[1].conclusion = 'failure';
    fixture.addCaller({skip:['db-tests.yml']});
  }, fixture => floor(fixture, `job ${callerName('e2e-live.yml')} / Chromium journeys · 1: failure`)],
]) test(`production suite gate refuses ${reason}`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  change(fixture);
  assert.deepEqual((await suiteGate(fixture)).refusals, [refused(fixture)]);
});

// A first-attempt nightly run on dev, scheduled, dispatched or woken there, proves a suite from the jobs under its calling job.
for (const event of ['workflow_dispatch', 'workflow_run']) test(`a nightly run on dev started by ${event} proves its suites as a scheduled one does`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  fixture.caller.event = event;
  assert.deepEqual(await suiteGate(fixture), {refusals:[], pending:[], runs:[accepted('db-tests.yml', fixture.database),
    accepted('e2e-live.yml', fixture.caller), accepted('route-load.yml', fixture.caller)]});
});

for (const [reason, change] of [
  ['a nightly run dispatched off dev', fixture => Object.assign(fixture.caller, {event:'workflow_dispatch', head_branch:'feature'})],
  ['a pushed nightly run', fixture => { fixture.caller.event = 'push'; }],
  // Only the schedule, a dispatch and a platform run's wake start a nightly run: one started any other way on dev is no evidence.
  ...['pull_request', 'repository_dispatch'].map(event =>
    [`a nightly run on dev started by ${event}`, fixture => { fixture.caller.event = event; }]),
  ['a nightly run off dev', fixture => { fixture.caller.head_branch = 'feature'; }],
  ['a nightly run on a branch whose name contains dev', fixture => { fixture.caller.head_branch = 'dev-hotfix'; }],
  ['a nightly run in a fork', fixture => { fixture.caller.head_repository.full_name = 'other/console'; }],
  ['a nightly run at another commit', fixture => { fixture.caller.head_sha = 'b'.repeat(40); }],
  ...['.github/workflows/e2e-live-partial.yml', 'other/.github/workflows/nightly.yml', '.github/workflows/nightly.yaml'].map(path =>
    [`a run of ${path}`, fixture => { fixture.caller.path = path; }]),
  ['a night that ran no suite', fixture => { fixture.jobs.set(fixture.caller.id, fixture.jobs.get(fixture.caller.id).slice(0, 1)); }],
  // A run that ended before any job started tested nothing, so it neither proves nor refuses.
  ...['startup_failure', 'cancelled'].map(conclusion => [`a nightly run that ended ${conclusion} before any job`, fixture => {
    fixture.caller.conclusion = conclusion;
    fixture.jobs.set(fixture.caller.id, []);
  }]),
]) test(`production suite gate takes no evidence from ${reason}`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  change(fixture);
  assert.deepEqual((await suiteGate(fixture)).refusals, ['e2e-live.yml (missing candidate run)', 'route-load.yml (missing candidate run)']);
});

for (const [reason, change, refused] of [
  ['a skipped suite job', fixture => { fixture.callerJobs(fixture.caller, 'e2e-live.yml').at(-1).conclusion = 'skipped'; },
    `e2e-live.yml (job ${callerName('e2e-live.yml')} / Firefox UI states · shard 8: skipped)`],
  ['a suite job from another run', fixture => { fixture.callerJobs(fixture.caller, 'route-load.yml')[0].run_id = fixture.database.id; },
    'route-load.yml (job identity mismatch)'],
  ['a suite job at another commit', fixture => { fixture.callerJobs(fixture.caller, 'route-load.yml')[0].head_sha = 'b'.repeat(40); },
    'route-load.yml (job identity mismatch)'],
  ['a suite job from another attempt', fixture => { fixture.callerJobs(fixture.caller, 'route-load.yml')[0].run_attempt = 2; },
    'route-load.yml (job identity mismatch)'],
  ...[0, undefined].map(attempt => [`a suite job with attempt ${attempt}`,
    fixture => { fixture.callerJobs(fixture.caller, 'route-load.yml')[0].run_attempt = attempt; }, 'route-load.yml (job identity mismatch)']),
  ['a missing suite job', fixture => {
    const jobs = fixture.jobs.get(fixture.caller.id);
    jobs.splice(jobs.indexOf(fixture.callerJobs(fixture.caller, 'route-load.yml')[1]), 1);
  }, 'route-load.yml (expected one job Route load performance budgets, found 0)'],
  ['a duplicated suite job', fixture => {
    fixture.jobs.get(fixture.caller.id).push({...fixture.callerJobs(fixture.caller, 'route-load.yml')[1]});
  }, 'route-load.yml (expected one job Route load performance budgets, found 2)'],
  ['an added suite job', fixture => {
    const [build] = fixture.callerJobs(fixture.caller, 'route-load.yml');
    fixture.jobs.get(fixture.caller.id).push({...build, name:`${callerName('route-load.yml')} / Extra route probe`});
  }, 'route-load.yml (unexpected job Extra route probe)'],
  ['an added live browser job', fixture => {
    const [build] = fixture.callerJobs(fixture.caller, 'e2e-live.yml');
    fixture.jobs.get(fixture.caller.id).push({...build, name:`${callerName('e2e-live.yml')} / Chromium journeys · 9`});
  }, 'e2e-live.yml (unexpected job Chromium journeys · 9)'],
  ['a missing live browser shard', fixture => {
    const jobs = fixture.jobs.get(fixture.caller.id);
    jobs.splice(jobs.findIndex(job => job.name.endsWith(' / Firefox UI states · shard 8')), 1);
  }, 'e2e-live.yml (expected one job Firefox UI states · shard 8, found 0)'],
]) test(`production suite gate refuses ${reason} in a nightly run`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  change(fixture);
  assert.deepEqual((await suiteGate(fixture)).refusals, [refused]);
});

test('a suite job belongs to its calling job only under the exact `<calling job> / ` prefix', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const [build] = fixture.callerJobs(fixture.caller, 'route-load.yml');
  const name = callerName('route-load.yml');
  fixture.runs['route-load.yml'] = [];
  // Green jobs whose names merely contain or extend the calling job's name are not part of its suite.
  for (const other of [`${name} extra / Route load performance budgets`, `Other ${name} / Route load performance budgets`, `${name}/Route load performance budgets`])
    fixture.jobs.get(fixture.caller.id).push({...build, name:other});
  assert.deepEqual((await suiteGate(fixture)).refusals, []);
});

test('production requires every shard from the live build plan of the nightly run', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const jobs = fixture.callerJobs(fixture.caller, 'e2e-live.yml');
  const plan = jobs.find(job => job.name.endsWith(' / Build browser test application')).steps.find(step => step.name.startsWith('Planned browser shards · '));
  plan.name = 'Planned browser shards · 8/8/9';
  const last = {...jobs.find(job => job.name.endsWith(' / Firefox UI states · shard 8'))};
  last.name = last.name.replace('shard 8', 'shard 9');
  assert.deepEqual((await suiteGate(fixture)).refusals, ['e2e-live.yml (expected one job Firefox UI states · shard 9, found 0)']);
  fixture.jobs.get(fixture.caller.id).push(last);
  assert.deepEqual((await suiteGate(fixture)).refusals, []);
  fixture.jobs.get(fixture.caller.id).push(last);
  assert.deepEqual((await suiteGate(fixture)).refusals, ['e2e-live.yml (expected one job Firefox UI states · shard 9, found 2)']);
});

test('skipped calling jobs neither prove nor refuse: a later night with nothing left to run keeps the commit proven', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const quiet = fixture.addCaller({skip:['db-tests.yml', 'e2e-live.yml', 'route-load.yml']});
  assert.deepEqual(await suiteGate(fixture), {refusals:[], pending:[], runs:[accepted('db-tests.yml', fixture.database),
    accepted('e2e-live.yml', fixture.caller), accepted('route-load.yml', fixture.caller)]});
  fixture.runs['nightly.yml'] = [quiet];
  assert.deepEqual((await suiteGate(fixture)).refusals, ['e2e-live.yml (missing candidate run)', 'route-load.yml (missing candidate run)']);
});

// A dispatch off dev at the candidate's commit plans nothing, so every job of it is skipped.
test('a nightly run dispatched off dev at the candidate, every job skipped, neither proves, refuses nor covers it', async () => {
  for (const status of ['in_progress', 'completed']) {
    const fixture = suiteRunsFixture(sha, candidate.repository);
    const off = Object.assign(fixture.addCaller({skip:['db-tests.yml', 'e2e-live.yml', 'route-load.yml']}),
      {event:'workflow_dispatch', head_branch:'feature', status, conclusion:status === 'completed' ? 'success' : null});
    for (const job of fixture.jobs.get(off.id)) job.conclusion = 'skipped';
    assert.deepEqual(await suiteGate(fixture), {refusals:[], pending:[], runs:[accepted('db-tests.yml', fixture.database),
      accepted('e2e-live.yml', fixture.caller), accepted('route-load.yml', fixture.caller)]}, status);
    assert.deepEqual(await suiteGate(fixture, {ownRun:9999}), {runs:[accepted('db-tests.yml', fixture.database)],
      refusals:['e2e-live.yml (missing candidate run)', 'route-load.yml (missing candidate run)'], pending:[], proven:fixture.caller}, status);
  }
});

test('a planning run ignores its own unfinished run; another one in progress covers the commit, and publishing refuses it', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  Object.assign(fixture.caller, {status:'in_progress', conclusion:null});
  for (const job of fixture.jobs.get(fixture.caller.id)) Object.assign(job, {status:'queued', conclusion:null});
  const missing = ['e2e-live.yml (missing candidate run)', 'route-load.yml (missing candidate run)'];
  assert.deepEqual(await suiteGate(fixture, {ownRun:fixture.caller.id}),
    {runs:[accepted('db-tests.yml', fixture.database)], refusals:missing, pending:[]});
  const covered = await suiteGate(fixture, {ownRun:fixture.caller.id + 1});
  assert.deepEqual([covered.refusals, covered.covering], [missing, fixture.caller]);
  // A queued run waits for the planning run's concurrency slot, so it covers nothing.
  fixture.caller.status = 'queued';
  assert.equal((await suiteGate(fixture, {ownRun:fixture.caller.id + 1})).covering, undefined);
  fixture.caller.status = 'in_progress';
  assert.deepEqual((await suiteGate(fixture)).refusals, [floor(fixture, 'job Plan the nightly production candidate: queued')]);
});

// The first run's promotion wakes as the backup run queued behind it starts. That run waits for that promotion and calls
// no suite, so publishing does not wait on it; one dispatched on dev queues in the same group and is taken alike. One that
// has called a suite, or any other run, refuses.
test('publishing takes an unfinished nightly run on dev that has called no suite as no evidence', async () => {
  for (const status of ['queued', 'in_progress']) {
    const fixture = suiteRunsFixture(sha, candidate.repository);
    const backup = Object.assign(fixture.addCaller({skip:['db-tests.yml', 'e2e-live.yml', 'route-load.yml']}), {status, conclusion:null});
    for (const job of fixture.jobs.get(backup.id)) Object.assign(job, {status:'queued', conclusion:null});
    fixture.jobs.get(backup.id)[0].status = status;
    const proven = [accepted('db-tests.yml', fixture.database), accepted('e2e-live.yml', fixture.caller), accepted('route-load.yml', fixture.caller)];
    assert.deepEqual(await suiteGate(fixture), {runs:proven, refusals:[], pending:[]}, status);
    backup.event = 'workflow_dispatch';
    assert.deepEqual(await suiteGate(fixture), {runs:proven, refusals:[], pending:[]}, `dispatched ${status}`);
    for (const change of [{event:'push'}, {event:'workflow_dispatch', head_branch:'feature'}, {head_branch:'feature'}]) {
      Object.assign(backup, change);
      assert.deepEqual((await suiteGate(fixture)).refusals,
        [`nightly.yml (run ${backup.id}: job Plan the nightly production candidate: ${status})`], JSON.stringify(change));
      Object.assign(backup, {event:'schedule', head_branch:'dev'});
    }
  }
});

// Planning that failed, timed out or was cancelled leaves its calling jobs skipped: the run called no suite, so it carries no
// suite result. It refuses nothing when the next run plans or when that run's promotion publishes.
test('a completed nightly run in which only its red planning job ran refuses nothing', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const failed = Object.assign(fixture.addCaller({skip:['db-tests.yml', 'e2e-live.yml', 'route-load.yml']}), {conclusion:'failure'});
  fixture.jobs.get(failed.id)[0].conclusion = 'failure';
  const proven = [accepted('db-tests.yml', fixture.database), accepted('e2e-live.yml', fixture.caller), accepted('route-load.yml', fixture.caller)];
  assert.deepEqual(await suiteGate(fixture), {runs:proven, refusals:[], pending:[]});
  assert.deepEqual((await suiteGate(fixture, {ownRun:9999})).refusals.filter(refusal => !refusal.endsWith('(missing candidate run)')), []);
  // Only a completed run counts as one: unfinished, a run off dev may yet call a suite. A red job beside any other job that
  // ran still refuses, as it always has.
  Object.assign(failed, {status:'in_progress', event:'workflow_dispatch', head_branch:'feature'});
  assert.deepEqual((await suiteGate(fixture)).refusals, [`nightly.yml (run ${failed.id}: job Plan the nightly production candidate: failure)`]);
  Object.assign(failed, {status:'completed', event:'schedule', head_branch:'dev'});
  fixture.jobs.get(failed.id)[1].conclusion = 'success';
  assert.deepEqual((await suiteGate(fixture)).refusals, [`nightly.yml (run ${failed.id}: job Plan the nightly production candidate: failure)`]);
  // Only the planning job: a lone red job of another name, here a calling job that failed before calling its suite,
  // still refuses.
  const lone = Object.assign(fixture.addCaller({skip:['db-tests.yml', 'e2e-live.yml', 'route-load.yml']}), {conclusion:'failure'});
  const [planned, calling] = fixture.jobs.get(lone.id);
  Object.assign(planned, {conclusion:'skipped'});
  Object.assign(calling, {conclusion:'failure'});
  fixture.jobs.get(failed.id)[1].conclusion = 'skipped';
  assert.deepEqual((await suiteGate(fixture)).refusals, [`nightly.yml (run ${lone.id}: job ${calling.name}: failure)`]);
  assert.equal(planned.name, planningJob, 'the planning job as nightly.yml names it');
});

// While planning, each run that calls a suite proves it afresh: a nightly run's green stands in for no suite, and `proven`
// names the newest nightly run on dev that ended green after calling one. Its red still refuses, and publishing reads its green.
test('while planning, a green nightly run stands in for no suite, and the newest one is named as proving the commit', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const missing = ['e2e-live.yml (missing candidate run)', 'route-load.yml (missing candidate run)'];
  assert.deepEqual(await suiteGate(fixture, {ownRun:9999}),
    {runs:[accepted('db-tests.yml', fixture.database)], refusals:missing, pending:[], proven:fixture.caller});
  // A newer run that called no suite proves nothing; the newest that did is named, whatever the listing order.
  const newer = fixture.addCaller({skip:['db-tests.yml']});
  fixture.addCaller({skip:['db-tests.yml', 'e2e-live.yml', 'route-load.yml']});
  for (const order of ['newest first', 'oldest first']) {
    assert.equal((await suiteGate(fixture, {ownRun:9999})).proven, newer, order);
    fixture.runs['nightly.yml'].reverse();
  }
  // Only one that ended green, on dev, scheduled or dispatched there.
  for (const [change, proven] of [[{event:'workflow_dispatch'}, newer], [{conclusion:'cancelled'}, fixture.caller], [{event:'push'}, fixture.caller],
    [{event:'workflow_dispatch', head_branch:'feature'}, fixture.caller], [{head_branch:'feature'}, fixture.caller]]) {
    const saved = {conclusion:newer.conclusion, event:newer.event, head_branch:newer.head_branch};
    Object.assign(newer, change);
    assert.equal((await suiteGate(fixture, {ownRun:9999})).proven, proven, JSON.stringify(change));
    Object.assign(newer, saved);
  }
  // Publishing still reads every green nightly run, and names none.
  assert.deepEqual(await suiteGate(fixture), {refusals:[], pending:[], runs:[accepted('db-tests.yml', fixture.database),
    accepted('e2e-live.yml', newer), accepted('e2e-live.yml', fixture.caller), accepted('route-load.yml', newer), accepted('route-load.yml', fixture.caller)]});
  // A red one still refuses while planning.
  fixture.callerJobs(fixture.caller, 'route-load.yml')[1].conclusion = 'failure';
  assert.deepEqual((await suiteGate(fixture, {ownRun:9999})).refusals,
    [floor(fixture, `job ${callerName('route-load.yml')} / Route load performance budgets: failure`)]);
});

// Publishing refuses any unfinished run at the candidate. While the nightly run plans, only a dev push run in progress
// leaves its suite pending; a queued one can still be replaced by a newer push, and no other unfinished run stands in.
const planning = fixture => suiteGate(fixture, {ownRun:9999});
for (const [reason, change, planned, published] of [
  ['a dev push in progress', fixture => {}, {pending:[{workflow:'db-tests.yml', id:1}], refusals:[]}, ['db-tests.yml (in_progress)']],
  // A run waiting for its concurrency slot, a runner or an approval has not started testing the candidate.
  ...['queued', 'pending', 'waiting', 'requested'].map(status => [`a ${status} dev push`, fixture => { fixture.database.status = status; },
    {pending:[], refusals:['db-tests.yml (missing candidate run)']}, [`db-tests.yml (${status})`]]),
  ...['workflow_dispatch', 'pull_request', 'schedule'].map(event => [`a ${event} in progress`, fixture => { fixture.database.event = event; },
    {pending:[], refusals:['db-tests.yml (missing candidate run)']}, ['db-tests.yml (in_progress)']]),
  ['a push in progress off dev', fixture => { fixture.database.head_branch = 'feature'; },
    {pending:[], refusals:['db-tests.yml (missing candidate run)']}, ['db-tests.yml (in_progress)']],
  ['a push in progress on a branch whose name contains dev', fixture => { fixture.database.head_branch = 'dev-hotfix'; },
    {pending:[], refusals:['db-tests.yml (missing candidate run)']}, ['db-tests.yml (in_progress)']],
  // A red run decides, wherever it sits in the listing.
  ...[false, true].map(newer => [`a dev push in progress ${newer ? 'before' : 'after'} a red dispatch`, fixture => {
    const red = fixture.addRun('db-tests.yml', 'workflow_dispatch');
    red.conclusion = 'failure';
    if (!newer) fixture.runs['db-tests.yml'].reverse();
  }, {pending:[], refusals:['db-tests.yml (failure)']}, ['db-tests.yml (failure)']]),
]) test(`an unfinished database run: ${reason}`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  for (const workflow of ['nightly.yml', 'e2e-live.yml', 'route-load.yml']) fixture.runs[workflow] = [];
  Object.assign(fixture.database, {status:'in_progress', conclusion:null});
  change(fixture);
  const plan = await planning(fixture);
  assert.deepEqual({pending:plan.pending, refusals:plan.refusals.filter(refusal => refusal.startsWith('db-tests.yml'))}, planned);
  assert.deepEqual((await suiteGate(fixture)).refusals.filter(refusal => refusal.startsWith('db-tests.yml')), published);
});

for (const [direct, called, refused] of [
  ['green', 'green', []],
  ['red', 'green', ['db-tests.yml (failure)']],
  ['green', 'red', [caller => `nightly.yml (run ${caller.id}: job ${callerName('db-tests.yml')} / Database tests · shard 1: failure)`]],
  ['missing', 'green', []],
  // The nightly run skips a suite a dev push run proved at the candidate; the skipped calling job is no evidence either way.
  ['green', 'skipped', []],
  ['missing', 'skipped', ['db-tests.yml (missing candidate run)']],
]) test(`direct ${direct} and nightly ${called} database evidence ${refused.length ? 'refuses' : 'qualifies'} production`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  // Only the nightly run can prove the other two suites; their dispatches never count.
  for (const workflow of ['nightly.yml', 'e2e-live.yml', 'route-load.yml']) fixture.runs[workflow] = [];
  const caller = fixture.addCaller({skip:called === 'skipped' ? ['db-tests.yml'] : []});
  if (direct === 'red') fixture.database.conclusion = 'failure';
  if (direct === 'missing') fixture.runs['db-tests.yml'] = [];
  if (called === 'red') fixture.callerJobs(caller, 'db-tests.yml').find(job => job.name.endsWith(' / Database tests · shard 1')).conclusion = 'failure';
  const {runs, refusals} = await suiteGate(fixture);
  assert.deepEqual(refusals, refused.map(refusal => typeof refusal === 'function' ? refusal(caller) : refusal));
  if (!refused.length) assert.deepEqual(runs.filter(run => run.workflow === 'db-tests.yml').map(run => run.id),
    direct === 'missing' ? [caller.id] : called === 'skipped' ? [fixture.database.id] : [fixture.database.id, caller.id]);
});

// The calling job names and suite inventories come from the candidate's tree, which defined its nightly run's jobs.
function tree(t, edit, workflow = 'nightly.yml') {
  const dir = mkdtempSync(join(tmpdir(), 'suite-tree-'));
  t.after(() => rmSync(dir, {recursive:true, force:true}));
  cpSync(join(root, '.github/workflows'), join(dir, '.github/workflows'), {recursive:true});
  const file = join(dir, '.github/workflows', workflow);
  writeFileSync(file, edit(readFileSync(file, 'utf8')));
  return dir;
}

test('a red nightly run still refuses after its calling jobs are renamed', async t => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  fixture.callerJobs(fixture.caller, 'route-load.yml')[1].conclusion = 'failure';
  const renamed = tree(t, source => source.replaceAll('name: Nightly ', 'name: Renamed nightly ').replace('Plan the nightly', 'Choose the nightly'));
  assert.deepEqual((await suiteGate(fixture, {root:renamed})).refusals,
    [floor(fixture, `job ${callerName('route-load.yml')} / Route load performance budgets: failure`)]);
});

test('a red run of a caller whose file is gone still refuses', async t => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  fixture.callerJobs(fixture.caller, 'e2e-live.yml')[0].conclusion = 'failure';
  const empty = mkdtempSync(join(tmpdir(), 'suite-tree-'));
  t.after(() => rmSync(empty, {recursive:true, force:true}));
  assert.deepEqual((await suiteGate(fixture, {root:empty})).refusals,
    [floor(fixture, `job ${callerName('e2e-live.yml')} / Build browser test application: failure`)]);
});

test('a green nightly run whose calling jobs no longer match the tree proves nothing', async t => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const renamed = tree(t, source => source.replaceAll('name: Nightly ', 'name: Renamed nightly '));
  assert.deepEqual((await suiteGate(fixture, {root:renamed})).refusals,
    ['e2e-live.yml (missing candidate run)', 'route-load.yml (missing candidate run)']);
});

test('a suite inventory comes from the candidate tree, not the gate checkout', async t => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const renamed = tree(t, source => source.replace('name: Route load performance budgets', 'name: Route load budgets'), 'route-load.yml');
  assert.deepEqual((await suiteGate(fixture, {root:renamed})).refusals,
    ['route-load.yml (expected one job Route load budgets, found 0)']);
  // So does the inventory a database push run is checked against.
  const database = tree(t, source => source.replace('name: Reconcile database test results', 'name: Reconcile database results'), 'db-tests.yml');
  assert.deepEqual((await suiteGate(fixture, {root:database})).refusals,
    ['db-tests.yml (expected one job Reconcile database results, found 0)']);
});

test('a suite with two calling jobs is a configuration error', async t => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const doubled = tree(t, source => `${source}
  route-load-again:
    name: Nightly route load again
    needs: candidate
    permissions: {contents: read}
    uses: ./.github/workflows/route-load.yml
`);
  await assert.rejects(suiteGate(fixture, {root:doubled}),
    {name:'AssertionError', message:/^PROMOTE_ENVIRONMENT: route-load.yml needs one calling job in \.github\/workflows\/nightly\.yml/});
  // A job calling a file whose name merely ends in the suite file name is not a calling job of that suite.
  const other = tree(t, source => `${source}
  route-load-partial:
    name: Nightly partial route load
    needs: candidate
    permissions: {contents: read}
    uses: ./.github/workflows/partial-route-load.yml
`);
  assert.deepEqual((await suiteGate(fixture, {root:other})).refusals, []);
});
