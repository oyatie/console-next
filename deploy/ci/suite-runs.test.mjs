// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { suiteRunsFixture } from './fixtures/suite-runs.mjs';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const {collectSuiteRuns} = await import(pathToFileURL(resolve(root, 'deploy/ci/gates.mjs')));
const sha = 'a'.repeat(40);
const since = '2026-11-29T10:00:00Z';
const candidate = {sha, repository:'example/console', run:{created_at:since}};
const databaseJob = fixture => fixture.testsJob(fixture.database);
const suiteGate = fixture => collectSuiteRuns(fixture.github, 'production', candidate);

for (const [reason, change, refused] of [
  ['a missing run', fixture => fixture.runs['db-tests.yml'].pop(), 'db-tests.yml (missing candidate run)'],
  ['another SHA', fixture => { fixture.database.head_sha = 'b'.repeat(40); }, 'db-tests.yml (missing candidate run)'],
  ['another branch', fixture => { fixture.database.head_branch = 'main'; }, 'db-tests.yml (missing candidate run)'],
  ['a partial live browser dispatch', fixture => {
    Object.assign(fixture.liveBrowser, {event:'workflow_dispatch', path:'.github/workflows/e2e-live-partial.yml'});
  }, 'e2e-live.yml (missing candidate run)'],
  ['a fork run', fixture => { fixture.database.head_repository.full_name = 'other/console'; }, 'db-tests.yml (missing candidate run)'],
  ...['pull_request', 'merge_group', 'workflow_run'].map(event => [`a lone ${event} run`,
    fixture => { fixture.database.event = event; }, 'db-tests.yml (missing candidate run)']),
  ['a red push followed by a green pull request', fixture => {
    fixture.database.conclusion = 'failure';
    fixture.addRun('db-tests.yml', 'pull_request');
  }, 'db-tests.yml (failure)'],
  ['an unfinished run', fixture => { fixture.liveBrowser.status = 'in_progress'; }, 'e2e-live.yml (in_progress)'],
  ['a missing run conclusion', fixture => { fixture.database.conclusion = null; }, 'db-tests.yml (missing conclusion)'],
  ['a newer failed run', fixture => { fixture.addRun('e2e-live.yml', 'schedule').conclusion = 'failure'; }, 'e2e-live.yml (failure)'],
  ['an older failed run followed by green', fixture => {
    fixture.liveBrowser.conclusion = 'failure';
    fixture.addRun('e2e-live.yml', 'schedule');
  }, 'e2e-live.yml (failure)'],
  ['an older cancelled run followed by green', fixture => {
    fixture.routeLoad.conclusion = 'cancelled';
    fixture.addRun('route-load.yml', 'schedule');
  }, 'route-load.yml (cancelled)'],
  ['a green nightly after a dispatch skipped Firefox', fixture => {
    fixture.liveBrowser.event = 'workflow_dispatch';
    Object.assign(fixture.testsJob(fixture.liveBrowser), {name:'firefox-states', conclusion:'skipped'});
    fixture.addRun('e2e-live.yml', 'schedule');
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
  ['a job without status', fixture => { delete databaseJob(fixture).status; }, 'db-tests.yml (job tests: unfinished)'],
  ['an unfinished push reporting cancellation beside a green schedule', fixture => {
    Object.assign(fixture.database, {status:'in_progress', conclusion:'cancelled'});
    fixture.jobs.set(fixture.database.id, []);
    fixture.addRun('db-tests.yml', 'schedule');
  }, 'db-tests.yml (in_progress)'],
  ['a failed push with no jobs beside a green schedule', fixture => {
    fixture.database.conclusion = 'failure';
    fixture.jobs.set(fixture.database.id, []);
    fixture.addRun('db-tests.yml', 'schedule');
  }, 'db-tests.yml (failure)'],
  ['a cancelled push with jobs beside a green schedule', fixture => {
    fixture.database.conclusion = 'cancelled';
    fixture.addRun('db-tests.yml', 'schedule');
  }, 'db-tests.yml (cancelled)'],
  ...['push', 'schedule', 'workflow_dispatch'].map(event => [`only a ${event} cancelled before its jobs started`, fixture => {
    Object.assign(fixture.database, {event, conclusion:'cancelled'});
    fixture.jobs.set(fixture.database.id, []);
  }, 'db-tests.yml (missing candidate run)']),
  ['a red push behind a zero-job cancelled schedule and a green schedule', fixture => {
    fixture.database.conclusion = 'failure';
    const cancelled = fixture.addRun('db-tests.yml', 'schedule');
    cancelled.conclusion = 'cancelled';
    fixture.jobs.set(cancelled.id, []);
    fixture.addRun('db-tests.yml', 'schedule');
  }, 'db-tests.yml (failure)'],
  ['a cancelled push whose only job was cancelled beside a green schedule', fixture => {
    fixture.database.conclusion = 'cancelled';
    fixture.jobs.set(fixture.database.id, [{...databaseJob(fixture), conclusion:'cancelled'}]);
    fixture.addRun('db-tests.yml', 'schedule');
  }, 'db-tests.yml (cancelled)'],
  ['a cancelled rerun of a run that never started beside a green schedule', fixture => {
    Object.assign(fixture.database, {conclusion:'cancelled', run_attempt:2});
    fixture.jobs.set(fixture.database.id, []);
    fixture.addRun('db-tests.yml', 'schedule');
  }, 'db-tests.yml (expected first attempt)'],
  ['a skipped job past the first page of jobs', fixture => {
    const jobs = fixture.jobs.get(fixture.liveBrowser.id);
    jobs.unshift(...Array.from({length:100}, (_, shard) => ({...jobs[0], name:`shard ${shard}`})));
    fixture.testsJob(fixture.liveBrowser).conclusion = 'skipped';
  }, 'e2e-live.yml (job Chromium journeys · 1: skipped)'],
  ['a failed run past the first page of runs', fixture => {
    fixture.database.conclusion = 'failure';
    for (let run = 0; run < 100; run++) fixture.addRun('db-tests.yml', 'schedule');
  }, 'db-tests.yml (failure)'],
  ['an unfinished job', fixture => { databaseJob(fixture).status = 'in_progress'; }, 'db-tests.yml (job tests: in_progress)'],
  ...['failure', 'skipped', 'cancelled', null].map(conclusion => [`a job with conclusion ${conclusion}`,
    fixture => { databaseJob(fixture).conclusion = conclusion; }, `db-tests.yml (job tests: ${conclusion ?? 'missing conclusion'})`]),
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

for (const event of ['push', 'schedule', 'workflow_dispatch']) test(`a green schedule qualifies beside a ${event} cancelled before its jobs started`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  Object.assign(fixture.database, {event, conclusion:'cancelled'});
  fixture.jobs.set(fixture.database.id, []);
  const scheduled = fixture.addRun('db-tests.yml', 'schedule');
  const {runs, refusals} = await suiteGate(fixture);
  assert.deepEqual(refusals, []);
  assert.deepEqual(runs.map(run => run.id), [scheduled.id, fixture.liveBrowser.id, fixture.routeLoad.id]);
});

test('production suite gate admits first-attempt successes and ignores a newer fork run', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  fixture.addRun('db-tests.yml', 'push').head_repository.full_name = 'other/console';
  assert.deepEqual(await suiteGate(fixture), {refusals:[], runs:[fixture.database, fixture.liveBrowser, fixture.routeLoad]
    .map(({id, path, run_attempt, html_url}) => ({workflow:path.split('/').at(-1), id, run_attempt, html_url}))});
  for (const {route, params} of fixture.requests) {
    assert.equal(params.owner + '/' + params.repo, candidate.repository);
    assert.equal(params.per_page, 100);
    if (params.workflow_id) {
      assert.equal(route, 'GET /repos/{owner}/{repo}/actions/workflows/{workflow_id}/runs');
      assert.equal(params.branch, 'dev');
      // Caller runs start at the dev tip, so they are listed from the candidate's platform run onwards.
      if (params.workflow_id === 'nightly.yml') assert.deepEqual([params.head_sha, params.created], [undefined, `>=${since}`]);
      else assert.equal(params.head_sha, sha);
    } else {
      assert.equal(route, 'GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}/jobs');
      assert.equal(params.attempt_number, 1);
    }
  }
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
  fixture.addRun('db-tests.yml', 'schedule');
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


test('production requires every shard from the live build plan', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const jobs = fixture.jobs.get(fixture.liveBrowser.id);
  const plan = jobs.find(job => job.name === 'Build browser test application').steps.find(step => step.name.startsWith('Planned browser shards · '));
  plan.name = 'Planned browser shards · 8/8/9';
  const last = {...jobs.find(job => job.name === 'Firefox UI states · shard 8'), name:'Firefox UI states · shard 9'};
  assert.match((await suiteGate(fixture)).refusals[0], /expected one job Firefox UI states · shard 9, found 0/);
  jobs.push(last);
  assert.deepEqual((await suiteGate(fixture)).refusals, []);
  jobs.push(last);
  assert.match((await suiteGate(fixture)).refusals[0], /expected one job Firefox UI states · shard 9, found 2/);
});

// Nightly caller evidence: the caller runs at the dev tip and its suites check out the candidate it names.
const tip = 'c'.repeat(40);
function callerFixture(options) {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  for (const workflow of ['db-tests.yml', 'e2e-live.yml', 'route-load.yml']) fixture.runs[workflow] = [];
  fixture.caller = fixture.addCaller({tip, ...options});
  return fixture;
}
const callerRun = run => ({workflow:null, id:run.id, run_attempt:1, html_url:run.html_url});
const suiteFiles = ['db-tests.yml', 'e2e-live.yml', 'route-load.yml'];

test('a nightly caller run at the dev tip proves every suite at the candidate it checked out', async () => {
  const fixture = callerFixture();
  assert.notEqual(fixture.caller.head_sha, sha);
  assert.deepEqual(await suiteGate(fixture), {refusals:[],
    runs:suiteFiles.map(workflow => ({...callerRun(fixture.caller), workflow}))});
  const listing = fixture.requests.find(({params}) => params.workflow_id === 'nightly.yml');
  assert.deepEqual(listing.params, {owner:'example', repo:'console', per_page:100, workflow_id:'nightly.yml', branch:'dev', created:`>=${since}`});
  assert.ok(fixture.requests.some(({params}) => params.run_id === fixture.caller.id && params.attempt_number === 1));
});

for (const [reason, change, refused] of [
  ['a caller run at another SHA', fixture => {
    fixture.jobs.get(fixture.caller.id)[0].steps[0].name = `Nightly candidate ${'b'.repeat(40)}`;
  }, suiteFiles.map(workflow => `${workflow} (missing candidate run)`)],
  ['a caller run that never chose a candidate', fixture => {
    fixture.jobs.get(fixture.caller.id)[0].steps = [];
  }, suiteFiles.map(workflow => `${workflow} (missing candidate run)`)],
  ['a second attempt of the caller run', fixture => { fixture.caller.run_attempt = 2; },
    suiteFiles.map(workflow => `${workflow} (expected first attempt)`)],
  ['a caller run off dev', fixture => { fixture.caller.head_branch = 'feature'; },
    suiteFiles.map(workflow => `${workflow} (missing candidate run)`)],
  ['a caller run in a fork', fixture => { fixture.caller.head_repository.full_name = 'other/console'; },
    suiteFiles.map(workflow => `${workflow} (missing candidate run)`)],
  ['a pull request caller run', fixture => { fixture.caller.event = 'pull_request'; },
    suiteFiles.map(workflow => `${workflow} (missing candidate run)`)],
  ['a partial live browser dispatcher posing as the caller', fixture => {
    fixture.caller.path = '.github/workflows/e2e-live-partial.yml';
  }, suiteFiles.map(workflow => `${workflow} (missing candidate run)`)],
  ['a caller run that skipped its binding step', fixture => {
    fixture.jobs.get(fixture.caller.id)[0].steps[0].conclusion = 'skipped';
  }, suiteFiles.map(workflow => `${workflow} (missing candidate run)`)],
  ['an invalid caller run ID', fixture => { fixture.caller.id = 0; },
    suiteFiles.map(workflow => `${workflow} (invalid run ID)`)],
  ['a missing suite', fixture => {
    fixture.jobs.set(fixture.caller.id, fixture.jobs.get(fixture.caller.id).filter(job =>
      !job.name.startsWith(`${fixture.callerName('e2e-live.yml')} / `)));
  }, ['e2e-live.yml (missing suite jobs)']],
  ['a missing suite job', fixture => {
    const jobs = fixture.jobs.get(fixture.caller.id);
    jobs.splice(jobs.findIndex(job => job.name.endsWith(' / Database tests · shard 3')), 1);
  }, ['db-tests.yml (expected one job Database tests · shard 3, found 0)']],
  ['a missing live browser shard', fixture => {
    const jobs = fixture.jobs.get(fixture.caller.id);
    jobs.splice(jobs.findIndex(job => job.name.endsWith(' / Firefox UI states · shard 8')), 1);
  }, ['e2e-live.yml (expected one job Firefox UI states · shard 8, found 0)']],
  ['an added suite job', fixture => {
    const [route] = fixture.callerJobs(fixture.caller, 'route-load.yml');
    fixture.jobs.get(fixture.caller.id).push({...route, name:`${fixture.callerName('route-load.yml')} / Extra route probe`});
  }, ['route-load.yml (unexpected job Extra route probe)']],
  ['a red suite job', fixture => {
    fixture.callerJobs(fixture.caller, 'db-tests.yml')[2].conclusion = 'failure';
  }, ['db-tests.yml (job Nightly database tests / Database tests · shard 2: failure)']],
  ['a skipped suite job', fixture => {
    fixture.callerJobs(fixture.caller, 'e2e-live.yml').at(-1).conclusion = 'skipped';
  }, ['e2e-live.yml (job Nightly browser journeys / Firefox UI states · shard 8: skipped)']],
  ['a suite whose caller job was skipped, without other evidence', fixture => {
    const name = fixture.callerName('route-load.yml');
    const jobs = fixture.jobs.get(fixture.caller.id).filter(job => !job.name.startsWith(`${name} / `));
    jobs.push({name, run_id:fixture.caller.id, head_sha:tip, run_attempt:1, status:'completed', conclusion:'skipped'});
    fixture.jobs.set(fixture.caller.id, jobs);
  }, ['route-load.yml (missing candidate run)']],
  ['a suite whose caller job failed before calling it', fixture => {
    const name = fixture.callerName('route-load.yml');
    const jobs = fixture.jobs.get(fixture.caller.id).filter(job => !job.name.startsWith(`${name} / `));
    jobs.push({name, run_id:fixture.caller.id, head_sha:tip, run_attempt:1, status:'completed', conclusion:'failure'});
    fixture.jobs.set(fixture.caller.id, jobs);
  }, ['route-load.yml (job Nightly route load: failure)']],
  ['an unfinished suite job', fixture => {
    Object.assign(fixture.callerJobs(fixture.caller, 'route-load.yml')[1], {status:'in_progress', conclusion:null});
  }, ['route-load.yml (job Nightly route load / Route load performance budgets: in_progress)']],
  ['a suite job checked out at another SHA', fixture => {
    const job = fixture.callerJobs(fixture.caller, 'db-tests.yml')[0];
    job.steps.find(step => step.name.startsWith('Check out ')).name = `Check out ${tip}`;
  }, ['db-tests.yml (job Nightly database tests / Restore database test timings: not checked out at the candidate)']],
  ['a suite job without its checkout', fixture => {
    const job = fixture.callerJobs(fixture.caller, 'route-load.yml')[0];
    job.steps = job.steps.filter(step => !step.name.startsWith('Check out '));
  }, ['route-load.yml (job Nightly route load / Build route performance application: not checked out at the candidate)']],
  ['a suite job whose candidate checkout was skipped', fixture => {
    const job = fixture.callerJobs(fixture.caller, 'db-tests.yml')[1];
    job.steps.find(step => step.name === `Check out ${sha}`).conclusion = 'skipped';
  }, ['db-tests.yml (job Nightly database tests / Database tests · shard 1: not checked out at the candidate)']],
  ['a suite job with two candidate checkouts', fixture => {
    const job = fixture.callerJobs(fixture.caller, 'route-load.yml')[1];
    job.steps.push({name:`Check out ${sha}`, status:'completed', conclusion:'success'});
  }, ['route-load.yml (job Nightly route load / Route load performance budgets: not checked out at the candidate)']],
  ['a suite job from another attempt', fixture => {
    fixture.callerJobs(fixture.caller, 'db-tests.yml')[0].run_attempt = 2;
  }, ['db-tests.yml (job identity mismatch)']],
  ['an earlier red caller run at the same candidate', fixture => {
    fixture.callerJobs(fixture.caller, 'e2e-live.yml')[1].conclusion = 'failure';
    fixture.addCaller({tip, event:'workflow_dispatch'});
  }, ['e2e-live.yml (job Nightly browser journeys / Chromium journeys · 1: failure)']],
  ['a caller rerun whose later attempt chose the candidate', fixture => {
    // Re-running the candidate job selects again; that attempt's suites exercised this SHA.
    const first = structuredClone(fixture.jobs.get(fixture.caller.id));
    first[0].steps[0].name = `Nightly candidate ${'b'.repeat(40)}`;
    fixture.caller.run_attempt = 2;
    const {paginate} = fixture.github;
    fixture.github.paginate = async (route, params) =>
      params.run_id === fixture.caller.id && params.attempt_number === 1 ? first : paginate(route, params);
  }, suiteFiles.map(workflow => `${workflow} (expected first attempt)`)],
  ['a caller run without a known attempt', fixture => { delete fixture.caller.run_attempt; },
    suiteFiles.map(workflow => `${workflow} (invalid run attempt)`)],
]) test(`production suite gate refuses ${reason}`, async () => {
  const fixture = callerFixture();
  change(fixture);
  assert.deepEqual((await suiteGate(fixture)).refusals, refused);
});

for (const [direct, called, refused] of [
  ['green', 'green', []],
  ['red', 'green', ['db-tests.yml (failure)']],
  ['green', 'red', ['db-tests.yml (job Nightly database tests / Database tests · shard 1: failure)']],
  ['missing', 'green', []],
  // The nightly run skips a suite already green at the candidate; the skipped calling job is no evidence either way.
  ['green', 'skipped', []],
  ['missing', 'skipped', ['db-tests.yml (missing candidate run)']],
]) test(`direct ${direct} and caller ${called} evidence ${refused.length ? 'refuses' : 'qualifies'} production`, async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  const caller = fixture.addCaller({tip});
  if (direct === 'red') fixture.database.conclusion = 'failure';
  if (direct === 'missing') fixture.runs['db-tests.yml'] = [];
  if (called === 'red') fixture.callerJobs(caller, 'db-tests.yml')[1].conclusion = 'failure';
  if (called === 'skipped') {
    const name = fixture.callerName('db-tests.yml');
    fixture.jobs.set(caller.id, [...fixture.jobs.get(caller.id).filter(job => !job.name.startsWith(`${name} / `)),
      {name, run_id:caller.id, head_sha:tip, run_attempt:1, status:'completed', conclusion:'skipped', steps:[]}]);
  }
  const {runs, refusals} = await suiteGate(fixture);
  assert.deepEqual(refusals, refused);
  if (!refused.length) assert.deepEqual(runs.filter(run => run.workflow === 'db-tests.yml').map(run => run.id),
    direct === 'missing' ? [caller.id] : called === 'skipped' ? [fixture.database.id] : [fixture.database.id, caller.id]);
});

test('the suite gate needs the candidate platform run to bound caller evidence', async () => {
  const fixture = suiteRunsFixture(sha, candidate.repository);
  await assert.rejects(collectSuiteRuns(fixture.github, 'production', {sha, repository:candidate.repository}),
    {name:'AssertionError', message:/^PROMOTE_NOT_GREEN: /});
});
