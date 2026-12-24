// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { after, test } from 'node:test';
import { runInNewContext } from 'node:vm';
import { dump, load } from 'js-yaml';
import { callerName, platformJobNames, rendered, suiteRunsFixture } from './fixtures/suite-runs.mjs';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const workflow = load(readFileSync(join(root, '.github/workflows/promote.yml'), 'utf8'));
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
const api = () => import(pathToFileURL(join(root, 'deploy/ci/promote.mjs')));
const historyRoot = mkdtempSync(join(tmpdir(), 'promotion-history-'));
after(() => rmSync(historyRoot, {recursive:true, force:true}));
const git = (...args) => execFileSync('git', args, {cwd:historyRoot, encoding:'utf8'}).trim();
git('init', '--quiet');
mkdirSync(join(historyRoot, '.github/workflows'), {recursive:true});
cpSync(join(root, '.github/workflows/platform.yml'), join(historyRoot, '.github/workflows/platform.yml'));
git('add', '.github/workflows/platform.yml');
// The suite gate reads the nightly calling jobs and suite inventories from the candidate tree.
for (const file of ['nightly.yml', 'db-tests.yml', 'e2e-live.yml', 'route-load.yml'])
  cpSync(join(root, '.github/workflows', file), join(historyRoot, '.github/workflows', file));
const commit = message => git('-c', 'user.name=ci', '-c', 'user.email=ci@example.invalid',
  'commit', '--quiet', '--allow-empty', '--no-gpg-sign', '-m', message);
commit('initial platform workflow');
// Production before an expand migration, production with it, and the candidate that adds its contract.
const beforeExpand = git('rev-parse', 'HEAD');
const migrations = join(historyRoot, 'backend/crates/platform/db/migrations');
mkdirSync(migrations, {recursive:true});
writeFileSync(join(migrations, '20261201000000000_expand.sql'), '-- migration-class: expand\nALTER TABLE sample ADD COLUMN code text;\n');
git('add', 'backend');
commit('expand');
const previous = git('rev-parse', 'HEAD');
writeFileSync(join(migrations, '20261202000000000_contract.sql'),
  '-- migration-class: contract — the previous column goes\n-- contract-of: 20261201000000000\nALTER TABLE sample DROP COLUMN id;\n');
git('add', 'backend');
commit('candidate');
const sha = git('rev-parse', 'HEAD');
const image = `example.invalid/console@sha256:${'a'.repeat(64)}`;
const repository = 'example/console';
const signatureAudit = 'Verify npm registry signatures and provenance';

function proof() {
  return {sha, repository, currentRevision:previous, gatesResult:'pass',
    run:{id:42, path:'.github/workflows/platform.yml', event:'push', head_branch:'dev',
      head_repository:{full_name:repository}, head_sha:sha, status:'completed', conclusion:'success', created_at:'2026-11-29T10:00:00Z'},
    jobs:platformJobNames.map((name, index) => ({id:index + 1, name, run_id:42, head_sha:sha, status:'completed', conclusion:'success'})),
  };
}

test('proof promotes preview for a dev push or a dispatch, and production only for a nightly run', async t => {
  const step = workflow.jobs.proof.steps.find(step => step.id === 'proof');
  const runProof = new AsyncFunction('github', 'core', 'process', step.with.script);
  const input = proof();
  input.run.run_attempt = 1;
  const nightly = {id:77, path:'.github/workflows/nightly.yml', event:'schedule', head_branch:'dev', head_repository:{full_name:repository},
    head_sha:sha, status:'completed', conclusion:'success', run_attempt:1};
  const nightlyJobs = ['Plan the nightly production candidate', `${callerName('route-load.yml')} / Route load performance budgets`]
    .map(name => ({name, run_id:77, head_sha:sha, run_attempt:1, status:'completed', conclusion:'success'}));
  const github = {rest:{actions:{
    getWorkflowRun:async ({run_id}) => ({data:run_id === nightly.id ? nightly : input.run}),
  }}, paginate:async (route, params) => route.endsWith('/runs') ? params.workflow_id === 'platform.yml' ? [input.run] : []
    : params.run_id === nightly.id ? nightlyJobs : input.jobs};
  const rows = ['preview', 'production'].map(environment => ({environment, target:'host', channel:`release-${environment}`}));
  const workspace = mkdtempSync(join(tmpdir(), 'promotion-proof-'));
  t.after(() => rmSync(workspace, {recursive:true, force:true}));
  cpSync(join(historyRoot, '.github'), join(workspace, '.github'), {recursive:true});
  for (const {environment, ...config} of rows) {
    const directory = join(workspace, 'deploy/clusters', environment);
    mkdirSync(directory, {recursive:true});
    writeFileSync(join(directory, 'platform.json'), JSON.stringify(config));
  }
  symlinkSync(join(root, 'deploy/ci'), join(workspace, 'deploy/ci'));
  // GitHub expressions read a missing property as null.
  const expression = value => value.replace(/^\$\{\{\s*|\s*\}\}$/g, '').replace(/\.(?=[a-z_])/g, '?.');
  const env = (github, inputs = {}) => Object.fromEntries(['PLATFORM_RUN_ID', 'NIGHTLY_RUN_ID'].map(key =>
    [key, String(runInNewContext(expression(step.env[key]), {github, inputs}) || '')]));
  const cwd = process.cwd();
  try {
    process.chdir(workspace);
    for (const [context, inputs, environment] of [
      [{event:{workflow_run:{event:'push', id:42}}}, {}, 'preview'],
      [{event:{}}, {platform_run_id:'42'}, 'preview'],
      // A nightly run dispatched on dev, which takes no input, or woken by a dev push platform run, proves its commit as a
      // scheduled one does.
      ...['schedule', 'workflow_dispatch', 'workflow_run'].map(event => [{event:{workflow_run:{event, id:77}}}, {}, 'production']),
    ]) {
      if (environment === 'production') nightly.event = context.event.workflow_run.event;
      rmSync('promotion-proof.json', {force:true});
      const outputs = {};
      await runProof(github, {setOutput:(key, value) => { outputs[key] = value; }}, {env:{
        GITHUB_WORKSPACE:workspace, GITHUB_REPOSITORY:repository, ...env(context, inputs),
      }});
      assert.deepEqual(outputs.matrix, {include:rows.filter(row => row.environment === environment)}, JSON.stringify(context));
      assert.equal(outputs.sha, sha);
      assert.equal(JSON.parse(readFileSync('promotion-proof.json')).sha, sha);
    }
    // A dispatch of promotion that names a dispatched nightly run reads it as a platform run, and refuses it.
    rmSync('promotion-proof.json', {force:true});
    await assert.rejects(runProof(github, {setOutput:() => assert.fail('no output')}, {env:{
      GITHUB_WORKSPACE:workspace, GITHUB_REPOSITORY:repository, ...env({event:{}}, {platform_run_id:'77'})}}), /PROMOTE_FORK/);
    assert.equal(existsSync('promotion-proof.json'), false);
    // A nightly run that shipped nothing leaves promotion nothing to publish, and it says why without failing. A green run
    // that called no suite, such as one that skipped or waited, is no fresh green.
    for (const [change, reason] of [
      [() => { nightly.conclusion = 'failure'; }, 'nightly run 77 is not green'],
      [() => { nightly.conclusion = 'success'; nightlyJobs.splice(1); }, 'nightly run 77 called no suite'],
    ]) {
      change();
      rmSync('promotion-proof.json', {force:true});
      const outputs = {}, notices = [], summaries = [];
      await runProof(github, {setOutput:(key, value) => { outputs[key] = value; }, notice:message => notices.push(message),
        summary:{addRaw:text => ({write:async () => { summaries.push(text); }})}},
      {env:{GITHUB_WORKSPACE:workspace, GITHUB_REPOSITORY:repository, ...env({event:{workflow_run:{event:'schedule', id:77}}})}});
      assert.deepEqual([outputs, notices, summaries], [{}, [`production not published: ${reason}`], [`production not published: ${reason}`]]);
      assert.equal(existsSync('promotion-proof.json'), false);
    }
  } finally { process.chdir(cwd); }
  // No dispatch input can select production.
  assert.deepEqual(Object.keys(workflow.on.workflow_dispatch.inputs), ['platform_run_id']);
  const nightlyName = load(readFileSync(join(root, '.github/workflows/nightly.yml'), 'utf8')).name;
  assert.deepEqual(workflow.on.workflow_run.workflows, ['Platform validation and images', nightlyName]);
});

