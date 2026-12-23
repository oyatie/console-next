// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, matchesGlob } from 'node:path';
import { load } from 'js-yaml';
import policy from '../../.github/release-admission-policy.json' with {type:'json'};
import gatesPolicy from '../gates.json' with {type:'json'};
import admission from '../../.github/release-admission.cjs';

// Gate names are the console-gates/v1 host contract, not GitHub check names.
const required = ['code-gates', 'api-compat', 'sbom', 'scan', 'smoke', 'codeql'];

export function classifyBake(changedPaths, longBakePaths) {
  const valid = paths => Array.isArray(paths) && paths.every(path =>
    typeof path === 'string' && path.length > 0 && !path.startsWith('/') && !path.split('/').includes('..'));
  assert.ok(valid(changedPaths), 'Release gates need the complete change set');
  assert.ok(valid(longBakePaths) && longBakePaths.length > 0, 'Release gates need the release bake path policy');
  return changedPaths.some(path => longBakePaths.some(pattern => matchesGlob(path, pattern))) ? 'long' : 'normal';
}

// The collector supplies check runs grouped by gate; smoke needs both native architecture jobs.
export function buildPredicate({sha, gateChecks, changedPaths, longBakePaths, runUrl}) {
  assert.match(sha, /^(?!0{40}$)[a-f0-9]{40}$/, 'Release gates need a full nonzero candidate SHA');
  const url = new URL(runUrl);
  assert.ok(url.origin === 'https://github.com' && !url.search && !url.hash &&
    new RegExp(`^/${policy.repository}/actions/runs/[1-9][0-9]*(/attempts/[1-9][0-9]*)?$`).test(url.pathname),
  'Release gates need a workflow run URL from the admitted repository');
  const gates = required.map(name => {
    const checks = gateChecks && Object.hasOwn(gateChecks, name) ? gateChecks[name] : undefined;
    const pass = Array.isArray(checks) && checks.length === (name === 'smoke' ? 2 : 1) &&
      new Set(checks.map(check => check?.id)).size === checks.length && checks.every(check =>
        Number.isSafeInteger(check?.id) && check.id > 0 && check.head_sha === sha &&
        check.app?.id === policy.check_app_id && check.status === 'completed' && check.conclusion === 'success');
    return {name, result:pass ? 'pass' : 'fail'};
  });
  return {
    result:gates.every(gate => gate.result === 'pass') ? 'pass' : 'fail',
    predicate:{
      inputs:{backend:sha, web:sha}, gates,
      runner:{kind:'gha', url:runUrl}, approver:null,
      bake:classifyBake(changedPaths, longBakePaths),
    },
  };
}

export const missingRun = 'missing candidate run';

const readWorkflow = (root, path) => load(readFileSync(join(root, path), 'utf8'));

// The display names a workflow job produces. Render only named matrix fields; never evaluate workflow expressions as code.
export function jobNames(job, event) {
  const {name} = job;
  const matrix = job.strategy?.matrix;
  if (!matrix) {
    assert.ok(!name.includes('${{'), 'PROMOTE_NOT_GREEN: unsupported job name expression');
    return [name];
  }
  assert.ok(!matrix.exclude && (!matrix.include || Object.keys(matrix).length === 1),
    'PROMOTE_NOT_GREEN: unsupported matrix; update proof inventory before changing the workflow');
  const rows = matrix.include ?? Object.entries(matrix)
    .reduce((combinations, [axis, values]) => {
      if (typeof values === 'string') {
        // Resolve only the event-conditioned JSON axis used by scheduled repetitions; never evaluate workflow code.
        const expression = values.match(/^\$\{\{ fromJSON\(github\.event_name == '([a-z_]+)' && '(\[[\d, ]+\])' \|\| '(\[[\d, ]+\])'\) \}\}$/);
        assert.ok(expression, 'PROMOTE_NOT_GREEN: unsupported matrix expression');
        values = JSON.parse(expression[event === expression[1] ? 2 : 3]);
      }
      assert.ok(Array.isArray(values) && values.length > 0, 'PROMOTE_NOT_GREEN: empty or invalid matrix axis');
      return combinations.flatMap(row => values.map(value => ({...row, [axis]:value})));
    }, [{}]);
  const names = rows.map(row => name.replace(/\$\{\{([\s\S]*?)\}\}/g, (_, expression) => {
    const field = expression.trim().match(/^matrix\.([a-zA-Z_][a-zA-Z_0-9]*)$/)?.[1];
    assert.ok(field && Object.hasOwn(row, field) && ['string', 'number'].includes(typeof row[field]),
      'PROMOTE_NOT_GREEN: unsupported job name expression');
    return row[field];
  }));
  assert.equal(new Set(names).size, rows.length, 'PROMOTE_NOT_GREEN: ambiguous matrix display names');
  return names;
}

