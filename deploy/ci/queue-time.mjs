// SPDX-License-Identifier: LicenseRef-Proprietary
// How long dev runs waited, read from the Actions API: per workflow, from a run's creation to its first job's creation
// (its concurrency queue), and per job, from its creation to its start (the runner queue). It only reads.
//   node deploy/ci/queue-time.mjs [days, default 30]   (needs `gh` signed in; GITHUB_REPOSITORY overrides the repository)
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import policy from '../../.github/release-admission-policy.json' with {type:'json'};

const day = 24 * 60 * 60 * 1000;
const minutes = (from, to) => (Date.parse(to) - Date.parse(from)) / 60000;
const date = time => new Date(time).toISOString().slice(0, 10);
// Shards, repetitions and other numbered matrix rows of one job share a row, as do jobs named for a commit.
const jobName = name => name.replace(/ · (shard |repetition )?\d+(?= ·|$)/g, ' · $1N').replace(/ · [0-9a-f]{40}(?= ·|$)/g, ' · <commit>');
// The workflow file, since a run's name can carry the run that woke it.
const workflowName = run => run.path.split('/').at(-1);

// Every dev run created in the last `days` UTC days with the jobs of all its attempts. `api(route)` answers with every page.
export function collect(api, repository, days, now) {
  const runs = [];
  for (let back = 0; back < days; back++) {
    const created = date(now - back * day);
    // One day at a time, since one listing returns at most 1,000 runs.
    const pages = api(`repos/${repository}/actions/runs?branch=dev&created=${created}&per_page=100`);
    const listed = pages.flatMap(page => page.workflow_runs);
    if (listed.length < (pages[0]?.total_count ?? 0)) throw new Error(`${created}: listed ${listed.length} of ${pages[0].total_count} runs`);
    // A skipped run started no job.
    for (const run of listed.filter(run => run.conclusion !== 'skipped')) {
      runs.push({run, jobs:api(`repos/${repository}/actions/runs/${run.id}/jobs?filter=all&per_page=100`).flatMap(page => page.jobs)});
    }
  }
  return runs;
}

// Minutes waited, by workflow (`waits`) and by workflow and job (`queues`). A job that never took a runner has no queue time,
// and a re-run's jobs, created later, never count as its run's wait.
export function queueTimes(runs) {
  const waits = new Map(), queues = new Map();
  const add = (map, key, value) => map.set(key, [...map.get(key) ?? [], value]);
  for (const {run, jobs} of runs) {
    const first = jobs.filter(job => job.run_attempt === 1).map(job => job.created_at).sort()[0];
    if (first) add(waits, workflowName(run), minutes(run.created_at, first));
    for (const job of jobs.filter(job => job.runner_name && job.started_at)) {
      add(queues, `${workflowName(run)} / ${jobName(job.name)}`, minutes(job.created_at, job.started_at));
    }
  }
  return {waits, queues};
}

const rank = (sorted, share) => sorted[Math.max(0, Math.ceil(share * sorted.length) - 1)];

function table(title, label, unit, map) {
  const rows = [...map].map(([name, values]) => {
    const sorted = values.toSorted((a, b) => a - b);
    return [name, sorted.length, rank(sorted, 0.5), rank(sorted, 0.9), sorted.at(-1)];
  }).sort((a, b) => b[3] - a[3] || b[4] - a[4] || a[0].localeCompare(b[0]));
  const width = Math.max(label.length, ...rows.map(([name]) => name.length));
  const line = ([name, ...numbers]) => [name.padEnd(width), ...numbers.map(value =>
    String(typeof value === 'number' ? Math.round(value) : value).padStart(6))].join('  ');
  return [title, line([label, unit, 'median', 'p90', 'max']), ...rows.map(line)].join('\n');
}

export function report({waits, queues}, runs, days, now) {
  const jobs = runs.flatMap(({jobs}) => jobs).filter(job => job.runner_name && job.started_at).length;
  return [`Dev runs created ${date(now - (days - 1) * day)} to ${date(now)} UTC: ${runs.length} runs, ${jobs} jobs that took a runner.`,
    table('Minutes from a run\'s creation to its first job (its concurrency queue)', 'workflow', 'runs', waits),
    table('Minutes from a job\'s creation to its start (the runner queue)', 'workflow / job', 'jobs', queues)].join('\n\n');
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const days = Number(process.argv[2] ?? 30);
  if (!Number.isSafeInteger(days) || days < 1) throw new Error('usage: node deploy/ci/queue-time.mjs [days]');
  const repository = process.env.GITHUB_REPOSITORY ?? policy.repository;
  const api = route => JSON.parse(execFileSync('gh', ['api', '--paginate', '--slurp', route], {encoding:'utf8', maxBuffer:256 * 1024 * 1024}));
  const now = Date.now();
  const runs = collect(api, repository, days, now);
  console.log(report(queueTimes(runs), runs, days, now));
}
