// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { runInNewContext } from 'node:vm';
import { load } from 'js-yaml';
import { callerName, platformJobNames, suiteRunsFixture } from './fixtures/suite-runs.mjs';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const read = file => load(readFileSync(join(root, '.github/workflows', file), 'utf8'));
const {nightlyProof, planNightly} = await import(pathToFileURL(join(root, 'deploy/ci/promote.mjs')));
const gatesPolicy = JSON.parse(readFileSync(join(root, 'deploy/gates.json'), 'utf8'));
const nightly = read('nightly.yml');
const suites = gatesPolicy.environmentSuites.production;
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
const expression = value => value.replace(/^\$\{\{\s*|\s*\}\}$/g, '');
const callers = Object.fromEntries(suites.map(suite =>
  [suite, Object.entries(nightly.jobs).filter(([, job]) => job.uses === `./.github/workflows/${suite}`)]));
// The remote actions the called suites run today, each pinned to a full commit.
const suiteActions = ['step-security/harden-runner', 'actions/checkout', 'actions/setup-node', 'actions/download-artifact',
  'actions/upload-artifact'];

test('the nightly run tests its own commit: the suites take no commit input and check out no other ref', () => {
  assert.deepEqual(gatesPolicy.suiteCallers, ['nightly.yml']);
  // Only the schedule starts it, so the dev tip it starts at is the commit it tests and promotes: 10:07 and 14:07 KST, so
  // the first run is proven inside the production host's 00:00-05:59 KST window even when GitHub starts it at the worst
  // delay measured and every job runs to its timeout. The second is the backup when the first is dropped, and proves a
  // newer tip the same day when dev moved.
  assert.deepEqual(nightly.on, {schedule:[{cron:'7 1 * * *'}, {cron:'7 5 * * *'}]});
  // A listed job with a slash in its name is one of a called suite, so a run that called no suite has none.
  assert.deepEqual(Object.values(nightly.jobs).filter(job => job.name.includes('/')), []);
  for (const suite of suites) {
    assert.equal(callers[suite].length, 1, `${suite}: one calling job`);
    const [[, job]] = callers[suite];
    assert.equal(job.with, undefined, `${suite}: no inputs`);
    assert.equal(job.needs, 'candidate');
    assert.equal(read(suite).on.workflow_call, null, `${suite}: callable without inputs`);
    assert.equal(read(suite).on.schedule, undefined, `${suite}: only the nightly run schedules it`);
    // A called suite should build the caller's commit. Every step is read here, so no job may hide steps in a nested
    // workflow or a local action. Pinned: each remote action is one the suites run today, by name, at a full commit, so
    // a new action is reviewed here while a version bump of one of them is not; each shell, step or default, is bash; no job runs in a container image, and no
    // service mounts anything or takes an option other than a health check, so no job or service image reaches the
    // tree; no checkout names another ref or repository; no artifact comes from another repository, nor from another
    // run except the database timings, whose download is fixed as it is today; no run step names git or gh. Not
    // pinned: a command reached through env or quoting indirection or a script the step runs, an image a run step
    // starts with the tree mounted, or a download such as curl unpacked over the tree.
    const workflow = read(suite);
    assert.ok([undefined, 'bash'].includes(workflow.defaults?.run?.shell), `${suite}: default shell`);
    for (const [id, called] of Object.entries(workflow.jobs)) {
      assert.ok([undefined, 'bash'].includes(called.defaults?.run?.shell), `${suite} ${id}: default shell`);
      assert.equal(called.container, undefined, `${suite} ${id}: job container`);
      for (const [name, service] of Object.entries(called.services ?? {})) {
        assert.equal(service.volumes, undefined, `${suite} ${id}: service ${name} volumes`);
        assert.match(service.options ?? '', /^(--health-[a-z-]+ ("[^"]*"|[^\s"-][^\s"]*)( |$))*$/, `${suite} ${id}: service ${name} options`);
      }
      for (const step of called.steps ?? assert.fail(`${suite} ${id}: nested workflow`)) {
        assert.equal(step.uses?.startsWith('./') ?? false, false, `${suite} ${id}: local action`);
        if (step.uses) {
          const [action, ref] = step.uses.split('@');
          assert.ok(suiteActions.includes(action) && /^[0-9a-f]{40}$/.test(ref ?? ''), `${suite} ${id}: action ${step.uses}`);
        }
        assert.ok([undefined, 'bash'].includes(step.shell), `${suite} ${id}: shell ${step.shell}`);
        assert.doesNotMatch(step.run ?? '', /\b(git|gh)\b/, `${suite} ${id}: a step runs git or gh`);
        if (step.uses?.startsWith('actions/download-artifact@')) {
          assert.equal(Object.hasOwn(step.with ?? {}, 'repository'), false, `${suite} ${id}: artifact from another repository`);
          if (!(suite === 'db-tests.yml' && step.with?.name === 'db-test-timings'))
            assert.equal(Object.hasOwn(step.with ?? {}, 'run-id'), false, `${suite} ${id}: artifact from another run`);
          // The one exemption reads the run the trusted timings lookup names, into its own cache directory.
          else assert.deepEqual(step.with, {name:'db-test-timings', 'run-id':'${{ needs.db-test-timing-source.outputs.run-id }}',
            'github-token':'${{ github.token }}', path:'.cache/db-test-timings'}, `${suite} ${id}: timings download`);
        }
        if (!step.uses?.startsWith('actions/checkout@')) continue;
        assert.equal(Object.hasOwn(step.with ?? {}, 'ref'), false, `${suite} ${id}: checkout ref`);
        assert.equal(Object.hasOwn(step.with ?? {}, 'repository'), false, `${suite} ${id}: checkout repository`);
      }
    }
  }
  // Code scanning treats a checkout of a ref taken from inputs or the event payload as cache poisoning.
  for (const file of readdirSync(join(root, '.github/workflows')).filter(file => file.endsWith('.yml'))) {
    const workflow = read(file);
    if (!workflow.on || !Object.hasOwn(workflow.on, 'workflow_call')) continue;
    for (const [id, job] of Object.entries(workflow.jobs)) for (const step of job.steps ?? []) {
      if (step.uses?.startsWith('actions/checkout@')) assert.doesNotMatch(String(step.with?.ref ?? ''), /inputs\.|github\.event/, `${file} ${id}`);
    }
  }
  const {candidate} = nightly.jobs;
  const checkout = candidate.steps.find(step => step.uses?.startsWith('actions/checkout@'));
  assert.deepEqual(checkout.with, {'persist-credentials':false});
  assert.equal(Object.values(nightly.jobs).some(job => job.uses === './.github/workflows/promote.yml'), false,
    'promotion runs on its own after this run completes, so a failed publish never refuses the commit');
});

test('called suites queue apart from every direct run and from the caller', () => {
  assert.equal(nightly.concurrency['cancel-in-progress'], false);
  const groups = new Set([nightly.concurrency.group]);
  const format = (template, ...args) => template.replace(/\{(\d+)\}/g, (_, index) => args[index]);
  const group = (suite, github) => read(suite).concurrency.group.replace(/\$\{\{([\s\S]*?)\}\}/g, (_, value) =>
    runInNewContext(value, {github, format}));
  for (const suite of suites) {
    // A called workflow sees its caller's event and ref.
    const called = group(suite, {event_name:'schedule', ref:'refs/heads/dev'});
    assert.equal(called, `${suite.replace('.yml', '')}-nightly`);
    for (const [event_name, ref] of [['push', 'refs/heads/dev'], ['workflow_dispatch', 'refs/heads/dev'], ['pull_request', 'refs/pull/7/merge']])
      assert.notEqual(group(suite, {event_name, ref}), called, `${suite}: a ${event_name} cannot replace it`);
    groups.add(called);
    assert.equal(read(suite).concurrency['cancel-in-progress'], false);
  }
  assert.equal(groups.size, suites.length + 1, 'called groups never share the caller group');
});

test('nightly guards the repository and dev, and runs each suite only when the plan names it', () => {
  const {candidate, ...rest} = nightly.jobs;
  assert.deepEqual(nightly.permissions, {});
  // Planning only reads: a write scope here could change the evidence it judges.
  assert.deepEqual(candidate.permissions, {contents:'read', actions:'read'});
  assert.equal(candidate.if, "github.repository == 'oyatie/console-next' && github.ref == 'refs/heads/dev'");
  const {repository} = JSON.parse(readFileSync(join(root, '.github/release-admission-policy.json'), 'utf8'));
  assert.ok(candidate.if.includes(`'${repository}'`));
  assert.deepEqual(Object.keys(rest).sort(), suites.map(suite => callers[suite][0][0]).sort());
  // The github context holds the attempt as a string, which the expression compares as a number.
  const evaluate = (condition, outputs, run_attempt = '1') => runInNewContext(expression(condition),
    {github:{run_attempt}, needs:{candidate:{outputs}}, fromJSON:JSON.parse, contains:(list, item) => list.includes(item)});
  for (const suite of suites) {
    const [[, job]] = callers[suite];
    assert.equal(evaluate(job.if, {suites:JSON.stringify(suites)}), true);
    // Re-running failed jobs keeps the first plan; the re-run tests nothing, since the floor already refuses its commit.
    assert.equal(evaluate(job.if, {suites:JSON.stringify(suites)}, '2'), false, `${suite}: a re-run attempt runs no suite`);
    assert.equal(evaluate(job.if, {suites:JSON.stringify(suites.filter(other => other !== suite))}), false,
      `${suite}: a suite a dev push run proved at the commit is not run again`);
    assert.equal(evaluate(job.if, {suites:'[]'}), false, `${suite}: a refused or proven commit runs nothing`);
    assert.equal(evaluate(job.if, {suites:''}), false, `${suite}: a skipped plan has no outputs`);
  }
});

test('caller job names are fixed, unique and never prefix one another', () => {
  const names = Object.values(nightly.jobs).map(job => job.name);
  for (const name of names) {
    assert.doesNotMatch(name, /\$\{\{|\//);
    assert.equal(names.filter(other => other === name || other.startsWith(`${name} / `)).length, 1, name);
  }
});

const levels = {none:0, read:1, write:2};
function requested(file) {
  const permissions = {};
  for (const job of Object.values(read(file).jobs)) {
    const own = job.uses ? requested(job.uses.replace('./.github/workflows/', '')) : job.permissions ?? {};
    for (const [scope, level] of Object.entries(own)) if ((levels[level] ?? 0) > (levels[permissions[scope]] ?? 0)) permissions[scope] = level;
  }
  return permissions;
}

test('each caller job grants exactly what its called workflow requests, and passes no secrets', () => {
  for (const job of Object.values(nightly.jobs).filter(job => job.uses)) {
    assert.deepEqual(job.permissions, requested(job.uses.replace('./.github/workflows/', '')), job.name);
    assert.equal(job.secrets, undefined, `${job.name}: no secrets`);
  }
});

test('one caller run never uploads two artifacts under the same name', () => {
  const uploads = file => Object.values(read(file).jobs).flatMap(job => job.uses
    ? uploads(job.uses.replace('./.github/workflows/', ''))
    : job.steps.filter(step => step.uses?.startsWith('actions/upload-artifact@')).map(step => step.with.name));
  const names = uploads('nightly.yml');
  assert.ok(names.includes('route-load-runtime') && names.includes('e2e-live-runtime'));
  assert.deepEqual(names.filter((name, index) => names.indexOf(name) !== index), []);
});

test('the planning step names the suites it runs, or writes why the night ships nothing', async t => {
  const {candidate} = nightly.jobs;
  const step = candidate.steps.find(step => step.id === 'plan');
  // The clock and timer are parameters, so the wait is exercised without waiting.
  const run = new AsyncFunction('github', 'core', 'process', 'Date', 'setTimeout', step.with.script);
  const workspace = mkdtempSync(join(tmpdir(), 'nightly-plan-'));
  t.after(() => rmSync(workspace, {recursive:true, force:true}));
  mkdirSync(join(workspace, 'deploy/ci'), {recursive:true});
  writeFileSync(join(workspace, 'deploy/ci/promote.mjs'),
    'export const planNightly = async (github, repository, sha, run) => github.plan(repository, sha, run);');
  const sha = 'a'.repeat(40);
  const minute = 60 * 1000;
  // Each wait only advances a fake clock, and the clock refuses to pass the job's timeout: a loop that never meets its
  // deadline fails here at once. A test timeout cannot catch it, since the loop never yields and never lets the process end.
  const wait = advance => (resolve, delay) => {
    if (advance(delay) > candidate['timeout-minutes'] * minute) throw new Error('planning outlived the job timeout');
    resolve();
  };
  const pending = {suites:[], reason:'platform run 9 at x is in_progress', pending:true};
  const held = {suites:[], skip:'nightly run 5 proved this commit, and its promotion run 6 is in_progress', pending:true};
  for (const [plans, outputs, summary, waited] of [
    [[{suites:['e2e-live.yml', 'route-load.yml']}], '["e2e-live.yml","route-load.yml"]', `Nightly candidate ${sha}: runs e2e-live.yml, route-load.yml`, 0],
    // Promotion acts only on a run that called a suite, so a run that calls none never publishes on its own.
    [[{suites:[]}], '[]', `Nightly candidate ${sha}: runs no suite, and promotion acts only on a run that calls one`, 0],
    [[{suites:[], reason:'platform run 9 at x is failure'}], '[]', 'production not published: platform run 9 at x is failure', 0],
    [[{suites:['e2e-live.yml'], waiting:['db-tests.yml (dev push run 5)']}], '["e2e-live.yml"]',
      `Nightly candidate ${sha}: runs e2e-live.yml; db-tests.yml (dev push run 5) still running, and promotion requires it green`, 0],
    [[{suites:[], waiting:['db-tests.yml (dev push run 5)']}], '[]',
      `Nightly candidate ${sha}: runs no suite, and promotion acts only on a run that calls one`, 0],
    // A skip names why, and is no refusal.
    [[{suites:[], skip:'nightly run 5 is in_progress'}], '[]',
      `Nightly candidate ${sha}: skipped, calling no suite, because nightly run 5 is in_progress; promotion does not act on this run`, 0],
    [[pending, {suites:[], skip:`${sha} is the commit production publishes, from promotion run 6`}], '[]',
      `Nightly candidate ${sha}: skipped, calling no suite, because ${sha} is the commit production publishes, from promotion run 6; promotion does not act on this run`, 2],
    // A run waits, calling no suite, for an earlier run's promotion; the plan made once it ends is the run's plan.
    [[held, held, {suites:[], skip:`${sha} is the commit production publishes, from promotion run 6`}], '[]',
      `Nightly candidate ${sha}: skipped, calling no suite, because ${sha} is the commit production publishes, from promotion run 6; promotion does not act on this run`, 4],
    [[held, {suites:['route-load.yml']}], '["route-load.yml"]', `Nightly candidate ${sha}: runs route-load.yml`, 2],
    // At the end of the wait it still calls no suite, and says it waited.
    [Array(60).fill(held), '[]',
      `Nightly candidate ${sha}: skipped, calling no suite, because nightly run 5 proved this commit, and its promotion run 6 is in_progress after waiting 100 minutes; the next run plans again; promotion does not act on this run`, 100],
    // An unfinished platform run is waited for, reading only, and the plan made once it finishes is the night's plan.
    [[pending, pending, {suites:['route-load.yml']}], '["route-load.yml"]', `Nightly candidate ${sha}: runs route-load.yml`, 4],
    [[pending, {suites:[], reason:'platform run 9 at x is failure'}], '[]', 'production not published: platform run 9 at x is failure', 2],
    // The wait is bounded; the run then says so, and the next run plans again.
    [Array(60).fill(pending), '[]', 'production not published: platform run 9 at x is in_progress after waiting 100 minutes; the next run plans again', 100],
    // A poll that fails waits on, so one failed read does not cost the run its suites.
    [[pending, new Error('actions unavailable'), {suites:['route-load.yml']}], '["route-load.yml"]', `Nightly candidate ${sha}: runs route-load.yml`, 4],
    // When the last poll failed, the night names the reason the last plan read and the failure that followed it.
    [[pending, ...Array(60).fill(new Error('actions unavailable'))], '[]',
      'production not published: platform run 9 at x is in_progress when last planned; the plans after it failed until the 100-minute wait ended (actions unavailable); the next run plans again', 100],
    [[pending, new Error('actions unavailable'), ...Array(48).fill(pending), new Error('runner lost its network')], '[]',
      'production not published: platform run 9 at x is in_progress when last planned; the plans after it failed until the 100-minute wait ended (runner lost its network); the next run plans again', 100],
    [[new Error('actions unavailable'), ...Array(60).fill(pending)], '[]',
      'production not published: platform run 9 at x is in_progress after waiting 100 minutes; the next run plans again', 100],
    // The first plan waits on the same way.
    [[new Error('actions unavailable'), {suites:['route-load.yml']}], '["route-load.yml"]', `Nightly candidate ${sha}: runs route-load.yml`, 2],
    [[new Error('actions unavailable'), new Error('actions unavailable'), pending, {suites:[], reason:'platform run 9 at x is failure'}], '[]',
      'production not published: platform run 9 at x is failure', 6],
  ]) {
    const values = {}, notices = [], warnings = [], summaries = [];
    const core = {setOutput:(key, value) => { values[key] = value; }, notice:message => notices.push(message), warning:message => warnings.push(message),
      summary:{addRaw:text => ({write:async () => { summaries.push(text); }})}};
    let now = 0, calls = 0;
    await run({plan:async (repository, head, own) => {
      assert.deepEqual([repository, head, own], ['example/console', sha, {id:7, attempt:1}]);
      const plan = plans[calls++];
      if (plan instanceof Error) throw plan;
      return plan;
    }}, core, {env:{GITHUB_WORKSPACE:workspace, GITHUB_REPOSITORY:'example/console', GITHUB_SHA:sha, GITHUB_RUN_ID:'7', GITHUB_RUN_ATTEMPT:'1'}},
    {now:() => now}, wait(delay => now += delay));
    assert.deepEqual(values, {suites:outputs});
    assert.deepEqual(summaries, [summary]);
    assert.deepEqual(notices, summary.startsWith('production not published') ? [summary] : []);
    assert.equal(now, waited * minute, summary);
    assert.equal(warnings.length, plans.slice(0, calls).filter(plan => plan instanceof Error).length);
  }
  // Planning that never succeeds within the wait fails the job with its last error, so a lasting fault stays loud.
  const errors = Array.from({length:60}, (_, n) => new Error(`actions unavailable ${n}`));
  let now = 0, calls = 0;
  const warnings = [];
  await assert.rejects(run({plan:async () => { throw errors[calls++]; }}, {warning:message => warnings.push(message)},
    {env:{GITHUB_WORKSPACE:workspace, GITHUB_RUN_ID:'7', GITHUB_RUN_ATTEMPT:'1'}},
    {now:() => now}, wait(delay => now += delay)), actual => actual === errors[calls - 1]);
  assert.equal(now, 100 * minute);
  assert.equal(warnings.length, calls - 1);
  // The last plan starts before the deadline plus one 2-minute wait; 15 minutes cover setup and that plan, so the step's own
  // error, not the job timeout, ends planning that never succeeds.
  assert.ok(candidate['timeout-minutes'] >= 100 + 2 + 15, 'the job outlasts the wait and the plan after it');
});

// Planning and promotion read the head's platform proof and the same suite gate.
const repository = 'example/console';
const sha = 'a'.repeat(40);
const other = 'e'.repeat(40);
// Planning runs at 21:00 KST; this host night began at 06:00 KST (21:00 UTC the day before).
const now = Date.parse('2026-12-02T12:00:00Z');
const tonight = '2026-12-01T21:00:00Z';
// By default the scheduled run 103 ended green after calling the suites the database push run does not prove, and the
// promotion after it, run 104, refused two nights ago: production does not publish the commit.
function night({suiteRuns = suiteRunsFixture(sha, repository, 100), promotion = {at:'2026-11-30T14:00:00Z'}} = {}) {
  const platform = {id:42, path:'.github/workflows/platform.yml', event:'push', head_branch:'dev', head_repository:{full_name:repository},
    head_sha:sha, status:'completed', conclusion:'success', run_attempt:1};
  const platformJobs = platformJobNames.map((name, job) => ({id:4200 + job, name, run_id:42, head_sha:sha, status:'completed', conclusion:'success'}));
  const nightlyRun = {id:77, path:'.github/workflows/nightly.yml', event:'schedule', head_branch:'dev', head_repository:{full_name:repository},
    head_sha:sha, status:'completed', conclusion:'success', run_attempt:1};
  // The nightly run promotion follows called a suite: its jobs under a calling job are named `<calling job> / <job>`.
  const nightlyJobs = [{name:nightly.jobs.candidate.name}, {name:`${callerName('route-load.yml')} / Route load performance budgets`}]
    .map(job => ({...job, run_id:77, head_sha:sha, run_attempt:1, status:'completed', conclusion:'success'}));
  // Every dev commit also carries the green merge group platform run that admitted it.
  const merged = {...platform, id:41, event:'merge_group', head_branch:`gh-readonly-queue/dev/pr-7-${'b'.repeat(40)}`};
  // Workflow listings, platform and release gates included, apply the event and branch filters as the server does.
  const platformRuns = suiteRuns.runs['platform.yml'] = [platform, merged];
  if (promotion) suiteRuns.addPromotion(suiteRuns.caller.id, promotion);
  const github = {
    rest:{actions:{
      // Run 77 is the nightly run, even when a test changes the ID the API reports for it.
      getWorkflowRun:async ({run_id}) => ({data:run_id === 77 ? nightlyRun : platformRuns.find(run => run.id === run_id)}),
    }},
    paginate:async (route, params) => params.run_id === platform.id ? platformJobs : params.run_id === nightlyRun.id ? nightlyJobs
      : params.run_id === merged.id ? [platformJobs[0]] : suiteRuns.github.paginate(route, params),
  };
  const gateRun = (workflow, change = {}) => (suiteRuns.runs[workflow] ??= []).unshift({...platform, id:50 + suiteRuns.runs[workflow].length,
    path:`.github/workflows/${workflow}`, ...change});
  return {github, platform, platformRuns, platformJobs, nightlyRun, nightlyJobs, suiteRuns, gateRun};
}
const plan = (fixture, own = {id:9999, attempt:1}) => planNightly(fixture.github, repository, sha, own, root, now);
// A commit proven afresh: every suite but the database one, which its green dev push run proves.
const fresh = {suites:['e2e-live.yml', 'route-load.yml']};
const promotionListing = fixture => fixture.suiteRuns.requests.filter(({params}) => params.workflow_id === 'promote.yml').at(-1).params;

test('a fresh commit runs the suites without green evidence; the database push run stands in for its suite', async () => {
  const fixture = night();
  fixture.suiteRuns.runs['nightly.yml'] = [];
  assert.deepEqual(await plan(fixture), fresh);
  // Platform runs are listed from every event and branch; release gate runs from dev pushes.
  const listings = fixture.suiteRuns.requests.filter(({route}) => route.endsWith('/workflows/{workflow_id}/runs')).map(({params}) => params);
  assert.deepEqual(listings.find(params => params.workflow_id === 'platform.yml'),
    {owner:'example', repo:'console', per_page:100, workflow_id:'platform.yml', head_sha:sha});
  assert.deepEqual(listings.find(params => params.workflow_id === 'ci.yml'),
    {owner:'example', repo:'console', per_page:100, workflow_id:'ci.yml', head_sha:sha, branch:'dev', event:'push'});
  fixture.suiteRuns.runs['db-tests.yml'] = [];
  assert.deepEqual(await plan(fixture), {suites});
});

// A run proves its commit afresh unless the commit is the one production publishes, production was published this host
// night, or another run at the commit is in flight. An earlier green nightly run stands in for no suite, so a commit proven
// but not published, here because its promotion refused, is proven again by the next run.
test('a commit not in production, with no publish this host night and no run in flight, is proven afresh', async () => {
  // Production last published another commit just before this host night began, and nothing runs at this one.
  const fixture = night({promotion:null});
  fixture.suiteRuns.runs['nightly.yml'] = [];
  fixture.suiteRuns.addPromotion(90, {published:other, at:'2026-12-01T20:59:59Z'});
  assert.deepEqual(await plan(fixture), fresh);
  // Run 103 proved this commit and its promotion refused: the commit is proven again, the database suite left to its push run.
  assert.deepEqual(await plan(night()), fresh);
  const all = night();
  all.suiteRuns.runs['db-tests.yml'] = [];
  assert.deepEqual(await plan(all), {suites});
});

test('a run at the commit production publishes calls no suite', async () => {
  const fixture = night({promotion:{published:sha, at:'2026-11-29T14:00:00Z'}});
  // The listing reaches back to run 103, the newest green run at the commit, before which no promotion published it.
  fixture.suiteRuns.caller.created_at = '2026-11-29T03:00:00Z';
  const skip = {suites:[], skip:`${sha} is the commit production publishes, from promotion run 104`};
  assert.deepEqual(await plan(fixture), skip);
  assert.equal(promotionListing(fixture).created, '>=2026-11-29T03:00:00Z');
  assert.deepEqual([promotionListing(fixture).event, promotionListing(fixture).workflow_id], ['workflow_run', 'promote.yml']);
  // Only the last publish names the commit production publishes.
  fixture.suiteRuns.addPromotion(90, {published:other, at:'2026-11-30T14:00:00Z'});
  assert.deepEqual(await plan(fixture), fresh);
  fixture.suiteRuns.addPromotion(91, {published:sha, at:'2026-11-30T15:00:00Z'});
  assert.deepEqual(await plan(fixture), {suites:[], skip:`${sha} is the commit production publishes, from promotion run ${fixture.suiteRuns.runs['promote.yml'][0].id}`});
});

test('a run after production was published this host night calls no suite', async () => {
  const fixture = night({promotion:null});
  fixture.suiteRuns.runs['nightly.yml'] = [];
  const earlier = fixture.suiteRuns.addPromotion(90, {published:other, at:tonight});
  const skip = {suites:[], skip:`promotion run ${earlier.id} published production this host night, and production moves at most once a night`};
  assert.deepEqual(await plan(fixture), skip);
  // With no run proving the commit, the listing reaches back to the host night before this one.
  assert.equal(promotionListing(fixture).created, '>=2026-11-30T21:00:00Z');
  // A publish whose time is unknown counts as this host night's.
  fixture.suiteRuns.jobs.get(earlier.id)[1].steps.at(-1).completed_at = undefined;
  assert.deepEqual(await plan(fixture), skip);
  // A promotion that refused, ending green too, published nothing.
  fixture.suiteRuns.jobs.get(earlier.id)[1].steps.at(-1).conclusion = 'skipped';
  assert.deepEqual(await plan(fixture), fresh);
  // A promotion woken by a platform run promotes preview alone, and is not read.
  const preview = fixture.suiteRuns.addPromotion(91, {name:'Platform validation and images', published:other, at:tonight});
  assert.deepEqual(await plan(fixture), fresh);
  assert.equal(fixture.suiteRuns.requests.some(({params}) => params.run_id === preview.id), false);
  // Nor is one that ended skipped, having run no job.
  const skipped = Object.assign(fixture.suiteRuns.addPromotion(92, {published:other, at:tonight}), {conclusion:'skipped'});
  assert.deepEqual(await plan(fixture), fresh);
  assert.equal(fixture.suiteRuns.requests.some(({params}) => params.run_id === skipped.id), false);
});

test('a run at a commit another scheduled run is still running calls no suite, unless that run already has a red job', async () => {
  const fixture = night();
  const {caller} = fixture.suiteRuns;
  Object.assign(caller, {status:'in_progress', conclusion:null});
  const [build, budgets] = fixture.suiteRuns.callerJobs(caller, 'route-load.yml');
  Object.assign(budgets, {status:'in_progress', conclusion:null});
  assert.deepEqual(await plan(fixture), {suites:[], skip:'nightly run 103 is in_progress'});
  // A job of it that already ended other than green refuses the commit through the gate; the skip never hides it.
  for (const conclusion of ['failure', 'cancelled', 'timed_out']) {
    build.conclusion = conclusion;
    assert.deepEqual(await plan(fixture),
      {suites:[], reason:`nightly.yml (run 103: job ${callerName('route-load.yml')} / Build route performance application: ${conclusion})`});
  }
  build.conclusion = 'success';
  // Only a scheduled run on dev covers it; any other unfinished run at the commit refuses it, as it always has.
  caller.event = 'workflow_dispatch';
  assert.deepEqual(await plan(fixture),
    {suites:[], reason:`nightly.yml (run 103: job ${callerName('route-load.yml')} / Route load performance budgets: in_progress)`});
});

// Once a run at the commit ends green, the promotion after it may still publish the commit. A suite called again meanwhile
// could only refuse what that run proved, and while it runs, publishing refuses; so a run waits, calling no suite.
test('a run waits, calling no suite, while the promotion after a green run at its commit can still publish it', async () => {
  const waits = detail => ({suites:[], pending:true, skip:`nightly run 103 proved this commit, and its promotion ${detail}`});
  for (const [promotion, expected] of [
    [{status:'in_progress'}, waits('run 104 is in_progress')],
    [{status:'queued'}, waits('run 104 is queued')],
    [null, waits('has not started')],
    // Once it has concluded, a publish skips the commit, and a refusal leaves it to be proven afresh.
    [{published:sha, at:tonight}, {suites:[], skip:`${sha} is the commit production publishes, from promotion run 104`}],
    [{at:tonight}, fresh],
  ]) assert.deepEqual(await plan(night({promotion})), expected, JSON.stringify(promotion));
  // A promotion not started 12 hours after its run ended never will.
  for (const [ended, expected] of [['2026-12-02T00:00:01Z', waits('has not started')], ['2026-12-02T00:00:00Z', fresh]]) {
    const fixture = night({promotion:null});
    fixture.suiteRuns.caller.updated_at = ended;
    assert.deepEqual(await plan(fixture), expected, ended);
  }
  // A run that ended other than green wakes no promotion that publishes, and one that called no suite proves nothing.
  const cancelled = night({promotion:null});
  cancelled.suiteRuns.caller.conclusion = 'cancelled';
  assert.deepEqual(await plan(cancelled), fresh);
  const quiet = night({promotion:null});
  quiet.suiteRuns.runs['nightly.yml'] = [];
  quiet.suiteRuns.addCaller({skip:suites});
  assert.deepEqual(await plan(quiet), fresh);
  // The newest green run is the one whose promotion counts.
  const newer = night();
  const run = newer.suiteRuns.addCaller({skip:['db-tests.yml']});
  assert.deepEqual(await plan(newer), {suites:[], pending:true, skip:`nightly run ${run.id} proved this commit, and its promotion has not started`});
  newer.suiteRuns.runs['nightly.yml'].reverse();
  assert.deepEqual(await plan(newer), {suites:[], pending:true, skip:`nightly run ${run.id} proved this commit, and its promotion has not started`});
});

// A plan that failed, timed out or was cancelled called no suite: running planning again is no suite re-run.
test('a run that failed while planning, before calling any suite, neither proves the commit nor refuses it', async () => {
  for (const conclusion of ['failure', 'cancelled', 'timed_out']) {
    const fixture = night();
    fixture.suiteRuns.runs['nightly.yml'] = [];
    const failed = fixture.suiteRuns.addCaller({skip:suites});
    failed.conclusion = conclusion === 'timed_out' ? 'failure' : conclusion;
    fixture.suiteRuns.jobs.get(failed.id)[0].conclusion = conclusion;
    assert.deepEqual(await plan(fixture), fresh, conclusion);
  }
});

test('a red suite run at a commit an earlier run proved is refused by the gate before any wait', async () => {
  // Without one, the run waits for the promotion after run 103.
  assert.deepEqual(await plan(night({promotion:{status:'in_progress'}})),
    {suites:[], pending:true, skip:'nightly run 103 proved this commit, and its promotion run 104 is in_progress'});
  for (const change of [
    fixture => { fixture.suiteRuns.liveBrowser.conclusion = 'failure'; return 'e2e-live.yml (failure)'; },
    fixture => {
      const red = Object.assign(fixture.suiteRuns.addCaller(), {conclusion:'failure'});
      fixture.suiteRuns.callerJobs(red, 'route-load.yml')[1].conclusion = 'failure';
      return `nightly.yml (run ${red.id}: job ${callerName('route-load.yml')} / Route load performance budgets: failure)`;
    },
  ]) {
    const fixture = night({promotion:{status:'in_progress'}});
    const reason = change(fixture);
    assert.deepEqual(await plan(fixture), {suites:[], reason});
  }
});

// A red or re-run cause refuses the commit until dev moves: the next run reaches the same answer.
for (const [reason, change, expected] of [
  ['its platform run failed', fixture => { fixture.platform.conclusion = 'failure'; }, 'platform run 42 at ' + sha + ' is failure'],
  // A person re-running a red platform run, recovery rehearsal included, must not choose which commit production gets.
  ['its platform run was re-run to green', fixture => { fixture.platform.run_attempt = 2; }, `platform run 42 at ${sha} is a re-run`],
  ['its platform run is being re-run', fixture => Object.assign(fixture.platform, {run_attempt:2, status:'in_progress', conclusion:null}),
    `platform run 42 at ${sha} is a re-run`],
  ['it has no platform push run', fixture => { fixture.platform.head_sha = 'b'.repeat(40); }, `${sha} has no dev push platform run`],
  ['its platform run lacks the recovery rehearsal', fixture => {
    fixture.platformJobs.splice(fixture.platformJobs.findIndex(job => job.name === 'Platform recovery · ubuntu-24.04-arm · repetition 2'), 1);
  }, /^PROMOTE_NOT_GREEN: require every Platform recovery/],
  // As for the suites, a red platform run from any event refuses the commit, beside a newer green push too.
  ...[['an older push', {event:'push', id:40}], ['the weekly schedule', {event:'schedule', id:43}],
    ['a dispatch on another branch', {event:'workflow_dispatch', head_branch:'feature', id:44}],
    ['a merge group', {event:'merge_group', head_branch:'gh-readonly-queue/dev/pr-8-c', id:45}],
    ['a pull request', {event:'pull_request', head_branch:'feature', id:46}]].map(([source, change]) => [`a red platform run from ${source}`,
    fixture => fixture.platformRuns.push({...fixture.platform, ...change, conclusion:'failure'}),
    `platform run ${change.id} at ${sha} is failure`]),
  ['a dispatched platform run was re-run', fixture => fixture.platformRuns.push({...fixture.platform, id:44, event:'workflow_dispatch', run_attempt:2}),
    `platform run 44 at ${sha} is a re-run`],
  // Production reads the release gates only from first attempts, so a flaky gate re-run to green refuses the commit.
  ...['ci.yml', 'api-compat.yml'].map(workflow => [`its ${workflow} push run was re-run to green`,
    fixture => fixture.gateRun(workflow, {run_attempt:2}), `${workflow} run 50 at ${sha} is a re-run`]),
  // Only a known first attempt counts.
  ...[0, undefined].map(attempt => [`its ci.yml push run reports attempt ${attempt}`,
    fixture => fixture.gateRun('ci.yml', {run_attempt:attempt}), `ci.yml run 50 at ${sha} is a re-run`]),
  ['an earlier night refused it', fixture => {
    fixture.suiteRuns.callerJobs(fixture.suiteRuns.caller, 'route-load.yml')[1].conclusion = 'failure';
  }, `nightly.yml (run 103: job ${callerName('route-load.yml')} / Route load performance budgets: failure)`],
  ['a dispatched suite run at it failed', fixture => { fixture.suiteRuns.liveBrowser.conclusion = 'failure'; }, 'e2e-live.yml (failure)'],
]) test(`a night ships nothing when ${reason}, and says why`, async () => {
  const fixture = night();
  change(fixture);
  const result = await plan(fixture);
  assert.deepEqual(result.suites, []);
  assert.equal(result.pending, undefined, 'not a cause the wait can clear');
  if (expected instanceof RegExp) assert.match(result.reason, expected);
  else assert.equal(result.reason, expected);
  assert.deepEqual(await plan(fixture), result);
});

test('evidence that does not refuse: a fork run, a run cancelled before its jobs, and gate runs off dev pushes', async () => {
  const fixture = night();
  fixture.platformRuns.push({...fixture.platform, id:47, head_repository:{full_name:'other/console'}, conclusion:'failure'});
  fixture.platformRuns.push({...fixture.platform, id:48, event:'workflow_dispatch', conclusion:'cancelled'});
  fixture.gateRun('ci.yml', {event:'pull_request', head_branch:'feature', run_attempt:2});
  fixture.gateRun('ci.yml', {event:'merge_group', head_branch:'gh-readonly-queue/dev/pr-7-b', run_attempt:2});
  fixture.gateRun('ci.yml');
  // A re-run of another workflow file, should a listing return one, is not the gate's run.
  fixture.gateRun('api-compat.yml', {path:'.github/workflows/old-api-compat.yml', run_attempt:2});
  const {paginate} = fixture.github;
  fixture.github.paginate = async (route, params) => params.run_id === 48 ? [] : paginate(route, params);
  assert.deepEqual(await plan(fixture), fresh);
});

test('a newer green platform run that is not a dev push neither refuses nor stands in as the proof', async () => {
  for (const change of [{event:'workflow_dispatch'}, {head_branch:'feature'}]) {
    const fixture = night();
    fixture.platformRuns.unshift({...fixture.platform, id:49, ...change});
    assert.deepEqual(await plan(fixture), fresh, JSON.stringify(change));
  }
});

// An unfinished cause is asked again: the planning step waits for it, and the next run plans once it has finished.
for (const [reason, change, finish] of [
  ['its platform push run is unfinished', fixture => Object.assign(fixture.platform, {status:'in_progress', conclusion:null}),
    fixture => Object.assign(fixture.platform, {status:'completed', conclusion:'success'})],
  ['a dispatched platform run is queued', fixture => fixture.platformRuns.push({...fixture.platform, id:44, event:'workflow_dispatch', status:'queued', conclusion:null}),
    fixture => fixture.platformRuns.pop()],
]) test(`a night waits when ${reason}`, async () => {
  const fixture = night();
  change(fixture);
  const run = fixture.platformRuns.find(run => run.status !== 'completed');
  assert.deepEqual(await plan(fixture), {suites:[], reason:`platform run ${run.id} at ${sha} is ${run.status}`, pending:true});
  finish(fixture);
  assert.deepEqual(await plan(fixture), fresh);
});

test('a database push run in progress is left to finish; the night runs the other suites', async () => {
  const fixture = night();
  fixture.suiteRuns.runs['nightly.yml'] = [];
  Object.assign(fixture.suiteRuns.database, {status:'in_progress', conclusion:null});
  assert.deepEqual(await plan(fixture), {suites:['e2e-live.yml', 'route-load.yml'], waiting:['db-tests.yml (dev push run 100)']});
  // A queued push run can still be replaced by a newer push, and an unfinished dispatch never stands in: run the suite.
  fixture.suiteRuns.database.status = 'queued';
  assert.deepEqual(await plan(fixture), {suites});
  Object.assign(fixture.suiteRuns.database, {status:'in_progress', event:'workflow_dispatch'});
  assert.deepEqual(await plan(fixture), {suites});
});

test('a re-run nightly run tests nothing', async () => {
  const fixture = night();
  fixture.suiteRuns.runs['nightly.yml'] = [];
  assert.deepEqual(await plan(fixture, {id:9999, attempt:2}), {suites:[], reason:'nightly run 9999 is a re-run'});
  // Only a known first attempt plans; an unset attempt reaches the script as NaN.
  for (const attempt of [0, NaN]) assert.deepEqual(await plan(fixture, {id:9999, attempt}), {suites:[], reason:'nightly run 9999 is a re-run'});
});

test('the planning run does not refuse its own commit while it runs', async () => {
  const fixture = night();
  fixture.suiteRuns.runs['nightly.yml'] = [];
  const own = fixture.suiteRuns.addCaller();
  Object.assign(own, {status:'in_progress', conclusion:null});
  for (const job of fixture.suiteRuns.jobs.get(own.id)) Object.assign(job, {status:'queued', conclusion:null});
  assert.deepEqual(await plan(fixture, {id:own.id, attempt:1}), {suites:['e2e-live.yml', 'route-load.yml']});
});

test('planning propagates API errors unchanged', async () => {
  const fixture = night();
  const error = Object.assign(new Error('actions unavailable'), {status:502});
  fixture.github.paginate = async () => { throw error; };
  await assert.rejects(plan(fixture), actual => actual === error);
});

test('production promotion follows only a green first-attempt scheduled nightly run, at its own commit', async () => {
  const fixture = night();
  const {proof, reason} = await nightlyProof(fixture.github, repository, 77, root);
  assert.equal(reason, undefined);
  assert.deepEqual([proof.sha, proof.run.id], [sha, 42]);
  for (const [change, expected] of [
    [{path:'.github/workflows/platform.yml'}, 'run 77 is not a nightly production run'],
    [{path:'.github/workflows/pre-nightly.yml'}, 'run 77 is not a nightly production run'],
    [{event:'workflow_dispatch'}, 'run 77 is not a nightly production run'],
    [{head_branch:'feature'}, 'run 77 is not a nightly production run'],
    [{head_branch:'dev-hotfix'}, 'run 77 is not a nightly production run'],
    [{head_repository:{full_name:'other/console'}}, 'run 77 is not a nightly production run'],
    [{id:78}, 'run 77 is not a nightly production run'],
    [{run_attempt:2}, 'nightly run 77 is a re-run'],
    [{run_attempt:0}, 'nightly run 77 is a re-run'],
    [{run_attempt:undefined}, 'nightly run 77 is a re-run'],
    [{conclusion:'failure'}, 'nightly run 77 is not green'],
    [{conclusion:'cancelled'}, 'nightly run 77 is not green'],
    [{status:'in_progress', conclusion:null}, 'nightly run 77 is not green'],
  ]) {
    const changed = night();
    Object.assign(changed.nightlyRun, change);
    assert.deepEqual(await nightlyProof(changed.github, repository, 77, root), {reason:expected}, JSON.stringify(change));
  }
  const red = night();
  red.platform.conclusion = 'failure';
  assert.deepEqual(await nightlyProof(red.github, repository, 77, root), {reason:`platform run 42 at ${sha} is failure`});
  const rerun = night();
  rerun.platform.run_attempt = 2;
  assert.deepEqual(await nightlyProof(rerun.github, repository, 77, root), {reason:`platform run 42 at ${sha} is a re-run`});
  const gate = night();
  gate.gateRun('ci.yml', {run_attempt:2});
  assert.deepEqual(await nightlyProof(gate.github, repository, 77, root), {reason:`ci.yml run 50 at ${sha} is a re-run`});
  const schedule = night();
  schedule.platformRuns.push({...schedule.platform, id:43, event:'schedule', conclusion:'failure'});
  assert.deepEqual(await nightlyProof(schedule.github, repository, 77, root), {reason:`platform run 43 at ${sha} is failure`});
  // A run that called no suite, a skip or a refused plan, proves nothing new: it never publishes, so a skip is no fresh green.
  const quiet = night();
  quiet.nightlyJobs.splice(1, 1, ...suites.map(suite => ({...quiet.nightlyJobs[0], name:callerName(suite), conclusion:'skipped'})));
  assert.deepEqual(await nightlyProof(quiet.github, repository, 77, root), {reason:'nightly run 77 called no suite'});
});