function devRuns(github, params, workflow, sha, event) {
  return github.paginate('GET /repos/{owner}/{repo}/actions/workflows/{workflow_id}/runs',
    {...params, workflow_id:workflow, head_sha:sha, branch:'dev', ...(event && {event})});
}

function isCandidateRun(run, workflow, sha) {
  return run?.head_sha === sha && run.head_branch === 'dev' && run.path === `.github/workflows/${workflow}`;
}

export function attemptJobs(github, params, runId, attempt) {
  return github.paginate('GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}/jobs',
    {...params, run_id:runId, attempt_number:attempt});
}

function unsuccessful({status, conclusion}) {
  if (status !== 'completed') return status || 'unfinished';
  return conclusion === 'success' ? null : conclusion || 'missing conclusion';
}

function liveBrowserCoverageRefusal(jobs) {
  const build = jobs.find(job => job.name === 'Build browser test application');
  const counts = build?.steps?.filter(step => step.name.startsWith('Planned browser shards · '));
  const count = counts?.length === 1 && counts[0];
  const plans = count && !unsuccessful(count) && /^Planned browser shards · (?<chromium>[1-9]\d*)\/(?<firefox>[1-9]\d*)\/(?<states>[1-9]\d*)$/.exec(count.name)?.groups;
  if (!plans) return 'missing or invalid live shard plan';
  const expectedNames = new Set();
  for (const {job, steps, plan, shards = []} of gatesPolicy.liveBrowserJobs) {
    let names = [job];
    if (job.includes('{shard}')) {
      const count = plan ? Number(plans[plan]) : 0;
      if (plan && (!Number.isSafeInteger(count) || count < 8 || count + shards.length > 256)) return 'invalid live shard count';
      const selections = [...Array.from({length:count}, (_, index) => index + 1), ...shards];
      names = selections.map(shard => job.replace('{shard}', shard));
    }
    for (const name of names) {
      expectedNames.add(name);
      const matching = jobs.filter(entry => entry.name === name);
      if (matching.length !== 1) return `expected one job ${name}, found ${matching.length}`;
      for (const step of steps) {
        const matches = (matching[0].steps ?? []).filter(entry => entry.name === step);
        if (matches.length !== 1) return `job ${name}: expected one step ${step}, found ${matches.length}`;
        const reason = unsuccessful(matches[0]);
        if (reason) return `job ${name}: step ${step}: ${reason}`;
      }
    }
  }
  const extra = jobs.find(job => !expectedNames.has(job.name));
  if (extra) return `unexpected job ${extra.name}`;
}

function inventoryRefusal(jobs, workflow, event, root) {
  const expected = Object.values(readWorkflow(root, `.github/workflows/${workflow}`).jobs).flatMap(job => jobNames(job, event));
  for (const name of expected) {
    const found = jobs.filter(job => job.name === name).length;
    if (found !== 1) return `expected one job ${name}, found ${found}`;
  }
  const extra = jobs.find(job => !expected.includes(job.name));
  if (extra) return `unexpected job ${extra.name}`;
}

// A suite run proves the suite only with its complete inventory: every planned live browser shard, or every job its
// workflow file in the candidate's tree defines.
const coverageRefusal = (jobs, workflow, event, root) =>
  workflow === 'e2e-live.yml' ? liveBrowserCoverageRefusal(jobs) : inventoryRefusal(jobs, workflow, event, root);

