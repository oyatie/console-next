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
  // A re-run's later jobs never count as the run's wait; dependency updates share one row.
  assert.deepEqual(Object.fromEntries(waits), {'Platform validation and images':[60], ci:[1], 'Dependency updates':[0], 'Nightly production candidate':[0]});
  // Shards and repetitions share a row; a job that never took a runner has no queue time.
  assert.deepEqual(Object.fromEntries(queues), {
    'Platform validation and images / Platform contracts and admission':[20],
    'Platform validation and images / Native image smoke test · amd64':[50],
    'Platform validation and images / Platform recovery · ubuntu-24.04 · repetition N':[5, 15],
    'ci / Backend release code gates':[10, 2],
    'Dependency updates / Dependabot':[6],
    'Nightly production candidate / Plan the nightly production candidate':[1],
    'Nightly production candidate / Nightly browser journeys / Chromium journeys · N':[60, 10],
    'Nightly production candidate / Nightly browser journeys / Firefox UI states · shard N':[5],
  });
  const text = report({waits, queues}, runs, 2, now);
  assert.match(text, /^Dev runs created 2026-12-01 to 2026-12-02 UTC: 4 runs, 11 jobs that took a runner\.$/m);
  // Rows sort by their 90th percentile, longest first, in whole minutes.
  assert.match(text, /^Platform validation and images\s+1\s+60\s+60\s+60$/m);
  assert.match(text, /^Nightly production candidate \/ Nightly browser journeys \/ Chromium journeys · N\s+2\s+10\s+60\s+60$/m);
  const rows = text.split('\n').filter(line => line.startsWith('Platform validation and images / ')).map(line => line.split(/\s{2,}/)[0]);
  assert.deepEqual(rows, ['Platform validation and images / Native image smoke test · amd64',
    'Platform validation and images / Platform contracts and admission',
    'Platform validation and images / Platform recovery · ubuntu-24.04 · repetition N']);
});

test('a day with more runs than one listing returns refuses rather than undercounting', () => {
  const truncated = route => route.includes('created=2026-12-02') ? [{total_count:1001, workflow_runs:[]}] : api(route);
  assert.throws(() => collect(truncated, 'example/console', 2, now), /2026-12-02: listed 0 of 1001 runs/);
});
