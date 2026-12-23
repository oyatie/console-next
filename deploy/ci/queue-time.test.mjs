// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const {collect, queueTimes, report} = await import(pathToFileURL(join(root, 'deploy/ci/queue-time.mjs')));
const pages = JSON.parse(readFileSync(join(root, 'deploy/ci/fixtures/queue-time.json'), 'utf8'));
const api = route => pages[route] ?? assert.fail(`unexpected read ${route}`);
const now = Date.parse('2026-12-02T12:00:00Z');

test('a run waits from its creation to its first job, and each job from its creation to its start', () => {
  const read = [];
  const runs = collect(route => { read.push(route); return api(route); }, 'example/console', 2, now);
  // One listing a day, newest first; a skipped run started no job and is not read.
  assert.deepEqual(read.filter(route => route.includes('created=')).map(route => route.match(/created=([\d-]+)/)[1]), ['2026-12-02', '2026-12-01']);
  assert.equal(read.some(route => route.includes('/runs/12/')), false);
  const {waits, queues} = queueTimes(runs);
  // Rows name the workflow file, since a run's name can carry the run that woke it; a re-run's later jobs never count as
  // the run's wait.
  assert.deepEqual(Object.fromEntries(waits), {'platform.yml':[60], 'ci.yml':[1], 'dependabot-updates':[0], 'nightly.yml':[0], 'promote.yml':[1]});
  // Shards, repetitions and commits in a job's name share a row; a job that never took a runner has no queue time.
  assert.deepEqual(Object.fromEntries(queues), {
    'platform.yml / Platform contracts and admission':[20],
    'platform.yml / Native image smoke test · amd64':[50],
    'platform.yml / Platform recovery · ubuntu-24.04 · repetition N':[5, 15],
    'ci.yml / Backend release code gates':[10, 2],
    'dependabot-updates / Dependabot':[6],
    'nightly.yml / Plan the nightly production candidate':[1],
    'nightly.yml / Nightly browser journeys / Chromium journeys · N':[60, 10],
    'nightly.yml / Nightly browser journeys / Firefox UI states · shard N':[5],
    'promote.yml / Attest merged change · <commit>':[3],
  });
  const text = report({waits, queues}, runs, 2, now);
  assert.match(text, /^Dev runs created 2026-12-01 to 2026-12-02 UTC: 5 runs, 12 jobs that took a runner\.$/m);
  // Rows sort by their 90th percentile, longest first, in whole minutes.
  assert.match(text, /^platform\.yml\s+1\s+60\s+60\s+60$/m);
  assert.match(text, /^nightly\.yml \/ Nightly browser journeys \/ Chromium journeys · N\s+2\s+10\s+60\s+60$/m);
  const rows = text.split('\n').filter(line => line.startsWith('platform.yml / ')).map(line => line.split(/\s{2,}/)[0]);
  assert.deepEqual(rows, ['platform.yml / Native image smoke test · amd64', 'platform.yml / Platform contracts and admission',
    'platform.yml / Platform recovery · ubuntu-24.04 · repetition N']);
});

test('a day with more runs than one listing returns refuses rather than undercounting', () => {
  const truncated = route => route.includes('created=2026-12-02') ? [{total_count:1001, workflow_runs:[]}] : api(route);
  assert.throws(() => collect(truncated, 'example/console', 2, now), /2026-12-02: listed 0 of 1001 runs/);
});