// Every same-repository run of a workflow at the candidate, whatever started it and on whichever branch. A rerun or red
// run refuses the candidate, wherever it sits in the listing; a run cancelled before any job started is no evidence.
// Otherwise the completed green runs and the unfinished ones come back for the caller to judge.
export async function candidateRuns(github, params, workflow, sha) {
  const history = await github.paginate('GET /repos/{owner}/{repo}/actions/workflows/{workflow_id}/runs',
    {...params, workflow_id:workflow, head_sha:sha});
  const green = [], unfinished = [];
  for (const run of history) {
    if (run?.head_sha !== sha || run.path !== `.github/workflows/${workflow}` ||
      run.head_repository?.full_name !== `${params.owner}/${params.repo}`) continue;
    if (!Number.isSafeInteger(run.id) || run.id < 1) return {refusal:'invalid run ID', run};
    if (run.run_attempt !== 1) return {refusal:'expected first attempt', run};
    if (run.status !== 'completed') unfinished.push(run);
    else if (run.conclusion === 'success') green.push(run);
    // A queued run can lose its concurrency slot before it exercises the candidate.
    else if (run.conclusion !== 'cancelled' || (await attemptJobs(github, params, run.id, 1)).length) {
      return {refusal:unsuccessful(run), run};
    }
  }
  return {green, unfinished};
}

// A red or rerun suite run at the candidate refuses it; a green one stands in for the nightly run only after a dev push,
// which only the database suite has, and only with the suite's complete inventory. A dispatched suite run's green never
// reaches production. An unfinished run refuses publishing. While the nightly run plans, a dev push run in progress is that
// suite's evidence still being made, so the night leaves the suite to it; a queued one can still lose its slot to a
// newer push, and no other unfinished run stands in.
async function suiteEvidence(github, params, workflow, sha, planning, root) {
  const {refusal, green, unfinished} = await candidateRuns(github, params, workflow, sha);
  if (refusal) return {refusal};
  const runs = [];
  for (const run of green) {
    const jobs = await attemptJobs(github, params, run.id, 1);
    if (!jobs.length) return {refusal:'missing jobs'};
    for (const job of jobs) {
      if (job.run_id !== run.id || job.head_sha !== sha || job.run_attempt !== 1 ||
        typeof job.name !== 'string' || !job.name) return {refusal:'job identity mismatch'};
      const jobReason = unsuccessful(job);
      if (jobReason) return {refusal:`job ${job.name}: ${jobReason}`};
    }
    if (run.event !== 'push' || run.head_branch !== 'dev') continue;
    const coverage = coverageRefusal(jobs, workflow, run.event, root);
    if (coverage) return {refusal:coverage};
    const {id, run_attempt, html_url} = run;
    runs.push({workflow, id, run_attempt, html_url});
  }
  if (unfinished.length && !planning) return {refusal:unsuccessful(unfinished[0])};
  const pending = planning ? unfinished.filter(run => run.status === 'in_progress' && run.event === 'push' && run.head_branch === 'dev') : [];
  return runs.length ? {runs} : pending.length ? {pending:pending.map(({id}) => ({workflow, id}))} : {refusal:missingRun};
}

// A caller run called a suite when a job of a called workflow is listed in it: those are named `<calling job> / <job>`,
// no caller job name has a slash, and a calling job skipped as a whole is listed under its own name.
export const calledSuite = jobs => jobs.some(job => typeof job?.name === 'string' && job.name.includes(' / '));

// The nightly run's planning job, which every other job of it needs.
export const planningJob = 'Plan the nightly production candidate';

// A caller run on dev started by its schedule, by a dispatch, which takes no input, or by a platform run that woke it, each
// at the dev tip. `head_branch` is a bare name, so a dispatch on a tag named dev passes here, as does a run woken by any
// platform run; its planning job plans only on refs/heads/dev and for a green dev push at the tip, so any other such run
// calls no suite and proves nothing.
export const devNightly = run => ['schedule', 'workflow_dispatch', 'workflow_run'].includes(run.event) && run.head_branch === 'dev';

