// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { runInNewContext } from 'node:vm';
import { load } from 'js-yaml';
import { platformJobNames, suiteRunsFixture } from './fixtures/suite-runs.mjs';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const read = file => load(readFileSync(join(root, '.github/workflows', file), 'utf8'));
const {nightlyCut, selectNightlyCandidate} = await import(pathToFileURL(join(root, 'deploy/ci/promote.mjs')));
const gatesPolicy = JSON.parse(readFileSync(join(root, 'deploy/gates.json'), 'utf8'));
const nightly = read('nightly.yml');
const suites = gatesPolicy.environmentSuites.production;
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
const expression = value => value.replace(/^\$\{\{\s*|\s*\}\}$/g, '');
const callers = Object.fromEntries(suites.map(suite =>
  [suite, Object.entries(nightly.jobs).filter(([, job]) => job.uses === `./.github/workflows/${suite}`)]));

test('one nightly candidate SHA reaches all three production suites and their every checkout', () => {
  assert.deepEqual(gatesPolicy.suiteCaller, 'nightly.yml');
  const {candidate} = nightly.jobs;
  assert.equal(candidate.outputs.sha, '${{ steps.select.outputs.sha }}');
  const binding = candidate.steps.filter(step => step.name?.startsWith('Nightly candidate '));
  assert.deepEqual(binding.map(step => step.name), ['Nightly candidate ${{ steps.select.outputs.sha }}']);
  // A proven candidate's run is not bound to it, so its skipped suites are never evidence.
  assert.equal(binding[0].if, "steps.select.outputs.sha != '' && steps.select.outputs.proven != 'true'");
  for (const suite of suites) {
    assert.equal(callers[suite].length, 1, `${suite}: one caller job`);
    const [[, job]] = callers[suite];
    assert.deepEqual(job.with, {sha:'${{ needs.candidate.outputs.sha }}'});
    assert.equal(job.needs, 'candidate');
    const called = read(suite);
    assert.deepEqual(called.on.workflow_call.inputs.sha, {description:'Dev commit to check out and test', required:true, type:'string'});
    // Direct runs stay bound to their own head SHA, which the gate's direct-run evidence relies on.
    assert.equal(called.on.workflow_dispatch?.inputs?.sha, undefined, `${suite}: dispatch takes no SHA`);
    for (const [id, calledJob] of Object.entries(called.jobs)) {
      const checkouts = calledJob.steps.filter(step => step.uses?.startsWith('actions/checkout@'));
      assert.equal(checkouts.length, 1, `${suite} ${id}: one checkout`);
      assert.equal(checkouts[0].name, 'Check out ${{ inputs.sha || github.sha }}');
      assert.equal(checkouts[0].with.ref, '${{ inputs.sha }}');
      assert.equal(checkouts[0].with['persist-credentials'], false);
    }
  }
  const {promote} = nightly.jobs;
  assert.equal(promote.uses, './.github/workflows/promote.yml');
  assert.deepEqual(promote.with, {environment:'production', platform_run_id:'${{ needs.candidate.outputs.platform_run_id }}'});
  assert.deepEqual(promote.needs, ['candidate', ...suites.map(suite => callers[suite][0][0])]);
});

test('the caller and its suites decide nothing from the event, and called suites queue apart from direct runs', () => {
  const source = readFileSync(join(root, '.github/workflows/nightly.yml'), 'utf8');
  assert.doesNotMatch(source, /event_name/);
  assert.equal(nightly.concurrency['cancel-in-progress'], false);
  const groups = new Set([nightly.concurrency.group]);
  const format = (template, ...args) => template.replace(/\{(\d+)\}/g, (_, index) => args[index]);
  const group = (suite, github, inputs) => read(suite).concurrency.group.replace(/\$\{\{([\s\S]*?)\}\}/g, (_, value) =>
    runInNewContext(value, {github, inputs, format}));
  for (const suite of suites) {
    const called = new Set(['schedule', 'workflow_dispatch'].map(event_name =>
      group(suite, {event_name, ref:'refs/heads/dev', run_id:7}, {sha:'a'.repeat(40)})));
    assert.equal(called.size, 1, `${suite}: one group for a called run whatever the caller's event`);
    const [value] = called;
    assert.equal(value, `${suite.replace('.yml', '')}-candidate`);
    for (const event_name of ['push', 'schedule', 'workflow_dispatch'])
      assert.notEqual(group(suite, {event_name, ref:'refs/heads/dev'}, {}), value, `${suite}: a ${event_name} cannot replace it`);
    groups.add(value);
    assert.equal(read(suite).concurrency['cancel-in-progress'], false);
  }
  assert.equal(groups.size, suites.length + 1, 'called groups never share the caller group');
});

