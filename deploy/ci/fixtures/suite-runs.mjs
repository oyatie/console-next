// SPDX-License-Identifier: LicenseRef-Proprietary
import {readFileSync} from 'node:fs';
import yaml from 'js-yaml';

const workflow = file => yaml.load(readFileSync(new URL(`../../../.github/workflows/${file}`, import.meta.url), 'utf8'));
// A called suite renders its checkout step name with the candidate input.
const rendered = (name, sha) => name.replace('${{ inputs.sha || github.sha }}', sha);
const steps = (job, sha) => job.steps.filter(step => step.name).map(step => ({name:rendered(step.name, sha), status:'completed', conclusion:'success'}));

// Exercise the job and step names actually emitted by the workflows, independently of promotion policy.
function liveBrowserJobs(sha) {
  const {jobs} = workflow('e2e-live.yml');
  return Object.values(jobs).flatMap(job => {
    let names = [job.name];
    if (job.strategy) {
      const matrix = job.strategy.matrix;
      const shards = Array.isArray(matrix.shard) ? matrix.shard : Array.from({length:8}, (_, index) => index + 1);
      names = [...shards, ...(matrix.include ?? []).map(entry => entry.shard)].map(shard => job.name.replace('${{ matrix.shard }}', shard));
    }
    const named = steps(job, sha).map(step =>
      step.name.startsWith('Planned browser shards · ') ? {...step, name:'Planned browser shards · 8/8/8'} : step);
    return names.map(name => ({name, steps:named}));
  });
}

// Database and route load jobs as their workflows name them; their only matrix is a literal shard list.
function staticJobs(file, sha) {
  return Object.values(workflow(file).jobs).flatMap(job =>
    (job.strategy?.matrix.shard ?? [null]).map(shard => ({name:job.name.replace('${{ matrix.shard }}', shard), steps:steps(job, sha)})));
}

export const suiteJobs = (file, sha) => file === 'e2e-live.yml' ? liveBrowserJobs(sha) : staticJobs(file, sha);

export const platformJobNames = ['Platform contracts and admission', 'Native image smoke test · amd64',
  'Native image smoke test · arm64', 'Publish signed platform artifacts', 'Image vulnerability scan',
  'Artifact signature rejection / Sign rejection fixture', 'Maintain image build cache',
  'Verify npm registry signatures and provenance', ...['ubuntu-24.04', 'ubuntu-24.04-arm'].flatMap(runner =>
    [1, 2].map(repetition => `Platform recovery · ${runner} · repetition ${repetition}`))];

export function suiteRunsFixture(sha, repository, firstId = 1) {
  const events = {'db-tests.yml':'push', 'e2e-live.yml':'schedule', 'route-load.yml':'workflow_dispatch'};
  const runs = {};
  const jobs = new Map();
  const nextId = () => firstId + jobs.size;
  function addRun(workflow, event) {
    const id = nextId();
    const run = {id, event, head_sha:sha, head_branch:'dev', head_repository:{full_name:repository},
      path:`.github/workflows/${workflow}`, run_attempt:1, status:'completed', conclusion:'success',
      html_url:`https://github.com/${repository}/actions/runs/${id}`};
    (runs[workflow] ??= []).unshift(run);
    const expected = workflow === 'e2e-live.yml' ? liveBrowserJobs(sha) : [{name:'build'}, {name:'tests'}];
    jobs.set(id, expected.map(job => ({...job, run_id:id, head_sha:sha, run_attempt:1,
      status:'completed', conclusion:'success'})));
    return run;
  }
  const callerName = suite => Object.values(workflow('nightly.yml').jobs).find(job => job.uses === `./.github/workflows/${suite}`).name;
  // A nightly caller run started at the dev tip; its suites checked out the candidate and its promotion is still running.
  function addCaller({candidate = sha, tip = 'c'.repeat(40), event = 'schedule'} = {}) {
    const {jobs:caller} = workflow('nightly.yml');
    const id = nextId();
    const run = {id, event, head_sha:tip, head_branch:'dev', head_repository:{full_name:repository},
      path:'.github/workflows/nightly.yml', run_attempt:1, status:'in_progress', conclusion:null,
      html_url:`https://github.com/${repository}/actions/runs/${id}`};
    (runs['nightly.yml'] ??= []).unshift(run);
    const entries = [
      {name:caller.candidate.name, steps:[{name:`Nightly candidate ${candidate}`, status:'completed', conclusion:'success'}]},
      ...Object.keys(events).flatMap(suite => suiteJobs(suite, candidate).map(job => ({...job, name:`${callerName(suite)} / ${job.name}`}))),
      {name:`${caller.promote.name} / Verify platform promotion proof`, status:'in_progress', conclusion:null},
    ];
    jobs.set(id, entries.map(job => ({status:'completed', conclusion:'success', ...job, run_id:id, head_sha:tip, run_attempt:1})));
    return run;
  }
  for (const [workflow, event] of Object.entries(events)) addRun(workflow, event);
  const requests = [];
  const github = {paginate:async (route, params) => {
    requests.push({route, params});
    return params.workflow_id ? runs[params.workflow_id] ?? [] : jobs.get(params.run_id);
  }};
  const [database] = runs['db-tests.yml'];
  const [liveBrowser] = runs['e2e-live.yml'];
  const [routeLoad] = runs['route-load.yml'];
  const testsJob = run => jobs.get(run.id).find(job => job.name === (run === liveBrowser ? 'Chromium journeys · 1' : 'tests'));
  const callerJobs = (run, suite) => jobs.get(run.id).filter(job => job.name.startsWith(`${callerName(suite)} / `));
  return {github, requests, runs, jobs, addRun, addCaller, callerName, callerJobs, database, liveBrowser, routeLoad, testsJob};
}