// Every nightly caller run at the candidate except `ownRun`. Any rerun, or any job in it that neither succeeded nor was
// skipped, refuses the candidate without reading a job name, so renaming a job never forgets a red result; the caller
// files in `suiteCallers` only grow, so moving the caller does not either. Skipped jobs ran nothing: a run that tests
// nothing, or skips a suite a dev push run proved, leaves them, and a skip caused by a failure carries that failure. A
// completed run in which only its planning job ran, red, is the exception: every other job needs that job, so the run
// called no suite and carries no suite result. While `ownRun` plans, another dev nightly run in progress whose planning job
// was not skipped and that has no finished red job is `covering` the candidate, and `proven` is the newest dev nightly run
// that ended green after calling a suite. Nightly runs that plan queue one at a time, so one still unfinished while a run is
// published started after that run ended: until it has called a suite, publishing takes it as no evidence. A run that plans
// nothing queues alone, skips its planning job and so covers nothing.
async function callerRuns(github, params, sha, ownRun) {
  const listed = await github.paginate('GET /repos/{owner}/{repo}/actions/runs', {...params, head_sha:sha});
  const runs = [];
  let covering, proven;
  for (const run of listed) {
    if (run?.id === ownRun || run?.head_sha !== sha || run.head_repository?.full_name !== `${params.owner}/${params.repo}` ||
      !gatesPolicy.suiteCallers.some(file => run.path === `.github/workflows/${file}`)) continue;
    const caller = run.path.slice('.github/workflows/'.length);
    if (!Number.isSafeInteger(run.id) || run.id < 1) return {refusal:`${caller} (invalid run ID)`};
    if (run.run_attempt !== 1) return {refusal:`${caller} (run ${run.id}: expected first attempt)`};
    const jobs = await attemptJobs(github, params, run.id, 1);
    const ran = jobs.filter(job => job.conclusion !== 'skipped');
    if (run.status === 'completed' && ran.length === 1 && ran[0].name === planningJob && unsuccessful(ran[0])) continue;
    const nightly = devNightly(run);
    const planning = ownRun !== undefined;
    if (!planning && nightly && run.status !== 'completed' && !calledSuite(jobs)) continue;
    if (planning && nightly && run.status === 'in_progress' && ran.some(job => job.name === planningJob) &&
      !ran.some(job => job.status === 'completed' && unsuccessful(job))) {
      covering ??= run;
      continue;
    }
    const red = ran.find(unsuccessful);
    if (red) return {refusal:`${caller} (run ${run.id}: job ${red.name}: ${unsuccessful(red)})`};
    if (planning && nightly && run.status === 'completed' && run.conclusion === 'success' && calledSuite(jobs) &&
      !(proven?.id > run.id)) proven = run;
    runs.push({run, jobs});
  }
  return {runs, covering, proven};
}

// A first-attempt dev nightly caller run proves a suite when every job under the suite's calling job, named
// `<calling job name> / <job name>`, succeeded at the candidate and the suite's complete inventory is present. The
// calling job is the one whose `uses` is the suite, read from the candidate's own tree, which defined the run's jobs.
function callerEvidence({run, jobs}, workflow, sha, root) {
  if (!devNightly(run)) return {refusal:missingRun};
  const calling = Object.values(readWorkflow(root, run.path).jobs).filter(job => job.uses === `./.github/workflows/${workflow}`);
  assert.equal(calling.length, 1, `PROMOTE_ENVIRONMENT: ${workflow} needs one calling job in ${run.path}`);
  const prefix = `${calling[0].name} / `;
  const suite = jobs.filter(({name}) => typeof name === 'string' && name.startsWith(prefix));
  // A calling job skipped as a whole, because a dev push run proved the suite, tested nothing in this run.
  if (!suite.length) return {refusal:missingRun};
  for (const job of suite) {
    if (job.run_id !== run.id || job.head_sha !== sha || job.run_attempt !== 1) return {refusal:'job identity mismatch'};
    const reason = unsuccessful(job);
    if (reason) return {refusal:`job ${job.name}: ${reason}`};
  }
  const called = suite.map(job => ({...job, name:job.name.slice(prefix.length)}));
  const coverage = coverageRefusal(called, workflow, run.event, root);
  if (coverage) return {refusal:coverage};
  return {runs:[{workflow, id:run.id, run_attempt:run.run_attempt, html_url:run.html_url}]};
}

// `root` holds the candidate's tree; `ownRun` is a caller run planning its own commit before its suites run. While
// planning, a suite whose only evidence is a dev push run still in progress is `pending`, a nightly run's green stands in
// for no suite, since each run that calls a suite proves it afresh, and `covering` and `proven` name nightly runs at the
// commit as `callerRuns` does.
export async function collectSuiteRuns(github, environment, {sha, repository}, {root = '.', ownRun} = {}) {
  const suites = gatesPolicy.environmentSuites?.[environment];
  assert.ok(Array.isArray(suites), `PROMOTE_ENVIRONMENT: ${environment} has no suite policy`);
  const [owner, repo] = repository.split('/');
  const params = {owner, repo, per_page:100};
  const runs = [];
  const refusals = [];
  const pending = [];
  if (!suites.length) return {runs, refusals, pending};
  const called = await callerRuns(github, params, sha, ownRun);
  if (called.refusal) return {runs, refusals:[called.refusal], pending};
  const planning = ownRun !== undefined;
  for (const workflow of suites) {
    const fromCallers = called.runs.map(entry => callerEvidence(entry, workflow, sha, root));
    const evidence = [await suiteEvidence(github, params, workflow, sha, planning, root),
      ...(planning ? fromCallers.filter(entry => entry.refusal) : fromCallers)];
    const refusal = evidence.find(entry => entry.refusal && entry.refusal !== missingRun)?.refusal;
    const accepted = evidence.flatMap(entry => entry.runs ?? []);
    const waiting = evidence.flatMap(entry => entry.pending ?? []);
    if (refusal) refusals.push(`${workflow} (${refusal})`);
    else if (accepted.length) runs.push(...accepted);
    else if (waiting.length) pending.push(...waiting);
    else refusals.push(`${workflow} (${missingRun})`);
  }
  return {runs, refusals, pending, ...(called.covering && {covering:called.covering}), ...(called.proven && {proven:called.proven})};
}