test('proof runs on dev for a dispatch, a green platform push or a green nightly run in this repository', () => {
  // GitHub expressions read a missing property as null.
  const condition = workflow.jobs.proof.if.replace(/^\$\{\{\s*|\s*\}\}$/g, '').replace(/\.(?=[a-z_])/g, '?.');
  const [platform, nightly] = workflow.on.workflow_run.workflows;
  const push = {conclusion:'success', event:'push', name:platform, head_branch:'dev', head_repository:{full_name:repository}};
  const evaluate = github => Boolean(runInNewContext(condition, {github:{repository, ref:'refs/heads/dev', event:{}, ...github}}));
  assert.equal(evaluate({event_name:'workflow_dispatch'}), true);
  assert.equal(evaluate({event_name:'workflow_dispatch', ref:'refs/heads/feature'}), false);
  // A nightly run dispatched on dev, which takes no input, or woken there, wakes it as a scheduled one does.
  for (const run of [{}, {event:'schedule', name:nightly}, {event:'workflow_dispatch', name:nightly}, {event:'workflow_run', name:nightly}])
    assert.equal(evaluate({event_name:'workflow_run', event:{workflow_run:{...push, ...run}}}), true, JSON.stringify(run));
  // Neither the weekly platform schedule nor a platform dispatch wakes it, nor a nightly run dispatched off dev.
  for (const change of [{conclusion:'failure'}, {event:'pull_request'}, {event:'workflow_dispatch'}, {event:'schedule'}, {event:'workflow_run'}, {name:nightly},
    {event:'workflow_run', name:nightly, head_branch:'feature'}, {event:'workflow_run', name:nightly, conclusion:'failure'},
    {head_branch:'feature'}, {head_repository:{full_name:'fork/console'}}, {event:'workflow_dispatch', name:nightly, head_branch:'feature'},
    {event:'workflow_dispatch', name:nightly, head_repository:{full_name:'fork/console'}}, {event:'workflow_dispatch', name:nightly, conclusion:'failure'}])
    assert.equal(evaluate({event_name:'workflow_run', event:{workflow_run:{...push, ...change}}}), false, JSON.stringify(change));
  // Every other job, including the signing one, waits for a proof that named a commit.
  // Neither case nor a space before the parenthesis hides a status function.
  assert.doesNotMatch(workflow.jobs.publish.if, /\b(always|cancelled|failure|success)\s*\(/i);
  assert.equal(workflow.jobs.gates.needs, 'proof');
  const jobIf = (job, needs) => runInNewContext(expression(workflow.jobs[job].if), {needs, always:() => true});
  const expression = value => value.replace(/^\$\{\{\s*|\s*\}\}$/g, '');
  for (const sha of ['', 'a'.repeat(40)]) {
    const proof = {result:'success', outputs:{sha}};
    assert.equal(jobIf('gates', {proof}), Boolean(sha));
    assert.equal(jobIf('refused', {proof, gates:{result:'skipped', outputs:{}}}), Boolean(sha), 'a proof that named no commit is not a gate refusal');
    // With no status function in its condition, the signing job also needs proof and gates to have succeeded.
    for (const result of ['pass', 'fail', '', undefined]) {
      const gates = sha ? {result:'success', outputs:{result}} : {result:'skipped', outputs:{}};
      assert.equal(jobIf('publish', {proof, gates}), Boolean(sha) && result === 'pass', `publish for ${JSON.stringify({sha, result})}`);
    }
  }
  const upload = workflow.jobs.proof.steps.find(step => step.uses?.startsWith('actions/upload-artifact@'));
  assert.equal(upload.if, "steps.proof.outputs.sha != ''");
});

test('promotion is never callable, so its signing identity belongs to this repository alone', () => {
  assert.equal(Object.hasOwn(workflow.on, 'workflow_call'), false);
});

test('discovers channel and target from environment configuration, without promoting templates', async () => {
  const {discoverEnvironments} = await api();
  assert.deepEqual(discoverEnvironments(root), [
    {environment:'preview', target:'host', channel:'preview'},
    {environment:'production', target:'host', channel:'production'},
  ]);
});

test('discovery reads additional environment data and refuses unsafe or duplicate channels', async () => {
  const {discoverEnvironments} = await api();
  const dir = mkdtempSync(join(tmpdir(), 'promotion-config-'));
  try {
    const write = (name, config) => {
      const path = join(dir, 'deploy/clusters', name);
      mkdirSync(path, {recursive:true});
      writeFileSync(join(path, 'platform.json'), JSON.stringify(config));
    };
    write('example', {target:'host', channel:'candidate'});
    assert.deepEqual(discoverEnvironments(dir), [{environment:'example', target:'host', channel:'candidate'}]);
    for (const config of [
      {target:'host'}, {channel:'candidate'}, {target:'invalid', channel:'candidate'},
      {target:'host', channel:'../candidate'}, {target:'host', channel:'candidate-'+ 'a'.repeat(128)},
    ]) {
      write('example', config);
      assert.throws(() => discoverEnvironments(dir), /PROMOTE_ENVIRONMENT/);
    }
    write('example', {target:'host', channel:'candidate'});
    write('another', {target:'host', channel:'candidate'});
    assert.throws(() => discoverEnvironments(dir), /PROMOTE_ENVIRONMENT/);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

function render(environment, directory, cwd = root, revision = sha) {
  return spawnSync(process.execPath, ['deploy/ci/render.mjs', environment, image, directory], {
    cwd, encoding:'utf8', env:{...process.env, GITHUB_SHA:revision},
  });
}

for (const environment of ['preview', 'production']) test(`${environment}: host renders only the host-compatible revision`, () => {
  const dir = mkdtempSync(join(tmpdir(), 'promotion-host-'));
  try {
    const result = render(environment, dir);
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(readdirSync(dir), ['revision.json']);
    const revision = JSON.parse(readFileSync(join(dir, 'revision.json'), 'utf8'));
    assert.deepEqual(revision, {revision:sha, image, environment});
    const rule = '.revision | test("^[a-f0-9]{40}$")';
    assert.equal(spawnSync('jq', ['-e', rule, join(dir, 'revision.json')]).status, 0);
    assert.equal(spawnSync('jq', ['-e', '--arg', 'env', environment, '--arg', 'repo', image.split('@')[0],
      '.environment == $env and (.image | startswith($repo + "@sha256:")) and (.image | test("@sha256:[a-f0-9]{64}$"))',
      join(dir, 'revision.json')]).status, 0);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('renderer accepts a new environment directory and refuses unknown, traversal and symlink environments', () => {
  const dir = mkdtempSync(join(tmpdir(), 'promotion-render-'));
  try {
    cpSync(join(root, 'deploy'), join(dir, 'deploy'), {recursive:true});
    symlinkSync(join(root, 'node_modules'), join(dir, 'node_modules'));
    mkdirSync(join(dir, 'deploy/clusters/example'));
    writeFileSync(join(dir, 'deploy/clusters/example/platform.json'), JSON.stringify({target:'host', channel:'candidate'}));
    const result = render('example', join(dir, 'out'), dir);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(JSON.parse(readFileSync(join(dir, 'out/revision.json'))).environment, 'example');
    symlinkSync(join(dir, 'deploy/clusters/example'), join(dir, 'deploy/clusters/linked'));
    mkdirSync(join(dir, 'deploy/clusters/linked-config'));
    symlinkSync(join(dir, 'deploy/clusters/example/platform.json'), join(dir, 'deploy/clusters/linked-config/platform.json'));
    for (const environment of ['unknown', '../clusters/example', 'example/../example', 'linked', 'linked-config']) {
      const refused = render(environment, join(dir, 'refused'), dir);
      assert.notEqual(refused.status, 0);
      assert.match(refused.stderr, /PLAT_OVERLAY/);
      assert.equal(existsSync(join(dir, 'refused')), false);
    }
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('host rendering refuses an invalid revision and a directory containing a Kubernetes tree', () => {
  const dir = mkdtempSync(join(tmpdir(), 'promotion-clean-'));
  try {
    const result = render('preview', join(dir, 'out'), root, 'local');
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /PLAT_REVISION/);
    assert.equal(existsSync(join(dir, 'out')), false);
    mkdirSync(join(dir, 'app'));
    const stale = render('preview', dir);
    assert.notEqual(stale.status, 0);
    assert.match(stale.stderr, /PLAT_HOST_OUTPUT/);
    assert.equal(existsSync(join(dir, 'revision.json')), false);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('a newly configured Kubernetes environment uses the existing renderer', () => {
  const dir = mkdtempSync(join(tmpdir(), 'promotion-kubernetes-'));
  try {
    cpSync(join(root, 'deploy'), join(dir, 'deploy'), {recursive:true});
    symlinkSync(join(root, 'node_modules'), join(dir, 'node_modules'));
    cpSync(join(dir, 'deploy/clusters/template'), join(dir, 'deploy/clusters/example'), {recursive:true});
    const configFile = join(dir, 'deploy/clusters/example/platform.json');
    const config = JSON.parse(readFileSync(configFile));
    writeFileSync(configFile, JSON.stringify({...config, target:'kubernetes', channel:'candidate'}));
    const result = render('example', join(dir, 'out'), dir);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(JSON.parse(readFileSync(join(dir, 'out/revision.json'))).environment, 'example');
    for (const group of ['app', 'policies', 'database', 'platform', 'reconcile']) {
      assert.ok(existsSync(join(dir, 'out', group, 'resources.yaml')) ||
        existsSync(join(dir, 'out', group, 'kustomization.yaml')));
    }
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('green exact-SHA platform proof admits first, descendant and repeated promotions', async () => {
  const {assertPromotion} = await api();
  for (const currentRevision of [null, previous, sha]) {
    assert.doesNotThrow(() => assertPromotion({...proof(), currentRevision}, historyRoot));
  }
});

for (const conclusion of ['failure', 'skipped', 'cancelled', 'neutral', null]) {
  test(`PROMOTE_NOT_GREEN: refuses ${conclusion} cache maintenance evidence`, async () => {
    const {assertPromotion} = await api();
    const input = proof();
    const cleanup = input.jobs.find(job => job.name === 'Maintain image build cache');
    cleanup.status = conclusion === null ? 'in_progress' : 'completed';
    cleanup.conclusion = conclusion;
    assert.throws(() => assertPromotion(input, historyRoot), /PROMOTE_NOT_GREEN/);
  });
}

for (const conclusion of ['failure', 'skipped', 'cancelled', 'neutral', null]) {
  test(`PROMOTE_NOT_GREEN: refuses a ${conclusion} platform job`, async () => {
    const {assertPromotion} = await api();
    const input = proof();
    input.jobs[0].conclusion = conclusion;
    assert.throws(() => assertPromotion(input, historyRoot), /PROMOTE_NOT_GREEN/);
  });
}

for (const [reason, change] of [
  ['wrong workflow', input => { input.run.path = '.github/workflows/other.yml'; }],
  ['wrong SHA', input => { input.run.head_sha = previous; }],
  ['red run', input => { input.run.conclusion = 'failure'; }],
  ['pending run', input => { input.run.status = 'in_progress'; }],
  ['empty jobs', input => { input.jobs = []; }],
  ['missing npm signature audit', input => { input.jobs = input.jobs.filter(job => job.name !== signatureAudit); }],
  ['missing publish job', input => { input.jobs = input.jobs.filter(job => job.name !== 'Publish signed platform artifacts'); }],
  ['legacy display name', input => { input.jobs[0].name = 'validate'; }],
  ['duplicate display name', input => { input.jobs.push({...input.jobs[0], id:100}); }],
  ['missing cache maintenance job', input => { input.jobs = input.jobs.filter(job => job.name !== 'Maintain image build cache'); }],
  ['wrong cache maintenance SHA', input => { input.jobs.find(job => job.name === 'Maintain image build cache').head_sha = previous; }],
  ['wrong cache maintenance run', input => { input.jobs.find(job => job.name === 'Maintain image build cache').run_id = 41; }],
  ['missing native build', input => { input.jobs.splice(1, 1); }],
  ['missing exit test', input => { input.jobs.pop(); }],
  ['duplicate exit test', input => { input.jobs.push({...input.jobs.at(-1), id:100}); }],
  ['duplicate job ID', input => { input.jobs[0].id = input.jobs[1].id; }],
  ['wrong job SHA', input => { input.jobs[0].head_sha = previous; }],
  ['wrong run ID', input => { input.jobs[0].run_id = 41; }],
  ['pending job', input => { input.jobs[0].status = 'in_progress'; }],
  ['missing job name', input => { delete input.jobs[0].name; }],
]) test(`PROMOTE_NOT_GREEN: refuses ${reason}`, async () => {
  const {assertPromotion} = await api();
  const input = proof();
  change(input);
  assert.throws(() => assertPromotion(input, historyRoot), /PROMOTE_NOT_GREEN/);
});

for (const [reason, change] of [
  ['fork', input => { input.run.head_repository.full_name = 'fork/console'; }],
  ['non-push', input => { input.run.event = 'pull_request'; }],
  ['non-dev', input => { input.run.head_branch = 'feature'; }],
  ['a branch whose name contains dev', input => { input.run.head_branch = 'dev-hotfix'; }],
  ['missing repository', input => { delete input.run.head_repository; }],
  ['missing both repositories', input => { delete input.repository; delete input.run.head_repository; }],
]) test(`PROMOTE_FORK: refuses ${reason}`, async () => {
  const {assertPromotion} = await api();
  const input = proof();
  change(input);
  assert.throws(() => assertPromotion(input, historyRoot), /PROMOTE_FORK/);
});

for (const gatesResult of ['fail', 'skipped', '', undefined]) test(`PROMOTE_GATES: refuses ${gatesResult}`, async () => {
  const {assertPromotion} = await api();
  assert.throws(() => assertPromotion({...proof(), gatesResult}, historyRoot), /PROMOTE_GATES/);
});

test('PROMOTE_NOT_GREEN: refuses matrix policies whose proof inventory is unsupported', async () => {
  const {assertPromotion} = await api();
  const dir = mkdtempSync(join(tmpdir(), 'promotion-matrix-'));
  try {
    mkdirSync(join(dir, '.github/workflows'), {recursive:true});
    const source = readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8');
    const rows = ['ubuntu-24.04', 'ubuntu-24.04-arm'].flatMap(runner =>
      [1, 2].map(repetition => `          - {runner: ${runner}, repetition: ${repetition}}`));
    for (const policy of ['exclude: []', `include:\n${rows.join('\n')}`]) {
      const config = source.replace('runner: [ubuntu-24.04, ubuntu-24.04-arm]',
        `${policy}\n        runner: [ubuntu-24.04, ubuntu-24.04-arm]`);
      assert.notEqual(config, source);
      writeFileSync(join(dir, '.github/workflows/platform.yml'), config);
      assert.throws(() => assertPromotion({...proof(), currentRevision:null}, dir), /PROMOTE_NOT_GREEN/);
    }
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('PROMOTE_NOT_GREEN: refuses unknown expressions and malformed event matrix axes', async () => {
  const {assertPromotion} = await api();
  const dir = mkdtempSync(join(tmpdir(), 'promotion-event-matrix-'));
  try {
    mkdirSync(join(dir, '.github/workflows'), {recursive:true});
    const source = readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8');
    for (const expression of [
      "${{ github.event_name }}",
      "${{ fromJSON(github.event_name == 'schedule' && '[1, 2]' || 'null') }}",
      "${{ fromJSON(github.event_name == 'schedule' && '[1, 2]' || '[ ]') }}",
    ]) {
      const config = source.replace(/repetition: .*/, `repetition: ${expression}`);
      assert.notEqual(config, source);
      writeFileSync(join(dir, '.github/workflows/platform.yml'), config);
      const input = {...proof(), currentRevision:null};
      input.jobs = input.jobs.filter(job => !job.name.startsWith('Platform recovery · '));
      assert.throws(() => assertPromotion(input, dir), /PROMOTE_NOT_GREEN/);
    }
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

for (const [name, message] of [
  [undefined, /missing display name/],
  ['Native image smoke test', /ambiguous matrix display names/],
  ['Native image smoke test · ${{ github.sha }}', /unsupported job name expression/],
  ['Native image smoke test · ${{ matrix.unknown }}', /unsupported job name expression/],
]) test(`PROMOTE_NOT_GREEN: refuses unsupported matrix display name ${name}`, async () => {
  const {assertPromotion} = await api();
  const dir = mkdtempSync(join(tmpdir(), 'promotion-name-'));
  try {
    mkdirSync(join(dir, '.github/workflows'), {recursive:true});
    const workflow = load(readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8'));
    workflow.jobs.build.name = name;
    writeFileSync(join(dir, '.github/workflows/platform.yml'), dump(workflow));
    assert.throws(() => assertPromotion({...proof(), currentRevision:null}, dir), message);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('promotion accepts the platform summary only when it ran green on the dev push', async () => {
  const {assertPromotion} = await api();
  const summary = input => input.jobs.find(job => job.name === 'platform-ok');
  assert.ok(summary(proof()));
  assert.doesNotThrow(() => assertPromotion(proof(), historyRoot));
  for (const conclusion of ['failure', 'skipped', 'cancelled']) {
    const input = proof();
    summary(input).conclusion = conclusion;
    assert.throws(() => assertPromotion(input, historyRoot), /PROMOTE_NOT_GREEN/, conclusion);
  }
  const input = proof();
  input.jobs = input.jobs.filter(job => job.name !== 'platform-ok');
  assert.throws(() => assertPromotion(input, historyRoot), /PROMOTE_NOT_GREEN: missing platform-ok/);
});

test('PROMOTE_NOT_GREEN: refuses expressions in non-matrix display names', async () => {
  const {assertPromotion} = await api();
  const dir = mkdtempSync(join(tmpdir(), 'promotion-name-'));
  try {
    mkdirSync(join(dir, '.github/workflows'), {recursive:true});
    const source = readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8');
    writeFileSync(join(dir, '.github/workflows/platform.yml'), source.replace('name: Platform contracts and admission', 'name: Platform contracts · ${{ github.sha }}'));
    assert.throws(() => assertPromotion({...proof(), currentRevision:null}, dir), /unsupported job name expression/);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('PROMOTE_NOT_DESCENDANT: refuses moving a channel backwards or accepting unknown history', async () => {
  const {assertPromotion} = await api();
  const input = proof();
  input.sha = previous;
  input.run.head_sha = previous;
  input.jobs.forEach(job => { job.head_sha = previous; });
  input.currentRevision = sha;
  assert.throws(() => assertPromotion(input, historyRoot), /PROMOTE_NOT_DESCENDANT/);
  for (const currentRevision of [undefined, '', 'local', '0'.repeat(40), 'f'.repeat(40)]) {
    assert.throws(() => assertPromotion({...proof(), currentRevision}, historyRoot), /PROMOTE_NOT_DESCENDANT/);
  }
});

test('PROMOTE_NOT_DESCENDANT: caller must use fetch-depth: 0 for channel ancestry', async () => {
  const {assertPromotion} = await api();
  const dir = mkdtempSync(join(tmpdir(), 'promotion-shallow-'));
  try {
    execFileSync('git', ['clone', '--quiet', '--depth', '1', pathToFileURL(historyRoot).href, dir]);
    assert.equal(execFileSync('git', ['rev-parse', '--is-shallow-repository'], {cwd:dir, encoding:'utf8'}).trim(), 'true');
    for (const currentRevision of [sha, previous]) {
      assert.throws(() => assertPromotion({...proof(), currentRevision}, dir), /PROMOTE_NOT_DESCENDANT:.*fetch-depth: 0/);
    }
    assert.doesNotThrow(() => assertPromotion({...proof(), currentRevision:null}, dir));
    execFileSync('git', ['fetch', '--quiet', '--unshallow'], {cwd:dir});
    for (const currentRevision of [previous, sha]) {
      assert.doesNotThrow(() => assertPromotion({...proof(), currentRevision}, dir));
    }
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

const runUrl = 'https://github.com/example/console/actions/runs/200/attempts/1';
const predicate = () => ({inputs:{backend:sha, web:sha},
  gates:['code-gates', 'api-compat', 'sbom', 'scan', 'smoke', 'codeql'].map(name => ({name, result:'pass'})),
  runner:{kind:'gha', url:runUrl}, approver:null, bake:'normal'});

for (const reason of ['missing', 'failed', 'missing gate', 'duplicate gate', 'unknown gate', 'wrong SHA', 'wrong run', 'wrong runner', 'invalid bake', 'missing run']) {
  test(`PROMOTE_GATES: publisher refuses ${reason} predicate`, async () => {
    const {validatePredicate} = await api();
    const value = predicate();
    if (reason === 'failed') value.gates[0].result = 'fail';
    if (reason === 'missing gate') value.gates.pop();
    if (reason === 'duplicate gate') value.gates[0] = value.gates[1];
    if (reason === 'unknown gate') value.gates[0].name = 'unconfigured';
    if (reason === 'wrong SHA') value.inputs.web = previous;
    if (reason === 'wrong run') value.runner.url += '0';
    if (reason === 'wrong runner') value.runner.kind = 'local';
    if (reason === 'invalid bake') value.bake = 'none';
    if (reason === 'missing run') delete value.runner.url;
    assert.throws(() => validatePredicate(reason === 'missing' ? undefined : value, sha, runUrl), /PROMOTE_GATES/);
  });
}

test('platform collector paginates only the selected run attempt and refuses a red run', async () => {
  const {collectPlatformProof} = await api();
  const input = proof();
  input.run.run_attempt = 3;
  const github = {rest:{actions:{getWorkflowRun:async params => {
    assert.deepEqual(params, {owner:'example', repo:'console', run_id:42});
    return {data:input.run};
  }}}, paginate:async (route, params) => {
    assert.match(route, /attempts\/\{attempt_number\}\/jobs$/);
    assert.equal(params.attempt_number, 3);
    assert.equal(params.per_page, 100);
    return input.jobs;
  }};
  const result = await collectPlatformProof(github, repository, 42, historyRoot);
  assert.equal(result.sha, sha);
  assert.deepEqual(result.jobs, input.jobs);
  input.run.run_attempt = 0;
  await assert.rejects(() => collectPlatformProof(github, repository, 42, historyRoot), /PROMOTE_NOT_GREEN/);
  input.run.run_attempt = 3;
  input.run.id = 99;
  input.jobs.forEach(job => { job.run_id = 99; });
  await assert.rejects(() => collectPlatformProof(github, repository, 42, historyRoot), /PROMOTE_NOT_GREEN/);
  input.run.id = 42;
  input.jobs.forEach(job => { job.run_id = 42; });
  input.jobs[0].conclusion = 'failure';
  await assert.rejects(() => collectPlatformProof(github, repository, 42, historyRoot), /PROMOTE_NOT_GREEN/);
});

// The suite evidence at the candidate, beside its green first-attempt dev push platform run.
function candidateEvidence() {
  const suites = suiteRunsFixture(sha, repository);
  const {run, jobs} = proof();
  const platform = {...run, run_attempt:1};
  suites.runs['platform.yml'] = [platform];
  const {paginate} = suites.github;
  suites.github.paginate = async (route, params) => params.run_id === platform.id ? jobs : paginate(route, params);
  suites.github.rest = {actions:{getWorkflowRun:async ({run_id}) => ({data:suites.runs['platform.yml'].find(run => run.id === run_id)})}};
  return suites;
}

const acceptedRuns = [{workflow:'db-tests.yml', id:1, run_attempt:1}, {workflow:'e2e-live.yml', id:4, run_attempt:1},
  {workflow:'route-load.yml', id:4, run_attempt:1}];

async function publishingFixture(options = {}) {
  const {environmentPredicate, publishEnvironment} = await api();
  assert.equal(typeof publishEnvironment, 'function', 'publisher must be available');
  const directory = mkdtempSync(join(tmpdir(), 'promotion-publish-'));
  const calls = [];
  let pushed = Boolean(options.existing);
  let signed = pushed && !options.unsignedImmutable;
  let attested = signed;
  const deploy = `ghcr.io/${repository}/console-deploy`;
  const digests = {shadow:`sha256:${'b'.repeat(64)}`, current:`sha256:${'c'.repeat(64)}`, artifact:`sha256:${'d'.repeat(64)}`};
  const image = `ghcr.io/${repository}/console@sha256:${'a'.repeat(64)}`;
  const environment = options.environment ?? 'production';
  const envConfig = join(historyRoot, 'deploy/clusters', environment);
  mkdirSync(envConfig, {recursive:true});
  writeFileSync(join(envConfig, 'platform.json'), JSON.stringify({target:'host', channel:environment}));
  let attestedPredicate;
  const execute = (bin, args, toolOptions) => {
    calls.push([bin, ...args]);
    if (bin === 'buildx') {
      const tag = args[2].split(':').at(-1);
      if (tag.startsWith(`${environment}-rolled-back-`)) {
        if (options.markerError) throw Object.assign(new Error('registry unavailable'), {stderr:'UNAUTHORIZED'});
        if (tag === `${environment}-rolled-back-${options.rolledBack}`) return JSON.stringify({digest:digests.current});
        throw Object.assign(new Error('absent'), {stderr:'MANIFEST_UNKNOWN'});
      }
      const kind = tag === `shadow-${sha}` || tag === 'shadow' ? 'shadow' : tag === environment ? 'current' : 'artifact';
      if (tag === 'shadow' && options.shadowMoved) throw new Error('mutable shadow moved to a newer build');
      if ((options.registryError || options.unrelated404) && kind === 'current') throw Object.assign(new Error('registry unavailable'), {stderr:options.unrelated404 ? '404 route not found' : 'UNAUTHORIZED'});
      if (kind === 'current' && !options.current || kind === 'artifact' && !pushed) {
        throw Object.assign(new Error('absent'), {stderr:options.buildxAbsent ? `ERROR: ${deploy}:${tag}: not found\n` : 'MANIFEST_UNKNOWN'});
      }
      return JSON.stringify({digest:options.badDigest ? 'sha256:invalid' : digests[kind]});
    }
    if (bin === 'cosign') {
      // A queued failure for this subcommand, as cosign reports a Sigstore or registry error, before any other answer.
      const fault = options.faults?.[args[0]]?.shift();
      if (fault) throw fault;
      const ref = args.at(-1);
      if (options.unsignedCurrent && ref.endsWith(digests.current)) throw new Error('no signatures found');
      if (options.unsigned && ref.endsWith(digests.shadow)) throw new Error('no signatures found');
      if (options.wrongIdentity && ref.endsWith(digests.shadow)) throw new Error('certificate identity mismatch');
      if (options.signFailure && args[0] === 'sign') throw new Error('OIDC unavailable');
      if (options.attestFailure && args[0] === 'attest') throw new Error('attestation upload failed');
      if (args[0] === 'sign') signed = true;
      if (args[0] === 'attest') {
        attested = true;
        attestedPredicate = JSON.parse(readFileSync(args[args.indexOf('--predicate') + 1], 'utf8'));
      }
      if (options.postSignIdentity && signed && args[0] === 'verify' &&
        ref.endsWith(digests.artifact) && args.some(a => a.includes('promote.yml'))) {
        throw new Error('certificate identity mismatch');
      }
      if (args[0] === 'verify' && ref.endsWith(digests.artifact) &&
        (args.some(a => a.includes('platform.yml')) || !signed)) {
        throw new Error(signed ? 'no matching attestations: no matching CertificateIdentity found' : 'no signatures found');
      }
      if (args[0] === 'verify-attestation') {
        if (options.missingAttestation || !attested) throw new Error('no attestations found');
        if (options.emptyAttestation) return '[]';
        if (options.malformedAttestation) return '{}';
        // What this attempt attested, or what an earlier attempt attested for the environment.
        const value = structuredClone(attestedPredicate ?? environmentPredicate(predicate(), environment, acceptedRuns));
        if (options.failedAttestation) value.gates[0].result = 'fail';
        if (options.staleAttestation) value.runner.url = value.runner.url.replace(/runs\/\d+/, 'runs/999901');
        if (options.wrongAttestationRepo) value.runner.url = value.runner.url.replace('/example/console/', '/other/console/');
        return JSON.stringify({payload:Buffer.from(JSON.stringify({
          predicateType:options.wrongType ? 'other' : 'https://cosskorea.com/attestations/console-gates/v1',
          subject:[{digest:{sha256:options.wrongSubject ? 'e'.repeat(64) : ref.split(':').at(-1)}}], predicate:value,
        })).toString('base64')});
      }
      return '[]';
    }
    if (bin === 'flux' && args[0] === 'pull') {
      const output = args.find(arg => arg.startsWith('--output=')).slice(9);
      const current = args[2].endsWith(digests.current);
      writeFileSync(join(output, 'revision.json'), JSON.stringify({
        revision:current ? options.current : options.immutableSha && args[2].endsWith(digests.artifact) ? previous : options.shadowSha ?? sha,
        image:options.invalidImage ? image.replace('/console@', '/other@') : image,
        environment:options.invalidEnvironment ? 'other' : current || args[2].endsWith(digests.artifact) ? environment : 'exit-test',
      }));
      writeFileSync(join(output, 'image-sbom.json'), JSON.stringify({spdxVersion:'SPDX-2.3'}));
      if (args[2].endsWith(digests.artifact)) {
        if (options.differentImage) {
          const file = join(output, 'revision.json');
          const revision = JSON.parse(readFileSync(file));
          writeFileSync(file, JSON.stringify({...revision, image:image.replace('a'.repeat(64), 'e'.repeat(64))}));
        }
        if (options.differentSbom) writeFileSync(join(output, 'image-sbom.json'), '{}');
        if (options.extraFile) writeFileSync(join(output, 'unexpected'), 'extra');
        if (options.linkedFile) {
          rmSync(join(output, 'image-sbom.json'));
          symlinkSync(join(output, '../shadow/image-sbom.json'), join(output, 'image-sbom.json'));
        }
      }
    }
    if (bin === process.execPath) {
      assert.equal(toolOptions.env.GITHUB_SHA, sha);
      assert.equal(toolOptions.cwd, options.candidateRoot ?? historyRoot);
      const output = args[3];
      mkdirSync(output, {recursive:true});
      writeFileSync(join(output, 'revision.json'), JSON.stringify({revision:sha, image, environment}));
    }
    if (bin === 'flux' && args[0] === 'push') {
      pushed = true;
      return JSON.stringify({digest:digests.artifact});
    }
    return '';
  };
  const attemptUrl = runUrl.replace(/1$/, String(options.runAttempt ?? 1));
  const input = {proof:{...proof(), currentRevision:null}, environment, github:options.github ?? candidateEvidence().github,
    predicate:options.missingPredicate ? undefined : {...predicate(), runner:{kind:'gha', url:attemptUrl}}, runUrl:attemptUrl, root:historyRoot,
    candidateRoot:options.candidateRoot, directory, ...(options.now && {now:options.now})};
  // Every backoff is recorded rather than waited for.
  const slept = [];
  input.sleep = ms => slept.push(ms);
  if (options.failedGate) input.predicate.gates[0].result = 'fail';
  let attempt = 0;
  const publish = () => {
    input.directory = join(directory, `attempt-${++attempt}`);
    mkdirSync(input.directory);
    return publishEnvironment(input, execute);
  };
  return {publish, calls, directory, deploy, digests, slept, attested:() => attestedPredicate};
}

test('publisher reports PROMOTE_SUITES before reading or writing artifacts when a suite is missing', async () => {
  const suites = suiteRunsFixture(sha, repository);
  suites.runs['nightly.yml'] = [];
  const fixture = await publishingFixture({github:suites.github});
  try {
    assert.deepEqual(await fixture.publish(), {published:false, code:'PROMOTE_SUITES',
      summary:'production not published: e2e-live.yml (missing candidate run), route-load.yml (missing candidate run)'});
    assert.deepEqual(fixture.calls, []);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('publisher fails before reading or writing artifacts if the suite API fails after a refusal', async () => {
  const error = Object.assign(new Error('actions unavailable', {cause:new Error('timeout')}), {status:500});
  const github = {paginate:async (route, params) => {
    if (params.workflow_id === 'db-tests.yml') return [];
    throw error;
  }};
  const fixture = await publishingFixture({github});
  try {
    await assert.rejects(fixture.publish, actual => actual === error);
    assert.deepEqual(fixture.calls, []);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('publisher fails before reading or writing artifacts if the configured channel has no suite policy', async () => {
  const fixture = await publishingFixture({environment:'candidate'});
  try {
    await assert.rejects(fixture.publish, {name:'AssertionError', message:'PROMOTE_ENVIRONMENT: candidate has no suite policy'});
    assert.deepEqual(fixture.calls, []);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('publisher moves preview without reading production suites', async () => {
  const suites = suiteRunsFixture(sha, repository);
  const fixture = await publishingFixture({environment:'preview', github:suites.github});
  try {
    assert.equal((await fixture.publish()).published, true);
    assert.equal(fixture.calls.at(-1).at(-1), '--tag=preview');
    assert.deepEqual(suites.requests, []);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('a re-run production promotion publishes nothing; a re-run preview promotion still publishes', async () => {
  // The URL of attempt 10 contains the URL of the first attempt.
  for (const environment of ['production', 'preview']) for (const runAttempt of [2, 10]) {
    const fixture = await publishingFixture({environment, runAttempt});
    try {
      const result = await fixture.publish();
      if (environment === 'production') {
        assert.deepEqual(result, {published:false, code:'PROMOTE_ATTEMPT', summary:'production not published: a re-run promotion attempt'});
        assert.deepEqual(fixture.calls, []);
      } else assert.equal(result.published, true);
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  }
});

// Production moves at most once a host night, from 21:00 UTC, when the host's 00:00-05:59 KST window has closed, to the
// next 21:00 UTC. An earlier promotion counts only when its production job ran the published step: one that refused also
// ends green. The rule is read from the Actions API before any registry call.
test('production publishes at most once a host night', async () => {
  const other = 'e'.repeat(40);
  for (const [earlier, now, published] of [
    // A second publish in the same host night is refused, from its first moment.
    [{published:other, at:'2026-12-02T14:00:00Z'}, '2026-12-02T20:00:00Z', false],
    [{published:other, at:'2026-12-02T21:00:00Z'}, '2026-12-02T21:30:00Z', false],
    // So is one after a promotion created before 21:00 UTC that published after it.
    [{published:other, at:'2026-12-02T21:10:00Z', created_at:'2026-12-02T20:50:00Z'}, '2026-12-02T22:00:00Z', false],
    // A publish counts whatever its run did after it: the run failed, as when the summary failed, or has not finished.
    [{published:other, at:'2026-12-02T14:00:00Z', run:{conclusion:'failure'}}, '2026-12-02T20:00:00Z', false],
    [{published:other, at:'2026-12-02T19:50:00Z', run:{status:'in_progress', conclusion:null}}, '2026-12-02T20:00:00Z', false],
    // A publish after the 21:00 UTC boundary passes.
    [{published:other, at:'2026-12-02T20:59:59Z'}, '2026-12-02T21:00:00Z', true],
    [{published:other, at:'2026-12-02T14:00:00Z'}, '2026-12-03T02:00:00Z', true],
    // So does one with no earlier publish, or after a promotion that refused.
    [undefined, '2026-12-02T20:00:00Z', true],
    [{at:'2026-12-02T14:00:00Z'}, '2026-12-02T20:00:00Z', true],
    // A promotion woken by a platform run moves preview alone, and is not read.
    [{published:other, at:'2026-12-02T14:00:00Z', name:'Platform validation and images'}, '2026-12-02T20:00:00Z', true],
  ]) {
    const suites = candidateEvidence();
    const run = earlier && Object.assign(suites.addPromotion(90, earlier), earlier.run);
    const fixture = await publishingFixture({github:suites.github, now:Date.parse(now)});
    try {
      const result = await fixture.publish();
      const row = JSON.stringify([earlier, now]);
      assert.equal(result.published, published, row);
      if (!published) {
        assert.deepEqual(result, {published:false, code:'PROMOTE_ONCE_A_NIGHT',
          summary:`production not published: promotion run ${run.id} published ${other} this host night, and production moves at most once a night`});
        assert.deepEqual(fixture.calls, [], row);
      }
      if (earlier?.name) assert.equal(suites.requests.some(({params}) => params.run_id === run.id), false, row);
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  }
});

// A listed host night lets production move once more after its first publish, and no more. The entry changes nothing once
// its night has ended, and the night before it keeps the rule. Planning and publishing read the rule alike. With no night
// listed, the once-a-night tests cover the rule alone.
test('a listed host night allows a second production publish but not a third; planning and publishing agree', async () => {
  const {planNightly, secondMoveNights} = await api();
  const hour = 60 * 60 * 1000;
  const [first, second] = ['e'.repeat(40), 'f'.repeat(40)];
  const listed = new Set(secondMoveNights.map(({night}) => Date.parse(night)));
  for (const {night} of secondMoveNights) {
    const start = Date.parse(night);
    const at = offset => new Date(start + offset * hour).toISOString();
    assert.ok(!listed.has(start - 24 * hour) && !listed.has(start + 24 * hour), 'the nights around a listed one are unlisted');
    for (const [publishes, now, refusedBy, rule] of [
      // A publish 3h25m into the night, as at 00:25Z, leaves the night's one extra move for later that day.
      [[{published:first, at:at(3 + 25 / 60)}], at(13), undefined],
      // That second publish uses it: a third is refused.
      [[{published:first, at:at(3 + 25 / 60)}, {published:second, at:at(14)}], at(15), 1, 'at most twice this host night, by its listed exception'],
      // The night before keeps the rule.
      [[{published:first, at:at(3 + 25 / 60 - 24)}], at(13 - 24), 0, 'at most once a night'],
      // Once the listed night has ended, the entry changes nothing.
      [[{published:first, at:at(3 + 25 / 60)}, {published:second, at:at(24.5)}], at(25), 1, 'at most once a night'],
    ]) {
      const row = JSON.stringify([night, publishes, now]);
      const evidence = () => {
        const suites = candidateEvidence();
        return {suites, runs:publishes.map((publish, index) => suites.addPromotion(90 + index, publish))};
      };
      const published = evidence();
      const fixture = await publishingFixture({github:published.suites.github, now:Date.parse(now)});
      // With no nightly run proving the commit, planning proves it afresh unless the night's rule refuses it.
      const planned = evidence();
      planned.suites.runs['nightly.yml'] = [];
      try {
        const result = await fixture.publish();
        const plan = await planNightly(planned.suites.github, repository, sha, {id:9999, attempt:1}, historyRoot, Date.parse(now));
        if (refusedBy === undefined) {
          assert.equal(result.published, true, row);
          assert.deepEqual(plan, {suites:['e2e-live.yml', 'route-load.yml']}, row);
          continue;
        }
        const {id} = published.runs[refusedBy];
        assert.equal(planned.runs[refusedBy].id, id, row);
        assert.deepEqual(result, {published:false, code:'PROMOTE_ONCE_A_NIGHT',
          summary:`production not published: promotion run ${id} published ${publishes[refusedBy].published} this host night, and production moves ${rule}`}, row);
        assert.deepEqual(fixture.calls, [], row);
        assert.deepEqual(plan, {suites:[], skip:`promotion run ${id} published production this host night, and production moves ${rule}`}, row);
      } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
    }
  }
});

// Each entry is dated: it names a host night's start, 21:00 UTC, and why, and is stale more than 7 days after that start.
test('a listed host night starts at 21:00 UTC, gives its reason and is stale 7 days after it began', async () => {
  const {secondMoveNights, staleNights} = await api();
  const day = 24 * 60 * 60 * 1000;
  for (const entry of secondMoveNights) {
    assert.match(entry.night, /^\d{4}-\d{2}-\d{2}T21:00:00Z$/);
    assert.equal(Date.parse(entry.night) % day, 21 * day / 24, entry.night);
    assert.ok(typeof entry.reason === 'string' && entry.reason.trim().length > 0, entry.night);
    const start = Date.parse(entry.night);
    assert.equal(staleNights(start + 7 * day).includes(entry), false, entry.night);
    assert.equal(staleNights(start + 7 * day + 1).includes(entry), true, entry.night);
  }
});

// The list empties itself: this fails once a listed night is more than 7 days old, until the entry is removed.
test('no listed second-move night is more than 7 days old', async () => {
  const {staleNights} = await api();
  assert.deepEqual(staleNights(Date.now()), [], 'remove the stale entries from secondMoveNights in deploy/ci/promote.mjs');
});

test('a promotion names the run that woke it, and its publish job ends with a step only a moved channel runs', () => {
  const named = github => rendered(workflow['run-name'], {github});
  assert.equal(named({event_name:'workflow_run', event:{workflow_run:{name:'Nightly production candidate', id:77}}}),
    'Environment promotion after Nightly production candidate run 77');
  assert.equal(named({event_name:'workflow_dispatch', event:{inputs:{platform_run_id:'42'}}}), 'Environment promotion');
  const {steps} = workflow.jobs.publish;
  const publish = steps.findIndex(step => step.id === 'publish');
  assert.ok(publish > 0 && steps[publish].with.script.includes("core.setOutput('published', result.published);"));
  // The published step comes straight after publishing, names the environment and commit, and runs only when the channel
  // moved, even if the summary then failed.
  const marker = steps[publish + 1];
  assert.equal(steps.at(-1), marker);
  assert.equal(rendered(marker.name, {matrix:{environment:'production'}, needs:{proof:{outputs:{sha}}}}), `Published production · ${sha}`);
  for (const [cancelled, output, runs] of [[false, 'true', true], [false, 'false', false], [false, '', false], [true, 'true', false]]) {
    assert.equal(runInNewContext(marker.if.replace(/^\$\{\{\s*|\s*\}\}$/g, ''), {cancelled:() => cancelled,
      steps:{publish:{outputs:{published:output}}}}), runs, JSON.stringify([cancelled, output]));
  }
});

test('the suite gate reads calling jobs and inventories from the candidate tree', async () => {
  const candidateRoot = mkdtempSync(join(tmpdir(), 'promotion-candidate-'));
  try {
    cpSync(join(historyRoot, 'deploy'), join(candidateRoot, 'deploy'), {recursive:true});
    // A candidate whose nightly run named its calling jobs differently from the tree promotion checked out.
    mkdirSync(join(candidateRoot, '.github/workflows'), {recursive:true});
    for (const file of ['db-tests.yml', 'e2e-live.yml', 'route-load.yml', 'nightly.yml']) {
      const source = readFileSync(join(root, '.github/workflows', file), 'utf8');
      writeFileSync(join(candidateRoot, '.github/workflows', file), source.replaceAll('name: Nightly ', 'name: Earlier nightly '));
    }
    const fixture = await publishingFixture({candidateRoot});
    try {
      assert.deepEqual(await fixture.publish(), {published:false, code:'PROMOTE_SUITES',
        summary:'production not published: e2e-live.yml (missing candidate run), route-load.yml (missing candidate run)'});
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  } finally { rmSync(candidateRoot, {recursive:true, force:true}); }
});

test('publisher refuses a database push run still running at publish, before reading or writing artifacts', async () => {
  const suites = suiteRunsFixture(sha, repository);
  Object.assign(suites.database, {status:'in_progress', conclusion:null});
  const fixture = await publishingFixture({github:suites.github});
  try {
    assert.deepEqual(await fixture.publish(), {published:false, code:'PROMOTE_SUITES',
      summary:'production not published: db-tests.yml (in_progress)'});
    assert.deepEqual(fixture.calls, []);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

// Runs that start at the candidate between the nightly proof and publishing are read again before signing.
for (const [reason, change, refusal] of [
  ['a release gate run re-run', suites => { suites.runs['ci.yml'] = [{id:60, event:'push', head_branch:'dev', head_sha:sha,
    path:'.github/workflows/ci.yml', run_attempt:2, status:'completed', conclusion:'success', head_repository:{full_name:repository}}]; },
  `ci.yml run 60 at ${sha} is a re-run`],
  ['a red dispatched platform run', suites => { suites.runs['platform.yml'].unshift({...suites.runs['platform.yml'][0], id:43,
    event:'workflow_dispatch', conclusion:'failure'}); }, `platform run 43 at ${sha} is failure`],
  ['an unfinished scheduled platform run', suites => { suites.runs['platform.yml'].unshift({...suites.runs['platform.yml'][0], id:43,
    event:'schedule', status:'in_progress', conclusion:null}); }, `platform run 43 at ${sha} is in_progress`],
]) test(`${reason} after the nightly proof refuses production at publish; preview publishes`, async () => {
  for (const environment of ['production', 'preview']) {
    const suites = candidateEvidence();
    change(suites);
    const fixture = await publishingFixture({environment, github:suites.github});
    try {
      const result = await fixture.publish();
      if (environment === 'production') {
        assert.deepEqual(result, {published:false, code:'PROMOTE_NOT_GREEN', summary:`production not published: ${refusal}`});
        assert.deepEqual(fixture.calls, []);
      } else assert.equal(result.published, true);
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  }
});

test('production refuses a commit an operator rolled back, until dev moves past it', async () => {
  for (const [environment, rolledBack, published] of [['production', sha, false], ['production', previous, true], ['preview', sha, true]]) {
    const fixture = await publishingFixture({environment, rolledBack});
    try {
      const result = await fixture.publish();
      assert.equal(result.published, published, `${environment} ${rolledBack}`);
      if (!published) {
        assert.deepEqual(result, {published:false, code:'PROMOTE_ROLLED_BACK', summary:`production not published: ${sha} was rolled back`});
        // The marker is only read, and nothing is pushed, signed, attested or tagged.
        assert.deepEqual(fixture.calls.map(call => call.slice(0, 3)), [['buildx', 'imagetools', 'inspect']]);
        assert.equal(fixture.calls[0][3], `${fixture.deploy}:production-rolled-back-${sha}`);
      }
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  }
  // A registry that cannot answer stops publishing rather than reading the marker as absent.
  const fixture = await publishingFixture({markerError:true});
  try {
    await assert.rejects(fixture.publish, /registry unavailable/);
    assert.equal(fixture.calls.some(call => ['push', 'sign', 'tag'].includes(call[1])), false);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('production attests its suite gates and runs; preview attests the release gates alone', async () => {
  const release = ['code-gates', 'api-compat', 'sbom', 'scan', 'smoke', 'codeql'];
  for (const [environment, gates, suites] of [
    ['production', [...release, 'db-tests', 'e2e-live', 'route-load'], acceptedRuns], ['preview', release, undefined],
  ]) {
    const fixture = await publishingFixture({environment});
    try {
      assert.equal((await fixture.publish()).published, true);
      const attested = fixture.attested();
      if (suites) assert.ok(Number.isSafeInteger(attested.issued_at) && attested.issued_at > 0);
      assert.deepEqual(attested, {...predicate(), runner:attested.runner, gates:gates.map(name => ({name, result:'pass'})), ...(suites && {suites, issued_at:attested.issued_at})});
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  }
});

test('production attests every accepted run, including two for a suite proven by a push run and a nightly run', async () => {
  const suites = candidateEvidence();
  const nightly = suites.addCaller();
  const fixture = await publishingFixture({github:suites.github});
  try {
    assert.equal((await fixture.publish()).published, true);
    assert.deepEqual(fixture.attested().suites, [['db-tests.yml', 1], ['db-tests.yml', nightly.id], ['e2e-live.yml', nightly.id],
      ['e2e-live.yml', 4], ['route-load.yml', nightly.id], ['route-load.yml', 4]].map(([workflow, id]) => ({workflow, id, run_attempt:1})));
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('a nightly run dispatched on dev publishes production as a scheduled one does; one dispatched off dev proves nothing', async () => {
  for (const head_branch of ['dev', 'feature']) {
    const suites = candidateEvidence();
    Object.assign(suites.caller, {event:'workflow_dispatch', head_branch});
    const fixture = await publishingFixture({github:suites.github});
    try {
      const result = await fixture.publish();
      if (head_branch === 'dev') {
        assert.equal(result.published, true);
        assert.deepEqual(fixture.attested().suites, acceptedRuns);
      } else {
        assert.deepEqual(result, {published:false, code:'PROMOTE_SUITES',
          summary:'production not published: e2e-live.yml (missing candidate run), route-load.yml (missing candidate run)'});
        assert.equal(fixture.calls.length, 0, 'refused before reading or writing artifacts');
      }
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  }
});

for (const [reason, change, environment] of [
  ['a release predicate carrying suite gates', value => value, undefined],
  ['a release predicate carrying suite runs', value => ({...value, gates:value.gates.slice(0, 5)}), undefined],
  ['a production predicate without its suite gates', value => ({...value, gates:value.gates.slice(0, 5)}), 'production'],
  ['a production predicate without its suite runs', value => ({...value, suites:undefined}), 'production'],
  ...['db-tests', 'e2e-live', 'route-load'].flatMap(name => [
    [`a production predicate without the ${name} gate`, value => ({...value, gates:value.gates.filter(gate => gate.name !== name)}), 'production'],
    [`a failed ${name} gate`, value => ({...value, gates:value.gates.map(gate => gate.name === name ? {...gate, result:'fail'} : gate)}), 'production'],
  ]),
  ['an unknown suite gate', value => ({...value, gates:value.gates.map(gate => gate.name === 'e2e-live' ? {...gate, name:'e2e-partial'} : gate)}), 'production'],
  ['a suite without its run', value => ({...value, suites:value.suites.filter(run => run.workflow !== 'route-load.yml')}), 'production'],
  ['a suite run from another workflow', value => ({...value, suites:[...value.suites, {workflow:'other.yml', id:9, run_attempt:1}]}), 'production'],
  ['a re-run suite run', value => ({...value, suites:value.suites.map(run => ({...run, run_attempt:2}))}), 'production'],
  ...[0, undefined].map(attempt => [`a suite run with attempt ${attempt}`,
    value => ({...value, suites:value.suites.map(run => ({...run, run_attempt:attempt}))}), 'production']),
  ['an invalid suite run ID', value => ({...value, suites:value.suites.map(run => ({...run, id:0}))}), 'production'],
  ['a preview predicate carrying suite gates', value => value, 'preview'],
]) test(`PROMOTE_GATES: refuses ${reason}`, async () => {
  const {environmentPredicate, validatePredicate} = await api();
  const production = environmentPredicate(predicate(), 'production', acceptedRuns);
  validatePredicate(production, sha, runUrl, 'production');
  assert.throws(() => validatePredicate(change(production), sha, runUrl, environment), /PROMOTE_GATES/);
});

test('a suite without an accepted run is attested as failed, and production refuses that predicate', async () => {
  const {environmentPredicate, validatePredicate} = await api();
  for (const workflow of ['db-tests.yml', 'e2e-live.yml', 'route-load.yml']) {
    const value = environmentPredicate(predicate(), 'production', acceptedRuns.filter(run => run.workflow !== workflow));
    assert.deepEqual(value.gates.filter(gate => gate.result !== 'pass'), [{name:workflow.replace(/\.yml$/, ''), result:'fail'}]);
    assert.throws(() => validatePredicate(value, sha, runUrl, 'production'), /PROMOTE_GATES/);
  }
});

// The release production runs is the previous binary a contract migration must not break: production publishes a contract
// only once it carries the expand the contract names, unless the contract is listed as safe to ship beside it.
test('production refuses a contract migration whose expand it does not carry yet, before signing anything', async () => {
  const {contractsWithExpand} = await api();
  const refusal = {published:false, code:'PROMOTE_CONTRACT',
    summary:'production not published: migration 20261202000000000 is the contract of 20261201000000000, which production does not carry yet'};
  for (const [environment, current, refused] of [
    ['production', beforeExpand, true], ['production', previous, false], ['preview', beforeExpand, false],
    // With nothing published there is no previous release to break.
    ['production', undefined, false],
  ]) {
    const fixture = await publishingFixture({environment, current});
    try {
      const result = await fixture.publish();
      const row = JSON.stringify([environment, current]);
      if (refused) {
        assert.deepEqual(result, refusal, row);
        assert.equal(fixture.calls.some(([bin, command]) => bin === 'cosign' && ['sign', 'attest'].includes(command) || bin === 'flux' && command !== 'pull'), false, row);
      } else assert.equal(result.published, true, row);
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  }
  contractsWithExpand.push({version:'20261202000000000', reason:'the column was never read'});
  const fixture = await publishingFixture({current:beforeExpand});
  try { assert.equal((await fixture.publish()).published, true); }
  finally { contractsWithExpand.pop(); rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('production refuses a contract migration that does not name one expand by its version', async () => {
  const {unshippedContracts} = await api();
  const file = join(migrations, '20261203000000000_contract.sql');
  for (const header of ['-- contract-of:', '-- contract-of: the expand', '-- contract-of: -1',
    '-- contract-of: 20261201000000000\n-- contract-of: 20261201000000000', '-- contract-of: 20261201000000000\n-- contract-of: 20261205000000000']) {
    let malformed;
    git('checkout', '--quiet', '--detach', previous);
    try {
      writeFileSync(file, `-- migration-class: contract — a trigger\n${header}\nCREATE TRIGGER t BEFORE UPDATE ON sample FOR EACH ROW EXECUTE FUNCTION guard();\n`);
      git('add', 'backend');
      commit('malformed contract');
      malformed = git('rev-parse', 'HEAD');
    } finally { git('checkout', '--quiet', '-'); }
    assert.deepEqual(unshippedContracts(historyRoot, previous, malformed),
      ['migration 20261203000000000 must declare one `-- contract-of: <expand version>`, digits only'], header);
  }
});

test('each contract listed as safe beside its expand is a migration that names one, with a reason', async () => {
  const {contractsWithExpand} = await api();
  const directory = join(root, 'backend/crates/platform/db/migrations');
  for (const {version, reason} of contractsWithExpand) {
    const files = readdirSync(directory).filter(file => file.startsWith(`${version}_`));
    assert.equal(files.length, 1, version);
    assert.match(readFileSync(join(directory, files[0]), 'utf8'), /^-- contract-of: \d+$/m, version);
    assert.ok(typeof reason === 'string' && reason.trim().length > 0, version);
  }
});

test('republishing the SHA the channel already carries is a no-op', async () => {
  const fixture = await publishingFixture({current:sha});
  try {
    assert.deepEqual(await fixture.publish(), {published:false, code:'PROMOTE_CURRENT', summary:`production already carries ${sha}`});
    assert.equal(fixture.calls.some(call => ['push', 'sign', 'attest', 'tag'].includes(call[1])), false);
    assert.ok(fixture.calls.some(call => call[1] === 'verify' && call.some(arg => arg.includes('promote.yml'))),
      'the carried artifact still verifies as a promotion');
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('publisher moves production and returns the accepted suite runs', async () => {
  const fixture = await publishingFixture();
  try {
    const {published, artifact, summary} = await fixture.publish();
    assert.equal(published, true);
    assert.ok(summary.includes(`production: ${artifact}`));
    // The database push run and the nightly run that proved the other two suites.
    for (const [workflow, id] of [['db-tests.yml', 1], ['e2e-live.yml', 4], ['route-load.yml', 4]]) {
      assert.ok(summary.includes(`${workflow}: [run ${id}, attempt 1](https://github.com/${repository}/actions/runs/${id}/attempts/1)`));
    }
    assert.equal(fixture.calls.at(-1).at(-1), '--tag=production');
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

for (const reason of ['unsigned', 'wrongIdentity', 'failedGate', 'missingPredicate', 'registryError', 'unrelated404', 'signFailure', 'attestFailure', 'failedAttestation', 'missingAttestation', 'emptyAttestation', 'malformedAttestation', 'wrongType', 'wrongSubject', 'wrongAttestationRepo', 'staleAttestation', 'badDigest', 'invalidImage', 'shadowSha', 'current']) {
  test(`publisher refuses ${reason} without moving a channel`, async () => {
    const value = reason === 'current' ? 'f'.repeat(40) : reason === 'shadowSha' ? previous : true;
    const fixture = await publishingFixture({[reason]:value});
    try {
      const refusal = {
        unsigned:'no signatures found', wrongIdentity:'certificate identity mismatch',
        failedGate:'PROMOTE_GATES', missingPredicate:'PROMOTE_GATES', registryError:'registry unavailable', unrelated404:'registry unavailable',
        signFailure:'OIDC unavailable', attestFailure:'attestation upload failed',
        failedAttestation:'PROMOTE_GATES', missingAttestation:'PROMOTE_GATES', emptyAttestation:'PROMOTE_GATES',
        malformedAttestation:'PROMOTE_GATES', wrongType:'PROMOTE_GATES', wrongSubject:'PROMOTE_GATES',
        wrongAttestationRepo:'PROMOTE_GATES', staleAttestation:'PROMOTE_GATES', badDigest:'PROMOTE_ARTIFACT', invalidImage:'PROMOTE_ARTIFACT',
        shadowSha:'PROMOTE_NOT_GREEN', current:'PROMOTE_NOT_DESCENDANT',
      };
      await assert.rejects(fixture.publish, new RegExp(refusal[reason]));
      assert.equal(fixture.calls.some(call => call[0] === 'flux' && call[1] === 'tag'), false);
      if (['unsigned', 'wrongIdentity', 'failedGate', 'missingPredicate', 'registryError', 'unrelated404', 'badDigest', 'invalidImage', 'shadowSha', 'current'].includes(reason)) {
        assert.equal(fixture.calls.some(call => call[0] === 'flux' && call[1] === 'push'), false);
      }
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  });
}


test('publisher bootstraps on the locked Buildx missing-tag response', async () => {
  const fixture = await publishingFixture({buildxAbsent:true});
  try {
    assert.equal((await fixture.publish()).artifact, `${fixture.deploy}@${fixture.digests.artifact}`);
    assert.equal(fixture.calls.at(-1)[1], 'tag');
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

for (const reason of ['immutableSha', 'invalidEnvironment', 'invalidImage', 'failedAttestation', 'missingAttestation']) {
  test(`publisher refuses existing immutable ${reason}`, async () => {
    const fixture = await publishingFixture({existing:true, [reason]:true});
    try {
      await assert.rejects(fixture.publish, reason.includes('Attestation') ? /PROMOTE_GATES/ : /PROMOTE_ARTIFACT|PROMOTE_ENVIRONMENT/);
      assert.equal(fixture.calls.some(call => call[0] === 'flux' && ['push', 'tag'].includes(call[1])), false);
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  });
}

for (const [existing, current] of [[false, null], [false, previous], [true, previous]]) test(`publisher ${existing ? 'reuses' : 'creates'} immutable artifact for ${current ? 'existing' : 'first'} channel`, async () => {
  const fixture = await publishingFixture({existing, current});
  try {
    const {artifact:ref} = await fixture.publish();
    assert.equal(ref, `${fixture.deploy}@${fixture.digests.artifact}`);
    const calls = fixture.calls;
    const push = calls.find(call => call[0] === 'flux' && call[1] === 'push');
    assert.equal(Boolean(push), !existing);
    if (push) {
      assert.equal(push[3], `oci://${fixture.deploy}:production-${sha}`);
      const output = push.find(arg => arg.startsWith('--path=')).slice(7);
      assert.deepEqual(readdirSync(output).sort(), ['image-sbom.json', 'revision.json']);
      assert.deepEqual(JSON.parse(readFileSync(join(output, 'revision.json'))), {
        revision:sha, image:`ghcr.io/${repository}/console@sha256:${'a'.repeat(64)}`, environment:'production',
      });
      const signing = calls.findIndex(call => call[1] === 'sign');
      assert.ok(calls.findIndex(call => call[1] === 'attest') > signing);
      assert.ok(calls.slice(0, signing).some(call => call[1] === 'verify' && call.at(-1) === ref));
    }
    assert.ok(calls.some(call => call[1] === 'verify' && call.at(-1) === ref && call.some(arg => arg.includes('platform.yml'))));
    assert.ok(calls.some(call => call[1] === 'verify-attestation' && call.includes(ref)));
    assert.deepEqual(calls.at(-1), ['flux', 'tag', 'artifact', `oci://${ref}`, '--tag=production']);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

for (const reason of ['invalidEnvironment', 'unsignedCurrent']) test(`publisher refuses current channel ${reason}`, async () => {
  const fixture = await publishingFixture({current:previous, [reason]:true});
  try {
    await assert.rejects(fixture.publish, reason === 'invalidEnvironment' ? /PROMOTE_ENVIRONMENT/ : /no signatures found/);
    assert.equal(fixture.calls.some(call => call[0] === 'flux' && ['push', 'tag'].includes(call[1])), false);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('publisher refuses a promotion identity verification failure after signing', async () => {
  const fixture = await publishingFixture({postSignIdentity:true});
  try {
    await assert.rejects(fixture.publish, /certificate identity mismatch/);
    assert.ok(fixture.calls.some(call => call[1] === 'sign'));
    assert.equal(fixture.calls.some(call => call[1] === 'tag'), false);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

for (const failure of ['signFailure', 'attestFailure']) test(`publisher resumes the pushed digest after ${failure}`, async () => {
  const options = {[failure]:true};
  const fixture = await publishingFixture(options);
  try {
    await assert.rejects(fixture.publish, /OIDC unavailable|attestation upload failed/);
    assert.equal(fixture.calls.some(call => call[1] === 'tag'), false);
    const before = fixture.calls.length;
    options[failure] = false;
    options.shadowMoved = true;
    const {artifact:ref} = await fixture.publish();
    assert.equal(ref, `${fixture.deploy}@${fixture.digests.artifact}`);
    assert.equal(fixture.calls.filter(call => call[1] === 'push').length, 1);
    const retry = fixture.calls.slice(before);
    assert.ok(retry.some(call => call[1] === 'sign' && call.at(-1) === ref));
    assert.ok(retry.some(call => call[1] === 'attest' && call.at(-1) === ref));
    const signed = retry.findIndex(call => call[1] === 'sign');
    assert.ok(retry.slice(signed + 1).some(call => call[1] === 'verify' &&
      call.some(arg => arg.includes('promote.yml')) && call.at(-1) === ref));
    assert.deepEqual(retry.at(-1), ['flux', 'tag', 'artifact', `oci://${ref}`, '--tag=production']);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

// The outage rule itself is tested with deploy/ci/cosign-retry.mjs; here, the publisher runs every cosign call under it.
test('publisher tries the attest again after a transparency-log outage, and publishes', async t => {
  t.mock.method(console, 'error', () => {});
  const detail = 'Post "https://rekor.sigstore.dev/api/v1/log/entries": giving up after 2 attempt(s): status 500';
  const fixture = await publishingFixture({faults:{attest:[new Error(`Command failed: cosign attest\nerror during command execution: ${detail}\n`)]}});
  try {
    assert.equal((await fixture.publish()).published, true);
    const first = fixture.calls.findIndex(call => call[0] === 'cosign' && call[1] === 'attest');
    assert.deepEqual(fixture.calls[first + 1], fixture.calls[first], 'the same call is tried again');
    assert.deepEqual(fixture.slept, [5000]);
    assert.equal(fixture.calls.filter(call => call[0] === 'flux' && call[1] === 'push').length, 1);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

// The publisher shows twice that verification can fail: for the unsigned artifact, and for the signed one under the build's
// identity. As execFileSync reports it, the failure starts with the command line, which names a certificate identity.
const verifyFailure = detail => new Error('Command failed: cosign verify --certificate-identity=' +
  'https://github.com/example/console/.github/workflows/platform.yml@refs/heads/dev ref' +
  (detail && `\nError: ${detail}\nerror during command execution: ${detail}\n`));
const wrongSigner = 'no matching signatures: none of the expected identities matched what was in the certificate, got subjects ' +
  '[https://github.com/example/console/.github/workflows/promote.yml@refs/heads/dev] with issuer https://token.actions.githubusercontent.com';
const controls = {'unsigned artifact':1, 'build identity':3}; // The verify calls of a first publish before each control.
const unreachable = 'Get "https://ghcr.io/v2/": dial tcp: connect: connection refused';

for (const [control, earlier] of Object.entries(controls)) for (const [reason, detail, tries] of [
  ['an outage', unreachable, 5],
  ['an outage while checking the signature', `no matching signatures: ${unreachable}`, 1],
  ['an error that is neither', 'loading the trusted root: unexpected end of JSON input', 1],
  ['a cosign that died without a word', '', 1],
  // cosign drops an error of its first lookup and goes on to report that it found no signature.
  control === 'build identity' ? ['a signature it did not find', 'no signatures found', 5] : ['a wrong signer', wrongSigner, 1],
]) test(`the ${control} control does not take ${reason} for the refusal it expects`, async t => {
  t.mock.method(console, 'error', () => {});
  const failure = verifyFailure(detail);
  const fixture = await publishingFixture({faults:{verify:[...Array(earlier), ...Array(tries).fill(failure)]}});
  try {
    await assert.rejects(fixture.publish(), actual => actual === failure);
    assert.equal(fixture.calls.some(call => call[0] === 'flux' && call[1] === 'tag'), false, 'the channel stays where it was');
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

// The pinned cosign checks bundles first, and words a wrong signer there in its own way.
for (const signer of [wrongSigner, 'no matching attestations: failed to verify certificate identity: no matching CertificateIdentity found, ' +
  'last error: expected SAN value "https://github.com/example/console/.github/workflows/platform.yml@refs/heads/dev", got ' +
  '"https://github.com/example/console/.github/workflows/promote.yml@refs/heads/dev"']) {
  test(`both controls accept a refusal as cosign words it: ${signer.split(':')[0]}`, async () => {
    const fixture = await publishingFixture({faults:{verify:[undefined, verifyFailure('no signatures found'), undefined, verifyFailure(signer)]}});
    try {
      assert.equal((await fixture.publish()).published, true);
      assert.deepEqual(fixture.slept, [], 'a refusal is not asked twice');
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  });
}

// Only the unsigned artifact may have no signature: the shadow, the signed artifact and the build identity's check of it look again.
test('publisher looks again for a signature that cosign did not find, where there has to be one', async t => {
  t.mock.method(console, 'error', () => {});
  const lost = verifyFailure('no signatures found');
  const fixture = await publishingFixture({faults:{verify:[lost, undefined, undefined, lost, undefined, lost]}});
  try {
    assert.equal((await fixture.publish()).published, true);
    assert.deepEqual(fixture.slept, [5000, 5000, 5000]);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

test('publisher resolves only the proven SHA shadow even after the mutable tag moves', async () => {
  const fixture = await publishingFixture({shadowMoved:true});
  try {
    await fixture.publish();
    assert.ok(fixture.calls.some(call => call[0] === 'buildx' && call[3] === `${fixture.deploy}:shadow-${sha}`));
    assert.equal(fixture.calls.some(call => call.includes(`${fixture.deploy}:shadow`)), false);
  } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
});

for (const reason of ['differentImage', 'differentSbom', 'extraFile', 'linkedFile']) {
  test(`publisher refuses immutable ${reason} before granting a promotion signature`, async () => {
    const fixture = await publishingFixture({existing:true, [reason]:true});
    try {
      await assert.rejects(fixture.publish, /PROMOTE_ARTIFACT/);
      assert.equal(fixture.calls.some(call => ['sign', 'attest', 'push', 'tag'].includes(call[1])), false);
    } finally { rmSync(fixture.directory, {recursive:true, force:true}); }
  });
}

test('publisher uses the trusted renderer with candidate data as its working directory', async () => {
  const candidateRoot = mkdtempSync(join(tmpdir(), 'promotion-candidate-'));
  const fixture = await publishingFixture({candidateRoot});
  try {
    cpSync(join(historyRoot, 'deploy'), join(candidateRoot, 'deploy'), {recursive:true});
    cpSync(join(historyRoot, '.github'), join(candidateRoot, '.github'), {recursive:true});
    writeFileSync(join(candidateRoot, 'deploy/clusters/production/platform.json'), JSON.stringify({target:'host', channel:'candidate'}));
    await fixture.publish();
    const render = fixture.calls.find(call => call[0] === process.execPath);
    assert.equal(render[1], join(root, 'deploy/ci/render.mjs'));
    assert.equal(fixture.calls.at(-1).at(-1), '--tag=production');
  } finally {
    rmSync(candidateRoot, {recursive:true, force:true});
    rmSync(fixture.directory, {recursive:true, force:true});
  }
});

test('promotion workflow fails rather than succeeding when gates do not pass', async () => {
  const {jobs} = workflow;
  const refused = jobs.refused;
  assert.ok(refused, 'gate refusal needs a failing job');
  assert.deepEqual(refused.needs, ['proof', 'gates']);
  const condition = refused.if.replace(/^\$\{\{\s*|\s*\}\}$/g, '');
  for (const result of ['success', 'failure', 'skipped', 'cancelled']) {
    for (const output of ['pass', 'fail', '', undefined]) {
      const needs = {proof:{result:'success', outputs:{sha}}, gates:{result, outputs:{result:output}}};
      const success = () => result === 'success';
      const expression = /\b(always|cancelled|failure|success)\s*\(/.test(condition) ? condition : `success() && (${condition})`;
      assert.equal(runInNewContext(expression, {needs, always:() => true, success}),
        result !== 'success' || output !== 'pass', `${result}/${output}`);
    }
  }
  assert.equal(runInNewContext(condition, {needs:{proof:{result:'skipped', outputs:{}}, gates:{result:'skipped', outputs:{}}}, always:() => true}), false);
  assert.ok(!refused['continue-on-error']);
  const dir = mkdtempSync(join(tmpdir(), 'promotion-refused-'));
  try {
    const summary = join(dir, 'summary');
    const step = refused.steps.find(step => step.run?.includes('PROMOTE_GATES'));
    assert.ok(step && !step['continue-on-error']);
    const result = spawnSync('bash', ['-e', '-o', 'pipefail', '-c', step.run], {
      encoding:'utf8', env:{...process.env, GITHUB_STEP_SUMMARY:summary},
    });
    assert.notEqual(result.status, 0);
    assert.match(result.stdout + result.stderr, /PROMOTE_GATES/);
    assert.match(readFileSync(summary, 'utf8'), /PROMOTE_GATES/);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('publish workflow checks out trusted promotion policy from dev', () => {
  const {jobs} = workflow;
  const checkouts = jobs.publish.steps.filter(step => step.uses?.startsWith('actions/checkout@'));
  assert.equal(checkouts.length, 1);
  assert.equal(checkouts[0].with.ref, 'dev');
  assert.equal(checkouts[0].with.path, undefined);
  assert.ok(checkouts.every(step => step.with['persist-credentials'] === false && step.with['fetch-depth'] === 0));
});

test('promotion tools authenticate to the registry with the job token on stdin', t => {
  const setup = workflow.jobs.publish.steps.find(step => step.env?.REGISTRY_TOKEN);
  assert.equal(setup.env.REGISTRY_TOKEN, '${{ github.token }}');
  const workspace = mkdtempSync(join(tmpdir(), 'promotion-login-'));
  t.after(() => rmSync(workspace, {recursive:true, force:true}));
  for (const tool of ['python3', 'npm']) symlinkSync('/usr/bin/true', join(workspace, tool));
  symlinkSync('/bin/mkdir', join(workspace, 'mkdir'));
  writeFileSync(join(workspace, 'docker'), `#!${process.execPath}
    const fs = require('node:fs');
    console.log(JSON.stringify({args:process.argv.slice(2), stdin:fs.readFileSync(0, 'utf8')}));
  `, {mode:0o755});
  const token = 'fixture-registry-token';
  const actor = 'fixture-user';
  const result = spawnSync('/bin/bash', ['-e', '-o', 'pipefail', '-c', setup.run], {
    cwd:workspace, encoding:'utf8', env:{PATH:workspace, REGISTRY_TOKEN:token, GITHUB_ACTOR:actor},
  });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(JSON.parse(result.stdout), {args:['login', 'ghcr.io', '--username', actor, '--password-stdin'], stdin:token});
});

for (const outcome of ['reports a suite refusal', 'propagates a publisher error']) test(`publish step ${outcome}`, async t => {
  const step = workflow.jobs.publish.steps.find(step => step.uses?.startsWith('actions/github-script@'));
  const runPublish = new AsyncFunction('github', 'context', 'core', 'process', step.with.script);
  const workspace = mkdtempSync(join(tmpdir(), 'promotion-publish-'));
  t.after(() => rmSync(workspace, {recursive:true, force:true}));
  const directory = join(workspace, '.tmp/promotion');
  mkdirSync(directory, {recursive:true});
  const saved = {sha, run:{id:42, run_attempt:1}};
  writeFileSync(join(directory, 'promotion-proof.json'), JSON.stringify(saved));
  writeFileSync(join(directory, 'console-gates.json'), '{}');
  mkdirSync(join(workspace, 'deploy/ci'), {recursive:true});
  writeFileSync(join(workspace, 'deploy/ci/promote.mjs'), `
    export const collectPlatformProof = async github => github.proof;
    export const publishEnvironment = async options => options.github.publish(options);
  `);
  const error = new Error('publisher unavailable');
  const summary = 'production not published: db-tests.yml (failure)';
  const github = {proof:saved, publish:({candidateRoot, environment}) => {
    assert.equal(candidateRoot, join(workspace, '.tmp/candidate'));
    assert.equal(environment, 'production');
    if (outcome === 'propagates a publisher error') throw error;
    return {published:false, code:'PROMOTE_SUITES', summary};
  }};
  const notices = [];
  const summaries = [];
  const outputs = {};
  const core = {
    notice:message => notices.push(message),
    setOutput:(key, value) => { outputs[key] = value; },
    summary:{addRaw:text => ({write:async () => { summaries.push(text); }})},
  };
  const result = runPublish(github, {serverUrl:'https://github.com', repo:{owner:'example', repo:'console'}, runId:7}, core, {env:{
    GITHUB_WORKSPACE:workspace, GITHUB_REPOSITORY:repository, GITHUB_RUN_ATTEMPT:'1', PROMOTION_ENVIRONMENT:'production',
  }});
  if (outcome === 'propagates a publisher error') {
    await assert.rejects(result, thrown => thrown === error);
    assert.deepEqual(notices, []);
    assert.deepEqual(summaries, []);
  } else {
    await result;
    assert.deepEqual(outputs, {published:false});
    assert.deepEqual(notices, [`PROMOTE_SUITES: ${summary}`]);
    assert.deepEqual(summaries, [summary]);
  }
});

for (const candidate of ['ancestor', 'tip', 'unmerged', 'newer', 'unknown']) {
  test(`candidate data worktree ${['ancestor', 'tip'].includes(candidate) ? 'admits' : 'refuses'} ${candidate}`, async () => {
    const {jobs} = workflow;
    const step = jobs.publish.steps.find(step => step.id === 'candidate');
    assert.ok(step, 'materialise the candidate without a second checkout action');
    assert.equal(step.env.CANDIDATE_SHA, '${{ needs.proof.outputs.sha }}');
    assert.doesNotMatch(step.run, /\$\{\{/);
    const dir = mkdtempSync(join(tmpdir(), 'promotion-worktree-'));
    try {
      execFileSync('git', ['clone', '--quiet', historyRoot, dir]);
      const create = parents => execFileSync('git', ['-c', 'user.name=ci', '-c', 'user.email=ci@example.invalid',
        'commit-tree', `${sha}^{tree}`, ...parents, '-m', 'unmerged candidate'], {cwd:dir, encoding:'utf8'}).trim();
      const selected = {ancestor:previous, tip:sha, unmerged:() => create([]), newer:() => create(['-p', sha]), unknown:'f'.repeat(40)}[candidate];
      const revision = typeof selected === 'function' ? selected() : selected;
      const result = spawnSync('bash', ['-e', '-o', 'pipefail', '-c', step.run], {
        cwd:dir, encoding:'utf8', env:{...process.env, CANDIDATE_SHA:revision},
      });
      const output = join(dir, '.tmp/candidate');
      if (['ancestor', 'tip'].includes(candidate)) {
        assert.equal(result.status, 0, result.stderr);
        assert.equal(execFileSync('git', ['rev-parse', 'HEAD'], {cwd:output, encoding:'utf8'}).trim(), revision);
        assert.equal(spawnSync('git', ['symbolic-ref', '-q', 'HEAD'], {cwd:output}).status, 1);
      } else {
        assert.notEqual(result.status, 0);
        assert.match(result.stdout + result.stderr, /PROMOTE_NOT_DESCENDANT/);
        assert.equal(existsSync(output), false);
      }
    } finally { rmSync(dir, {recursive:true, force:true}); }
  });
}

test('platform publishes a SHA shadow and signs its digest before moving the mutable shadow tag', async () => {
  const {jobs} = load(readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8'));
  const script = jobs.publish.steps.find(step => step.id === 'artifact').run;
  assert.match(script, /flux push artifact "oci:\/\/\$\{DEPLOY\}:shadow-\$\{GITHUB_SHA\}"/);
  const sign = script.indexOf('node deploy/ci/cosign-retry.mjs cosign sign --yes "${DEPLOY}@${digest}"');
  const tag = script.indexOf('flux tag artifact "oci://${DEPLOY}@${digest}" --tag=shadow');
  assert.ok(sign >= 0 && tag > sign, 'publish and sign the fixed digest before advancing shadow');
});

test('promotion workflow binds reusable gates, proof, permissions and channel serialization', async () => {
  assert.deepEqual(workflow.on.workflow_run, {workflows:['Platform validation and images', 'Nightly production candidate'], types:['completed']});
  assert.equal(workflow.jobs.gates.uses, './.github/workflows/gates.yml');
  assert.equal(workflow.jobs.gates.with.sha, '${{ needs.proof.outputs.sha }}');
  assert.deepEqual(workflow.jobs.publish.needs, ['proof', 'gates']);
  const gates = load(readFileSync(join(root, '.github/workflows/gates.yml'), 'utf8')).jobs.predicate;
  assert.equal(gates.outputs.result, '${{ steps.predicate.outputs.verdict }}', 'github-script owns its own result output');
  const baseline = gates.steps.find(step => step.run?.includes('GATES_BASE'));
  assert.match(baseline.run, /^base="\$\(node deploy\/ci\/api-compat.mjs base\)"$/m, 'a failed baseline lookup fails the step');
  assert.ok(!baseline.run.includes('tools.py'), 'installed tools reach PATH only in later steps');
  assert.match(workflow.jobs.publish.concurrency.group, /matrix.channel/);
  assert.equal(workflow.jobs.publish.concurrency['cancel-in-progress'], false);
  const permissions = workflow.jobs.publish.permissions;
  assert.equal(permissions['id-token'], 'write');
  assert.equal(permissions.packages, 'write');
  assert.equal(permissions.actions, 'read');
  assert.equal(permissions.attestations, 'write');
  assert.match(workflow.jobs.proof.if, /workflow_run.head_repository.full_name == github.repository/);
  assert.match(workflow.jobs.proof.if, /workflow_run.event == 'push'/);
  assert.match(workflow.jobs.proof.if, /workflow_run.head_branch == 'dev'/);
  const source = readFileSync(join(root, '.github/workflows/promote.yml'), 'utf8');
  assert.doesNotMatch(source, /secrets\.|kubeconfig|aws-actions|azure\/|google-github-actions/i);
  assert.match(source, /fetch-depth: 0/);
  assert.match(source, /publishEnvironment/);
});
