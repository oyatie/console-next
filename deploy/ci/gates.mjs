// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { matchesGlob } from 'node:path';
import { load } from 'js-yaml';
import policy from '../../.github/release-admission-policy.json' with {type:'json'};
import gatesPolicy from '../gates.json' with {type:'json'};
import admission from '../../.github/release-admission.cjs';

// Gate names are the console-gates/v1 host contract, not GitHub check names.
const required = ['code-gates', 'api-compat', 'sbom', 'scan', 'smoke'];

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

export const suiteEvents = ['push', 'schedule', 'workflow_dispatch'];
export const missingRun = 'missing candidate run';

const readWorkflow = file => load(readFileSync(new URL(`../../.github/workflows/${file}`, import.meta.url), 'utf8'));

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

function inventoryRefusal(jobs, workflow, event) {
  const expected = Object.values(readWorkflow(workflow).jobs).flatMap(job => jobNames(job, event));
  for (const name of expected) {
    const found = jobs.filter(job => job.name === name).length;
    if (found !== 1) return `expected one job ${name}, found ${found}`;
  }
  const extra = jobs.find(job => !expected.includes(job.name));
  if (extra) return `unexpected job ${extra.name}`;
}

async function suiteEvidence(github, params, workflow, sha) {
  const history = await devRuns(github, params, workflow, sha);
  const candidates = history.filter(run => isCandidateRun(run, workflow, sha) &&
    run.head_repository?.full_name === `${params.owner}/${params.repo}` &&
    suiteEvents.includes(run.event));
  const runs = [];
  for (const run of candidates) {
    if (!Number.isSafeInteger(run.id) || run.id < 1) return {refusal:'invalid run ID'};
    if (run.run_attempt !== 1) return {refusal:'expected first attempt'};
    const reason = unsuccessful(run);
    if (reason) {
      // A queued run can lose its concurrency slot before it exercises the candidate.
      if (run.status === 'completed' && run.conclusion === 'cancelled' &&
        !(await attemptJobs(github, params, run.id, 1)).length) continue;
      return {refusal:reason};
    }
    const jobs = await attemptJobs(github, params, run.id, 1);
    if (!jobs.length) return {refusal:'missing jobs'};
    for (const job of jobs) {
      if (job.run_id !== run.id || job.head_sha !== sha || job.run_attempt !== 1 ||
        typeof job.name !== 'string' || !job.name) return {refusal:'job identity mismatch'};
      const jobReason = unsuccessful(job);
      if (jobReason) return {refusal:`job ${job.name}: ${jobReason}`};
    }
    if (workflow === 'e2e-live.yml') {
      const refusal = liveBrowserCoverageRefusal(jobs);
      if (refusal) return {refusal};
    }
    const {id, run_attempt, html_url} = run;
    runs.push({workflow, id, run_attempt, html_url});
  }
  return runs.length ? {runs} : {refusal:missingRun};
}

// Each suite's jobs in a caller run are named `<caller job name> / <job name>`, under the one caller job using it.
function suiteCallers(suites) {
  const {jobs} = readWorkflow(gatesPolicy.suiteCaller);
  return {candidate:jobs.candidate.name, names:Object.fromEntries(suites.map(suite => {
    const callers = Object.values(jobs).filter(job => job.uses === `./.github/workflows/${suite}`);
    assert.equal(callers.length, 1, `PROMOTE_ENVIRONMENT: ${suite} needs one caller job in ${gatesPolicy.suiteCaller}`);
    return [suite, callers[0].name];
  }))};
}

// A caller run starts at the dev tip and checks out its candidate, so its candidate step's rendered name binds it.
async function callerRuns(github, params, sha, since, candidateJob) {
  assert.ok(typeof since === 'string' && Number.isFinite(Date.parse(since)), 'PROMOTE_NOT_GREEN: require the candidate platform run');
  // A caller can choose the candidate only after its platform run exists.
  const history = await github.paginate('GET /repos/{owner}/{repo}/actions/workflows/{workflow_id}/runs',
    {...params, workflow_id:gatesPolicy.suiteCaller, branch:'dev', created:`>=${since}`});
  const bound = [];
  for (const run of history) {
    if (run?.head_branch !== 'dev' || run.path !== `.github/workflows/${gatesPolicy.suiteCaller}` ||
      run.head_repository?.full_name !== `${params.owner}/${params.repo}` || !suiteEvents.includes(run.event)) continue;
    const invalid = !Number.isSafeInteger(run.id) || run.id < 1 ? 'invalid run ID'
      : !Number.isSafeInteger(run.run_attempt) || run.run_attempt < 1 ? 'invalid run attempt' : null;
    if (invalid) {
      bound.push({refusal:invalid});
      continue;
    }
    // A rerun selects again, so a later attempt can bind a different candidate; any attempt binds the run.
    const attempts = [];
    for (let attempt = 1; attempt <= run.run_attempt; attempt++) attempts.push(await attemptJobs(github, params, run.id, attempt));
    if (attempts.some(jobs => jobs.some(job => job.name === candidateJob &&
      job.steps?.some(step => step.name === `Nightly candidate ${sha}` && !unsuccessful(step))))) {
      bound.push({run, jobs:attempts[0]});
    }
  }
  return bound;
}