// Keep every dev push for first-attempt checks, newest first for the preview collector.
async function gateRuns(github, params, sha) {
  const workflows = new Map();
  for (const {workflow} of Object.values(gatesPolicy.checks).flat()) {
    if (workflows.has(workflow)) continue;
    const runs = await devRuns(github, params, workflow, sha, 'push').catch(error => {
      if (error.status === 404) return [];
      throw error;
    });
    workflows.set(workflow, runs.sort((a, b) => b.id - a.id));
  }
  return workflows;
}

// Production reads every release gate from a first attempt, so re-running a red gate run cannot choose what it gets;
// preview follows the latest attempt. Returns why the candidate is refused, if it is.
export async function rerunGate(github, repository, sha) {
  const [owner, repo] = repository.split('/');
  for (const [workflow, runs] of await gateRuns(github, {owner, repo, per_page:100}, sha)) {
    for (const run of runs) {
      if (!isCandidateRun(run, workflow, sha) || run.event !== 'push') continue;
      if (run.run_attempt !== 1) return `${workflow} run ${run.id} at ${sha} is a re-run`;
      if (workflow === 'codeql.yml' && unsuccessful(run)) return `${workflow} run ${run.id} at ${sha} is ${unsuccessful(run)}`;
    }
  }
}

export async function collectChecks(github, sha) {
  assert.match(sha, /^(?!0{40}$)[a-f0-9]{40}$/);
  const [owner, repo] = policy.repository.split('/');
  const params = {owner, repo, per_page:100};
  const checks = await admission.readCheckRuns(github, sha);
  const workflows = new Map();
  for (const [workflow, [run]] of await gateRuns(github, params, sha)) {
    const jobs = isCandidateRun(run, workflow, sha) && run.event === 'push'
      ? await attemptJobs(github, params, run.id, run.run_attempt) : [];
    workflows.set(workflow, {run, jobs});
  }
  return Object.fromEntries(Object.entries(gatesPolicy.checks).map(([gate, definitions]) => [gate, definitions.flatMap(def => {
    const {run, jobs} = workflows.get(def.workflow);
    const matching = jobs.filter(job => job.name === def.job);
    if (matching.length !== 1) return [];
    const [job] = matching;
    const evidence = checks.filter(check => job.check_run_url ===
      `https://api.github.com/repos/${policy.repository}/check-runs/${check.id}` && check.check_suite?.id === run.check_suite_id);
    const steps = def.step ? job.steps.filter(step => step.name === def.step) : [];
    const success = job.run_id === run.id && job.run_attempt === run.run_attempt &&
      job.head_sha === sha && !unsuccessful(job) && (gate !== 'codeql' || !unsuccessful(run)) &&
      (!def.step || steps.length === 1 && steps[0].status === 'completed' && steps[0].conclusion === 'success');
    return evidence.map(check => ({...check, conclusion:success ? check.conclusion : 'failure'}));
  })]));
}

export async function emit(github, core, sha, base, runUrl) {
  const changedPaths = execFileSync('git', ['diff', '--no-renames', '--name-only', '-z', `${base}..${sha}`], {encoding:'utf8'}).split('\0').filter(Boolean);
  const record = buildPredicate({sha, runUrl, changedPaths, longBakePaths:gatesPolicy.longBakePaths,
    gateChecks:await collectChecks(github, sha)});
  writeFileSync('console-gates.json', JSON.stringify(record.predicate, null, 2) + '\n');
  // github-script overwrites the `result` output with the script's return value.
  core.setOutput('verdict', record.result);
}
