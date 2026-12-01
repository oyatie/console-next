// SPDX-License-Identifier: LicenseRef-Proprietary
import {readFileSync} from 'node:fs';
import yaml from 'js-yaml';

const workflow = file => yaml.load(readFileSync(new URL(`../../../.github/workflows/${file}`, import.meta.url), 'utf8'));
const steps = job => job.steps.filter(step => step.name).map(step => ({name:step.name, status:'completed', conclusion:'success'}));

// Exercise the job and step names actually emitted by the workflows, independently of promotion policy.
function liveBrowserJobs() {
  const {jobs} = workflow('e2e-live.yml');
  return Object.values(jobs).flatMap(job => {
    let names = [job.name];
    if (job.strategy) {
      const matrix = job.strategy.matrix;
      const shards = Array.isArray(matrix.shard) ? matrix.shard : Array.from({length:8}, (_, index) => index + 1);
      names = [...shards, ...(matrix.include ?? []).map(entry => entry.shard)].map(shard => job.name.replace('${{ matrix.shard }}', shard));
    }
    const named = steps(job).map(step =>
      step.name.startsWith('Planned browser shards · ') ? {...step, name:'Planned browser shards · 8/8/8'} : step);
    return names.map(name => ({name, steps:named}));
  });
}

// Database and route load jobs as their workflows name them; their only matrix is a literal shard list.
function staticJobs(file) {
  return Object.values(workflow(file).jobs).flatMap(job =>
    (job.strategy?.matrix.shard ?? [null]).map(shard => ({name:job.name.replace('${{ matrix.shard }}', shard), steps:steps(job)})));
}

const suiteJobs = file => file === 'e2e-live.yml' ? liveBrowserJobs() : staticJobs(file);

export const platformJobNames = ['Platform contracts and admission', 'Native image smoke test · amd64',
  'Native image smoke test · arm64', 'Publish signed platform artifacts', 'Image vulnerability scan',
  'Artifact signature rejection / Sign rejection fixture', 'Maintain image build cache',
  'Verify npm registry signatures and provenance', ...['ubuntu-24.04', 'ubuntu-24.04-arm'].flatMap(runner =>
    [1, 2].map(repetition => `Platform recovery · ${runner} · repetition ${repetition}`))];

const suites = ['db-tests.yml', 'e2e-live.yml', 'route-load.yml'];
export const callerName = suite => Object.values(workflow('nightly.yml').jobs).find(job => job.uses === `./.github/workflows/${suite}`).name;

// By default the candidate has a green database push run, green dispatches of the other two suites (which never count
// on their own) and one scheduled nightly run that skipped the database suite and proved the other two.
export function suiteRunsFixture(sha, repository, firstId = 1) {
  const runs = {};
  const jobs = new Map();
  const nextId = () => firstId + jobs.size;
  const newRun = (workflow, event) => {
    const id = nextId();
    const run = {id, event, head_sha:sha, head_branch:'dev', head_repository:{full_name:repository},
      path:`.github/workflows/${workflow}`, run_attempt:1, status:'completed', conclusion:'success',
      html_url:`https://github.com/${repository}/actions/runs/${id}`};
    (runs[workflow] ??= []).unshift(run);
    return run;
  };
  function addRun(workflow, event) {
    const run = newRun(workflow, event);
    jobs.set(run.id, suiteJobs(workflow).map(job => ({...job, run_id:run.id, head_sha:sha, run_attempt:1,
      status:'completed', conclusion:'success'})));
    return run;
  }
  // A completed nightly run at the candidate; each suite it does not run leaves one skipped calling job.
  function addCaller({skip = []} = {}) {
    const run = newRun('nightly.yml', 'schedule');
    const entries = [
      {name:workflow('nightly.yml').jobs.candidate.name, steps:[]},
      ...suites.flatMap(suite => skip.includes(suite) ? [{name:callerName(suite), conclusion:'skipped'}]
        : suiteJobs(suite).map(job => ({...job, name:`${callerName(suite)} / ${job.name}`}))),
    ];
    jobs.set(run.id, entries.map(job => ({status:'completed', conclusion:'success', ...job, run_id:run.id, head_sha:sha, run_attempt:1})));
    return run;
  }
  const database = addRun('db-tests.yml', 'push');
  const liveBrowser = addRun('e2e-live.yml', 'workflow_dispatch');
  const routeLoad = addRun('route-load.yml', 'workflow_dispatch');
  const caller = addCaller({skip:['db-tests.yml']});
  const requests = [];
  const github = {paginate:async (route, params) => {
    requests.push({route, params});
    // Like the workflow listing, the repository listing leaves the commit check to the gate.
    if (route === 'GET /repos/{owner}/{repo}/actions/runs') return Object.values(runs).flat();
    // Branch and event filters drop runs on the server, as the workflow listing does.
    return params.workflow_id ? (runs[params.workflow_id] ?? []).filter(run =>
      (!params.branch || run.head_branch === params.branch) && (!params.event || run.event === params.event))
      : jobs.get(params.run_id);
  }};
  const testsJob = run => jobs.get(run.id).find(job => job.name === {'.github/workflows/db-tests.yml':'Database tests · shard 1',
    '.github/workflows/e2e-live.yml':'Chromium journeys · 1', '.github/workflows/route-load.yml':'Route load performance budgets'}[run.path]);
  const callerJobs = (run, suite) => jobs.get(run.id).filter(job => job.name.startsWith(`${callerName(suite)} / `));
  return {github, requests, runs, jobs, addRun, addCaller, callerJobs, database, liveBrowser, routeLoad, caller, testsJob};
}