test('nightly guards the repository and dev, and every later job needs the candidate', () => {
  const {candidate, ...rest} = nightly.jobs;
  assert.deepEqual(nightly.permissions, {});
  assert.equal(candidate.if, "github.repository == 'oyatie/console-next' && github.ref == 'refs/heads/dev'");
  const {repository} = JSON.parse(readFileSync(join(root, '.github/release-admission-policy.json'), 'utf8'));
  assert.ok(candidate.if.includes(`'${repository}'`));
  for (const [id, job] of Object.entries(rest)) assert.ok([job.needs].flat().includes('candidate'), id);
  const evaluate = (condition, outputs, cancelled = false) => runInNewContext(expression(condition),
    {needs:{candidate:{outputs}}, cancelled:() => cancelled, fromJSON:JSON.parse, contains:(list, item) => list.includes(item)});
  for (const suite of suites) {
    const [[, job]] = callers[suite];
    assert.equal(evaluate(job.if, {sha:'a'.repeat(40), proven:'false', suites:JSON.stringify(suites)}), true);
    assert.equal(evaluate(job.if, {sha:'a'.repeat(40), proven:'false', suites:JSON.stringify(suites.filter(other => other !== suite))}), false,
      `${suite}: a suite already green at the candidate is not run again`);
    assert.equal(evaluate(job.if, {sha:'a'.repeat(40), proven:'true', suites:'[]'}), false, `${suite}: a proven candidate is not tested again`);
    assert.equal(evaluate(job.if, {sha:''}), false, `${suite}: a skipped candidate job has no outputs`);
  }
  assert.equal(evaluate(rest.promote.if, {sha:'a'.repeat(40), proven:'false'}), true, 'red suites still reach the gate');
  assert.equal(evaluate(rest.promote.if, {sha:'a'.repeat(40), proven:'true'}), true, 'a proven candidate is promoted from its evidence');
  assert.equal(evaluate(rest.promote.if, {sha:''}), false);
  assert.equal(evaluate(rest.promote.if, {sha:'a'.repeat(40)}, true), false);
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

test('each caller job grants what its called workflow and nested calls request', () => {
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

test('the candidate step publishes the chosen SHA or reports that no candidate qualified', async t => {
  const step = nightly.jobs.candidate.steps.find(step => step.id === 'select');
  const run = new AsyncFunction('github', 'core', 'process', step.with.script);
  const workspace = mkdtempSync(join(tmpdir(), 'nightly-candidate-'));
  t.after(() => rmSync(workspace, {recursive:true, force:true}));
  mkdirSync(join(workspace, 'deploy/ci'), {recursive:true});
  writeFileSync(join(workspace, 'deploy/ci/promote.mjs'),
    'export const selectNightlyCandidate = async (github, repository, now) => github.select(repository, now);');
  for (const chosen of [{sha:'a'.repeat(40), runId:42, proven:false, suites:['e2e-live.yml', 'route-load.yml'], skipped:[`${'b'.repeat(40)} (db-tests.yml (failure))`]},
    {sha:'a'.repeat(40), runId:42, proven:true, suites:[], skipped:[]}, {sha:null, runId:null, proven:false, suites:[], skipped:[]}]) {
    const outputs = {}, notices = [], summaries = [];
    const core = {setOutput:(key, value) => { outputs[key] = value; }, notice:message => notices.push(message),
      summary:{addRaw:text => ({write:async () => { summaries.push(text); }})}};
    await run({select:(repository, now) => {
      assert.equal(repository, 'example/console');
      assert.ok(now instanceof Date);
      return chosen;
    }}, core, {env:{GITHUB_WORKSPACE:workspace, GITHUB_REPOSITORY:'example/console'}});
    if (chosen.proven) {
      assert.deepEqual(outputs, {sha:chosen.sha, platform_run_id:'42', proven:'true', suites:'[]'});
      assert.deepEqual(summaries, [`Nightly candidate: ${chosen.sha} (suites already green; not run again)`]);
    } else if (chosen.sha) {
      assert.deepEqual(outputs, {sha:chosen.sha, platform_run_id:'42', proven:'false', suites:'["e2e-live.yml","route-load.yml"]'});
      assert.deepEqual(notices, []);
      assert.deepEqual(summaries, [`Nightly candidate: ${chosen.sha} (runs e2e-live.yml, route-load.yml)\n- skipped ${chosen.skipped[0]}`]);
    } else {
      assert.deepEqual(outputs, {sha:'', platform_run_id:'', proven:'false', suites:'[]'});
      assert.deepEqual(notices, ['production not published: no nightly candidate']);
      assert.deepEqual(summaries, ['production not published: no nightly candidate']);
    }
  }
});

// Candidate selection reads the same platform proof and suite gate as promotion.
const repository = 'example/console';
const newer = '1'.repeat(40), older = '2'.repeat(40);
function history(...shas) {
  const platform = new Map(), suiteRuns = new Map();
  shas.forEach((sha, index) => {
    const id = 9000 + index;
    const run = {id, path:'.github/workflows/platform.yml', event:'push', head_branch:'dev', head_repository:{full_name:repository},
      head_sha:sha, status:'completed', conclusion:'success', run_attempt:1, created_at:`2026-11-30T0${8 - index}:00:00Z`};
    platform.set(id, {run, jobs:platformJobNames.map((name, job) => ({id:id * 100 + job, name, run_id:id, head_sha:sha,
      status:'completed', conclusion:'success'}))});
    suiteRuns.set(sha, suiteRunsFixture(sha, repository, 1000 * (index + 1)));
  });
  const listings = [];
  const fixtures = () => [...suiteRuns.values()];
  const github = {
    rest:{actions:{
      listWorkflowRuns:async params => {
        listings.push(params);
        return {data:{workflow_runs:[...platform.values()].map(entry => entry.run)}};
      },
      getWorkflowRun:async ({run_id}) => ({data:platform.get(run_id).run}),
    }},
    paginate:async (route, params) => {
      if (platform.has(params.run_id)) return platform.get(params.run_id).jobs;
      if (params.head_sha) return suiteRuns.get(params.head_sha).github.paginate(route, params);
      if (params.workflow_id) return fixtures().flatMap(fixture => fixture.runs[params.workflow_id] ?? []);
      return fixtures().map(fixture => fixture.jobs.get(params.run_id)).find(Boolean);
    },
  };
  return {github, platform, suiteRuns, listings};
}
const at = '2026-11-30T22:00:00Z';
const select = fixture => selectNightlyCandidate(fixture.github, repository, new Date(at), root);

test('selection picks the newest SHA with a proven platform run and no red suite evidence', async () => {
  const fixture = history(newer, older);
  assert.deepEqual(await select(fixture), {sha:newer, runId:9000, proven:true, suites:[], skipped:[]});
  assert.deepEqual(fixture.listings, [{owner:'example', repo:'console', workflow_id:'platform.yml', branch:'dev',
    event:'push', status:'success', created:'<2026-11-30T15:00:00Z', per_page:100}]);
});

test('selection passes over a newer SHA with red suites for an older green one', async () => {
  const fixture = history(newer, older);
  fixture.suiteRuns.get(newer).routeLoad.conclusion = 'failure';
  assert.deepEqual(await select(fixture), {sha:older, runId:9001, proven:true, suites:[], skipped:[`${newer} (route-load.yml (failure))`]});
});

test('selection passes over a SHA refused by an earlier nightly run', async () => {
  const fixture = history(newer, older);
  const caller = fixture.suiteRuns.get(newer).addCaller({tip:newer});
  Object.assign(caller, {status:'completed', conclusion:'failure'});
  fixture.suiteRuns.get(newer).callerJobs(caller, 'e2e-live.yml')[0].conclusion = 'failure';
  const {sha, skipped} = await select(fixture);
  assert.equal(sha, older);
  assert.deepEqual(skipped, [`${newer} (e2e-live.yml (job Nightly browser journeys / Build browser test application: failure))`]);
});

test('selection waits for a SHA whose own suite runs are still running', async () => {
  const fixture = history(newer, older);
  Object.assign(fixture.suiteRuns.get(newer).database, {status:'in_progress', conclusion:null});
  assert.deepEqual(await select(fixture), {sha:older, runId:9001, proven:true, suites:[], skipped:[`${newer} (db-tests.yml (in_progress))`]});
});

test('selection accepts SHAs whose suites have not all run yet, and tests only those tonight', async () => {
  // A suite already green at the candidate is not run again: a red retry would disqualify the commit for good.
  for (const missing of [suites, ['e2e-live.yml', 'route-load.yml'], ['route-load.yml']]) {
    const fixture = history(newer);
    for (const workflow of missing) fixture.suiteRuns.get(newer).runs[workflow] = [];
    assert.deepEqual(await select(fixture), {sha:newer, runId:9000, proven:false, suites:missing, skipped:[]});
  }
});

test('a SHA whose nightly run tested only its missing suites is proven the next night', async () => {
  const fixture = history(newer);
  const runs = fixture.suiteRuns.get(newer);
  for (const workflow of ['e2e-live.yml', 'route-load.yml']) runs.runs[workflow] = [];
  const caller = runs.addCaller({tip:newer});
  const name = runs.callerName('db-tests.yml');
  const jobs = runs.jobs.get(caller.id).filter(job => !job.name.startsWith(`${name} / `));
  jobs.push({name, run_id:caller.id, head_sha:newer, run_attempt:1, status:'completed', conclusion:'skipped'});
  runs.jobs.set(caller.id, jobs);
  assert.deepEqual(await select(fixture), {sha:newer, runId:9000, proven:true, suites:[], skipped:[]});
});

test('a proven SHA stays the candidate after a night that promoted it without running its suites', async () => {
  const fixture = history(newer, older);
  // That night's run skipped its binding step and suites; only its promotion ran.
  const caller = fixture.suiteRuns.get(newer).addCaller({tip:newer});
  const jobs = fixture.suiteRuns.get(newer).jobs.get(caller.id);
  jobs[0].steps[0].conclusion = 'skipped';
  for (const suite of suites) {
    const name = fixture.suiteRuns.get(newer).callerName(suite);
    jobs.splice(0, jobs.length, ...jobs.filter(job => !job.name.startsWith(`${name} / `)),
      {name, run_id:caller.id, head_sha:newer, run_attempt:1, status:'completed', conclusion:'skipped'});
  }
  assert.deepEqual(await select(fixture), {sha:newer, runId:9000, proven:true, suites:[], skipped:[]});
});

test('selection keeps the platform recovery rehearsal on the path and reports when nothing qualifies', async () => {
  const fixture = history(newer, older);
  const jobs = fixture.platform.get(9000).jobs;
  jobs.splice(jobs.findIndex(job => job.name === 'Platform recovery · ubuntu-24.04-arm · repetition 2'), 1);
  fixture.suiteRuns.get(older).database.conclusion = 'failure';
  const {sha, runId, proven, suites:selected, skipped} = await select(fixture);
  assert.deepEqual([sha, runId, proven, selected], [null, null, false, []]);
  assert.equal(skipped.length, 2);
  assert.match(skipped[0], new RegExp(`^${newer} \\(PROMOTE_NOT_GREEN: require every Platform recovery`));
  assert.equal(skipped[1], `${older} (db-tests.yml (failure))`);
});

test('selection propagates API errors unchanged', async () => {
  const fixture = history(newer);
  const error = Object.assign(new Error('actions unavailable'), {status:502});
  fixture.github.paginate = async () => { throw error; };
  await assert.rejects(select(fixture), actual => actual === error);
});

test('the 00:00 KST cut closes each night: later pushes wait for the next night', async () => {
  for (const [now, cut] of [
    ['2026-11-30T14:59:59Z', '2026-11-29T15:00:00.000Z'],
    ['2026-11-30T15:00:00Z', '2026-11-30T15:00:00.000Z'],
    ['2026-11-30T22:00:00Z', '2026-11-30T15:00:00.000Z'],
    ['2026-12-01T14:59:59.999Z', '2026-11-30T15:00:00.000Z'],
  ]) assert.equal(nightlyCut(new Date(now)).toISOString(), cut, now);
  const fixture = history(newer, older);
  fixture.platform.get(9000).run.created_at = '2026-11-30T15:00:00Z';
  assert.deepEqual(await select(fixture), {sha:older, runId:9001, proven:true, suites:[], skipped:[]});
  // Cron is hours late, so it is set just after the cut; a late start still selects the same night's commit.
  const [{cron}] = nightly.on.schedule;
  const [minute, hour, ...days] = cron.split(' ');
  assert.deepEqual(days, ['*', '*', '*']);
  assert.equal((Number(hour) + 9) % 24, 0, 'the nominal start falls in the first KST hour');
  assert.ok(Number(minute) > 0 && Number(minute) < 30);
});