function callerEvidence({run, jobs, refusal}, workflow, caller, sha) {
  if (refusal) return {refusal};
  if (run.run_attempt !== 1) return {refusal:'expected first attempt'};
  const suite = jobs.filter(({name}) => typeof name === 'string' && (name === caller || name.startsWith(`${caller} / `)));
  // The run skips a suite already green at its candidate, so a skipped calling job tested nothing there.
  if (suite.length === 1 && suite[0].name === caller && suite[0].status === 'completed' && suite[0].conclusion === 'skipped') {
    return {refusal:missingRun};
  }
  if (!suite.length) return {refusal:'missing suite jobs'};
  for (const job of suite) {
    if (job.run_id !== run.id || job.run_attempt !== 1) return {refusal:'job identity mismatch'};
    const reason = unsuccessful(job);
    if (reason) return {refusal:`job ${job.name}: ${reason}`};
    const checkouts = (job.steps ?? []).filter(step => step.name === `Check out ${sha}`);
    if (checkouts.length !== 1 || unsuccessful(checkouts[0])) return {refusal:`job ${job.name}: not checked out at the candidate`};
  }
  // The caller is still running, so the suite's complete inventory, not a run conclusion, shows it finished.
  const called = suite.map(job => ({...job, name:job.name.slice(caller.length + 3)}));
  const coverage = workflow === 'e2e-live.yml' ? liveBrowserCoverageRefusal(called) : inventoryRefusal(called, workflow, run.event);
  if (coverage) return {refusal:coverage};
  return {runs:[{workflow, id:run.id, run_attempt:run.run_attempt, html_url:run.html_url}]};
}

export async function collectSuiteRuns(github, environment, {sha, repository, run}) {
  const suites = gatesPolicy.environmentSuites?.[environment];
  assert.ok(Array.isArray(suites), `PROMOTE_ENVIRONMENT: ${environment} has no suite policy`);
  const [owner, repo] = repository.split('/');
  const params = {owner, repo, per_page:100};
  const runs = [];
  const refusals = [];
  if (!suites.length) return {runs, refusals};
  const callers = suiteCallers(suites);
  const called = await callerRuns(github, params, sha, run?.created_at, callers.candidate);
  for (const workflow of suites) {
    // Every run that exercised the candidate counts: the suite's own runs and nightly caller runs alike.
    const evidence = [await suiteEvidence(github, params, workflow, sha),
      ...called.map(entry => callerEvidence(entry, workflow, callers.names[workflow], sha))];
    const refusal = evidence.find(entry => entry.refusal && entry.refusal !== missingRun)?.refusal;
    const accepted = evidence.flatMap(entry => entry.runs ?? []);
    if (refusal || !accepted.length) refusals.push(`${workflow} (${refusal ?? missingRun})`);
    else runs.push(...accepted);
  }
  return {runs, refusals};
}

export async function collectChecks(github, sha) {
  assert.match(sha, /^(?!0{40}$)[a-f0-9]{40}$/);
  const [owner, repo] = policy.repository.split('/');
  const params = {owner, repo, per_page:100};
  const checks = await admission.readCheckRuns(github, sha);
  const workflows = new Map();
  for (const {workflow} of Object.values(gatesPolicy.checks).flat()) {
    if (workflows.has(workflow)) continue;
    const runs = await devRuns(github, params, workflow, sha, 'push').catch(error => {
      if (error.status === 404) return [];
      throw error;
    });
    const run = runs.sort((a, b) => b.id - a.id)[0];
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
    const success = job.head_sha === sha && job.status === 'completed' && job.conclusion === 'success' &&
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
