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

test('the nightly run tests its own commit: the suites take no commit input and check out no other ref', () => {
  assert.deepEqual(gatesPolicy.suiteCallers, ['nightly.yml']);
  // Only the schedule starts it, so the dev tip it starts at is the commit it tests and promotes.
  assert.deepEqual(Object.keys(nightly.on), ['schedule']);
  for (const suite of suites) {
    assert.equal(callers[suite].length, 1, `${suite}: one calling job`);
    const [[, job]] = callers[suite];
    assert.equal(job.with, undefined, `${suite}: no inputs`);
    assert.equal(job.needs, 'candidate');
    assert.equal(read(suite).on.workflow_call, null, `${suite}: callable without inputs`);
    assert.equal(read(suite).on.schedule, undefined, `${suite}: only the nightly run schedules it`);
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
      `${suite}: a suite already green at the commit is not run again`);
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

test('each caller job grants what its called workflow requests', () => {
  for (const job of Object.values(nightly.jobs).filter(job => job.uses)) {
    for (const [scope, level] of Object.entries(requested(job.uses.replace('./.github/workflows/', ''))))
      assert.ok(levels[job.permissions[scope]] >= levels[level], `${job.name}: ${scope} ${level}`);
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
  const step = nightly.jobs.candidate.steps.find(step => step.id === 'plan');
  const run = new AsyncFunction('github', 'core', 'process', step.with.script);
  const workspace = mkdtempSync(join(tmpdir(), 'nightly-plan-'));
  t.after(() => rmSync(workspace, {recursive:true, force:true}));
  mkdirSync(join(workspace, 'deploy/ci'), {recursive:true});
  writeFileSync(join(workspace, 'deploy/ci/promote.mjs'),
    'export const planNightly = async (github, repository, sha, run) => github.plan(repository, sha, run);');
  const sha = 'a'.repeat(40);
  for (const [plan, outputs, summary] of [
    [{suites:['e2e-live.yml', 'route-load.yml']}, '["e2e-live.yml","route-load.yml"]', `Nightly candidate ${sha}: runs e2e-live.yml, route-load.yml`],
    [{suites:[]}, '[]', `Nightly candidate ${sha}: every suite is already green; promotion publishes it`],
    [{suites:[], reason:'platform run 9 at x is failure'}, '[]', 'production not published: platform run 9 at x is failure'],
  ]) {
    const values = {}, notices = [], summaries = [];
    const core = {setOutput:(key, value) => { values[key] = value; }, notice:message => notices.push(message),
      summary:{addRaw:text => ({write:async () => { summaries.push(text); }})}};
    await run({plan:(repository, head, own) => {
      assert.deepEqual([repository, head, own], ['example/console', sha, {id:7, attempt:1}]);
      return plan;
    }}, core, {env:{GITHUB_WORKSPACE:workspace, GITHUB_REPOSITORY:'example/console', GITHUB_SHA:sha, GITHUB_RUN_ID:'7', GITHUB_RUN_ATTEMPT:'1'}});
    assert.deepEqual(values, {suites:outputs});
    assert.deepEqual(summaries, [summary]);
    assert.deepEqual(notices, plan.reason ? [summary] : []);
  }
});

// Planning and promotion read the head's platform proof and the same suite gate.
const repository = 'example/console';
const sha = 'a'.repeat(40);
function night({suiteRuns = suiteRunsFixture(sha, repository, 100)} = {}) {
  const platform = {id:42, path:'.github/workflows/platform.yml', event:'push', head_branch:'dev', head_repository:{full_name:repository},
    head_sha:sha, status:'completed', conclusion:'success', run_attempt:1};
  const platformJobs = platformJobNames.map((name, job) => ({id:4200 + job, name, run_id:42, head_sha:sha, status:'completed', conclusion:'success'}));
  const nightlyRun = {id:77, path:'.github/workflows/nightly.yml', event:'schedule', head_branch:'dev', head_repository:{full_name:repository},
    head_sha:sha, status:'completed', conclusion:'success', run_attempt:1};
  const listings = [], platformRuns = [platform];
  const github = {
    rest:{actions:{
      listWorkflowRuns:async params => {
        listings.push(params);
        return {data:{workflow_runs:platformRuns}};
      },
      // Run 77 is the nightly run, even when a test changes the ID the API reports for it.
      getWorkflowRun:async ({run_id}) => ({data:run_id === 77 ? nightlyRun : platformRuns.find(run => run.id === run_id)}),
    }},
    paginate:async (route, params) => params.run_id === platform.id ? platformJobs : suiteRuns.github.paginate(route, params),
  };
  return {github, platform, platformRuns, platformJobs, nightlyRun, suiteRuns, listings};
}
const plan = (fixture, own = {id:9999, attempt:1}) => planNightly(fixture.github, repository, sha, own, root);

test('a fresh commit runs the suites without green evidence; the database push run stands in for its suite', async () => {
  const fixture = night();
  fixture.suiteRuns.runs['nightly.yml'] = [];
  assert.deepEqual(await plan(fixture), {suites:['e2e-live.yml', 'route-load.yml']});
  assert.deepEqual(fixture.listings, [{owner:'example', repo:'console', workflow_id:'platform.yml', branch:'dev',
    event:'push', head_sha:sha, per_page:100}]);
  fixture.suiteRuns.runs['db-tests.yml'] = [];
  assert.deepEqual(await plan(fixture), {suites});
});

test('a commit an earlier night proved runs nothing, so a failed publish goes out the next night', async () => {
  const fixture = night();
  assert.deepEqual(await plan(fixture), {suites:[]});
  // That proven night skipped every suite; its skipped calling jobs neither prove nor refuse.
  fixture.suiteRuns.addCaller({skip:suites});
  assert.deepEqual(await plan(fixture), {suites:[]});
});

for (const [reason, change, expected] of [
  ['its platform run failed', fixture => { fixture.platform.conclusion = 'failure'; }, 'platform run 42 at ' + sha + ' is failure'],
  ['its platform run is unfinished', fixture => Object.assign(fixture.platform, {status:'in_progress', conclusion:null}), 'platform run 42 at ' + sha + ' is in_progress'],
  // A person re-running a red platform run, recovery rehearsal included, must not choose which commit production gets.
  ['its platform run was re-run to green', fixture => { fixture.platform.run_attempt = 2; }, `platform run 42 at ${sha} is a re-run`],
  ['its platform run is being re-run', fixture => Object.assign(fixture.platform, {run_attempt:2, status:'in_progress', conclusion:null}),
    `platform run 42 at ${sha} is a re-run`],
  ['it has no platform push run', fixture => { fixture.platform.head_sha = 'b'.repeat(40); }, `${sha} has no dev push platform run`],
  ['its platform run lacks the recovery rehearsal', fixture => {
    fixture.platformJobs.splice(fixture.platformJobs.findIndex(job => job.name === 'Platform recovery · ubuntu-24.04-arm · repetition 2'), 1);
  }, /^PROMOTE_NOT_GREEN: require every Platform recovery/],
  ['an earlier night refused it', fixture => {
    fixture.suiteRuns.callerJobs(fixture.suiteRuns.caller, 'route-load.yml')[1].conclusion = 'failure';
  }, `nightly.yml (run 103: job ${callerName('route-load.yml')} / Route load performance budgets: failure)`],
  ['a dispatched suite run at it failed', fixture => { fixture.suiteRuns.liveBrowser.conclusion = 'failure'; }, 'e2e-live.yml (failure)'],
  ['its database push run is unfinished', fixture => {
    fixture.suiteRuns.runs['nightly.yml'] = [];
    Object.assign(fixture.suiteRuns.database, {status:'in_progress', conclusion:null});
  }, 'db-tests.yml (in_progress)'],
]) test(`a night ships nothing when ${reason}, and says why`, async () => {
  const fixture = night();
  change(fixture);
  const result = await plan(fixture);
  assert.deepEqual(result.suites, []);
  if (expected instanceof RegExp) assert.match(result.reason, expected);
  else assert.equal(result.reason, expected);
  // Nothing ran, so the next night reaches the same answer until dev moves or the evidence finishes.
  assert.deepEqual(await plan(fixture), result);
});

test('the newest platform push run at the commit decides', async () => {
  const older = night();
  older.platformRuns.push({...older.platform, id:41, conclusion:'failure'});
  assert.deepEqual((await plan(older)).reason, undefined);
  const newer = night();
  newer.platformRuns.push({...newer.platform, id:43, conclusion:'failure'});
  assert.deepEqual(await plan(newer), {suites:[], reason:`platform run 43 at ${sha} is failure`});
});

test('a re-run nightly run tests nothing', async () => {
  const fixture = night();
  fixture.suiteRuns.runs['nightly.yml'] = [];
  assert.deepEqual(await plan(fixture, {id:9999, attempt:2}), {suites:[], reason:'nightly run 9999 is a re-run'});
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
    [{event:'workflow_dispatch'}, 'run 77 is not a nightly production run'],
    [{head_branch:'feature'}, 'run 77 is not a nightly production run'],
    [{head_repository:{full_name:'other/console'}}, 'run 77 is not a nightly production run'],
    [{id:78}, 'run 77 is not a nightly production run'],
    [{run_attempt:2}, 'nightly run 77 is a re-run'],
    [{conclusion:'failure'}, 'nightly run 77 is not green'],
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
});
