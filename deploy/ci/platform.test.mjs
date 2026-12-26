// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, cpSync, existsSync, mkdirSync, mkdtempSync, writeFileSync, symlinkSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { test } from 'node:test';
import yaml from 'js-yaml';
import { backoff, outage } from './cosign-retry.mjs';
import { pod, refusals } from './fixtures.mjs';
import { rolloutProgressDeadlineSeconds } from './rollout-deadline.mjs';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const read = path => readFileSync(join(root, path), 'utf8');

test('native builds cannot publish or sign a PR; only dev pushes publish', () => {
  const wf = yaml.load(read('.github/workflows/platform.yml'));
  assert.deepEqual(wf.on.push.branches, ['dev']);
  for (const event of ['pull_request', 'merge_group', 'workflow_dispatch', 'schedule']) assert.ok(event in wf.on);
  assert.deepEqual(wf.permissions, {});
  assert.deepEqual(wf.jobs.build.strategy.matrix.include, [
    { arch: 'amd64', runner: 'ubuntu-24.04' }, { arch: 'arm64', runner: 'ubuntu-24.04-arm' },
  ]);
  const build = new Function('github', `return ${wf.jobs.build.if}`);
  for (const event of ['pull_request', 'merge_group', 'push', 'workflow_dispatch', 'schedule'])
    assert.equal(build({event_name:event}), ['merge_group', 'push'].includes(event), event);
  for (const [name, job] of Object.entries(wf.jobs)) {
    for (const step of job.steps ?? []) {
      // The two local actions have their own test below.
      if (step.uses && !/^\.\/\.github\/actions\/(down|up)load$/.test(step.uses)) assert.match(step.uses, /^(actions\/[^@]+|step-security\/harden-runner)@[a-f0-9]{40}$/);
      assert.doesNotMatch(step.run ?? '', /qemu|curl[^\n]+\|\s*(sh|bash)/i);
    }
    if (job.permissions?.['id-token'] === 'write' || job.permissions?.packages === 'write') {
      assert.match(job.if, /github.event_name == 'push' && github.ref == 'refs\/heads\/dev'/, name);
    }
  }
  assert.match(JSON.stringify(wf.jobs.build), /type=gha/);
  assert.match(JSON.stringify(wf.jobs.build), /--cache-from/);
  assert.match(JSON.stringify(wf.jobs.validate), /validate\.sh/);
  assert.match(JSON.stringify(wf.jobs.validate), /admission\.mjs/);
  assert.ok(wf.jobs.publish.steps.some(s => s.uses?.startsWith('actions/attest-build-provenance@') && s.with['push-to-registry'] === true));
  assert.ok(wf.jobs.publish.steps.some(s => s.uses?.startsWith('actions/attest-sbom@') && s.with['push-to-registry'] === true));
  assert.match(JSON.stringify(wf.jobs.publish), /flux push artifact/);
  assert.match(wf.jobs.publish.steps.find(s => s.id === 'image').run, /node deploy\/ci\/cosign-retry\.mjs cosign sign --yes "\$\{IMAGE\}@\$\{digest\}"/);
  assert.match(wf.jobs.publish.steps.find(s => s.id === 'artifact').run, /node deploy\/ci\/cosign-retry\.mjs cosign sign --yes "\$\{DEPLOY\}@\$\{digest\}"/);
  assert.deepEqual(wf.jobs['exit-test'].strategy.matrix.runner, ['ubuntu-24.04', 'ubuntu-24.04-arm']);
  assert.match(wf.jobs['exit-test'].if, /schedule/);
  assert.match(wf.jobs['exit-test'].if, /workflow_dispatch/);
});

test('platform-ok sums up every platform check that runs before a merge, and passes only the skips each event expects', () => {
  const {jobs} = yaml.load(read('.github/workflows/platform.yml'));
  const summary = jobs['platform-ok'];
  assert.equal(summary.name, 'platform-ok');
  assert.equal(summary.if, 'always()', 'a skipped summary would pass as a required check and fail every promotion');
  // What each event really runs, from the jobs' own conditions.
  const results = event => {
    const done = {};
    for (const [id, job] of Object.entries(jobs)) {
      if (id === 'platform-ok') continue;
      const needed = [job.needs ?? []].flat();
      const runs = new Function('github', 'needs', 'always', 'cancelled', `return ${String(job.if ?? true).replace(/needs\.([\w-]+)/g, "needs['$1']")}`)(
        {event_name:event, ref:'refs/heads/dev', ref_name:'dev', event:{repository:{default_branch:'dev'}}},
        Object.fromEntries(needed.map(name => [name, {result:done[name]}])), () => true, () => false);
      done[id] = runs && (job.if?.includes('always()') || needed.every(name => done[name] === 'success')) ? 'success' : 'skipped';
    }
    return done;
  };
  const before = ['pull_request', 'merge_group'].flatMap(event => Object.entries(results(event)).filter(([, result]) => result === 'success').map(([id]) => id));
  assert.deepEqual([...summary.needs].sort(), [...new Set(before)].sort());
  const step = summary.steps.at(-1);
  assert.equal(step.env.NEEDS, '${{ toJSON(needs) }}');
  const verdict = (event, needs) => spawnSync('bash', ['-e', '-c', step.run], {encoding:'utf8', env:{...process.env, GITHUB_EVENT_NAME:event,
    NEEDS:JSON.stringify(Object.fromEntries(Object.entries(needs).map(([id, result]) => [id, {result, outputs:{}}])))}});
  for (const event of ['pull_request', 'merge_group', 'push', 'schedule', 'workflow_dispatch']) {
    const all = results(event), needs = Object.fromEntries(summary.needs.map(id => [id, all[id]]));
    const passed = verdict(event, needs);
    assert.equal(passed.status, 0, `${event}: ${passed.stderr}`);
    for (const id of summary.needs) for (const result of ['success', 'failure', 'cancelled', 'skipped']) {
      if (result === needs[id]) continue;
      const refused = verdict(event, {...needs, [id]:result});
      assert.notEqual(refused.status, 0, `${event}: ${id} ${result}`);
      assert.match(refused.stderr, new RegExp(`${id}: ${result}`), 'the summary names the check');
    }
  }
});

test('an image push the registry fails is tried again, and one that keeps failing stops the publish', () => {
  const {run} = yaml.load(read('.github/workflows/platform.yml')).jobs.publish.steps.find(s => s.id === 'image');
  const publish = failures => {
    const dir = mkdtempSync(join(tmpdir(), 'image-push-'));
    try {
      symlinkSync(join(root, 'deploy'), join(dir, 'deploy'));
      const stub = (name, body) => writeFileSync(join(dir, name), `#!/usr/bin/env bash\n${body}\n`, {mode:0o755});
      stub('flux', 'echo "MANIFEST_UNKNOWN" >&2; exit 1');
      stub('sleep', 'echo "sleep $*" >> calls');
      // The registry answers "unknown blob" for the arm64 image's first pushes.
      stub('docker', `[[ "$1" == push ]] || exit 0
echo "push \${2##*-}" >> calls
[[ "$2" == example/image:*arm64 ]] || exit 0
(( $(grep -c '^push arm64$' calls) > ${failures} )) || { echo "unknown blob" >&2; exit 1; }`);
      // The step is followed as far as the merged index.
      stub('buildx', `[[ "$2" == inspect ]] && { echo '{"digest":"sha256:d"}'; exit 0; }
echo index >> calls; exit 7`);
      const {status} = spawnSync('bash', ['-e', '-o', 'pipefail', '-c', run], {cwd:dir, encoding:'utf8', env:{
        ...process.env, PATH:`${dir}:${process.env.PATH}`, IMAGE:'example/image', DEPLOY:'ghcr.io/example/deploy',
        GITHUB_SHA:'sha', GITHUB_RUN_ID:'1'}});
      return {status, calls:readFileSync(join(dir, 'calls'), 'utf8').trim().split('\n')};
    } finally { rmSync(dir, {recursive:true, force:true}); }
  };
  const amd64 = ['push amd64', 'push amd64'];
  assert.deepEqual(publish(0), {status:7, calls:[...amd64, 'push arm64', 'push arm64', 'index']});
  assert.deepEqual(publish(2), {status:7, calls:[...amd64, 'push arm64', 'sleep 10', 'push arm64', 'sleep 30', 'push arm64', 'push arm64', 'index']});
  assert.deepEqual(publish(9), {status:1, calls:[...amd64, 'push arm64', 'sleep 10', 'push arm64', 'sleep 30', 'push arm64']});
});

test('a registry that throttles every call of the image step once changes nothing it publishes', () => {
  const {run} = yaml.load(read('.github/workflows/platform.yml')).jobs.publish.steps.find(s => s.id === 'image');
  const publish = (throttled, previous = '') => {
    const dir = mkdtempSync(join(tmpdir(), 'image-throttled-'));
    try {
      symlinkSync(join(root, 'deploy'), join(dir, 'deploy'));
      writeFileSync(join(dir, 'tool'), `#!/usr/bin/env node
const fs = require('node:fs'), path = require('node:path');
const tool = path.basename(process.argv[1]), a = process.argv.slice(2), call = [tool, ...a].join(' ');
if (tool === 'docker') process.exit();
const before = fs.readFileSync('calls', 'utf8').split('\\n').filter(line => line === call).length;
fs.appendFileSync('calls', call+'\\n');
if (tool === 'flux' && process.env.PREVIOUS) { console.error(process.env.PREVIOUS); process.exit(1); }
if (before < Number(process.env.THROTTLED)) { console.error('GET https://ghcr.io/v2/: TOOMANYREQUESTS: retry-after: 2.404µs, allowed: 44000/minute'); process.exit(1); }
if (tool === 'flux') fs.writeFileSync('.tmp/previous/revision.json', '{"image":"previous"}');
if (a.includes('--raw')) console.log('{"manifests":[{"platform":{"os":"linux","architecture":"amd64"}},{"platform":{"os":"linux","architecture":"arm64"}}]}');
else if (a[1] === 'inspect') console.log('{"digest":"sha256:d"}');
if (tool === 'syft') fs.writeFileSync(a.at(-1).split('=')[1], JSON.stringify({spdxVersion:'SPDX-2.3',name:'sbom',documentNamespace:'example'}));
`, {mode:0o755});
      for (const tool of ['docker', 'flux', 'buildx', 'cosign', 'syft']) symlinkSync('tool', join(dir, tool));
      writeFileSync(join(dir, 'curl'), '#!/bin/sh\nprintf 200\n', {mode:0o755});
      writeFileSync(join(dir, 'calls'), '');
      const result = spawnSync('bash', ['-e', '-c', run], {cwd:dir, encoding:'utf8', env:{
        ...process.env, NODE_OPTIONS:'--import=data:text/javascript,Atomics.wait=()=>0', PATH:`${dir}:${process.env.PATH}`,
        THROTTLED:throttled, PREVIOUS:previous, IMAGE:'example/image', DEPLOY:'ghcr.io/example/deploy', GITHUB_SHA:'sha', GITHUB_RUN_ID:'1',
        GITHUB_REPOSITORY_OWNER:'example', GITHUB_OUTPUT:join(dir, 'output')}});
      const saved = file => existsSync(join(dir, file)) ? readFileSync(join(dir, file), 'utf8') : null;
      return {...result, calls:saved('calls').trim().split('\n'), published:['output', '.tmp/index.json', '.tmp/previous-revision.json', '.tmp/sbom.json'].map(saved)};
    } finally { rmSync(dir, {recursive:true, force:true}); }
  };
  const quiet = publish(0), slow = publish(1);
  assert.equal(quiet.status, 0, quiet.stderr);
  assert.equal(slow.status, 0, slow.stderr);
  assert.deepEqual(slow.published, quiet.published);
  assert.equal(slow.published[2], '{"image":"previous"}');
  // The step looks some digests up twice, so distinct calls are compared.
  assert.deepEqual([...new Set(slow.calls)], [...new Set(quiet.calls)], 'a repeated write names the same tag and digests');
  assert.equal(slow.calls.length, quiet.calls.length + new Set(quiet.calls).size);
  // A throttled reply's retry time can hold the digits 404, which must not read as an absent package.
  const lost = publish(9);
  assert.notEqual(lost.status, 0, 'an unreadable previous artifact is not a first publish');
  assert.equal(lost.published[2], null);
  const first = publish(0, 'GET https://ghcr.io/v2/example/deploy/manifests/shadow: MANIFEST_UNKNOWN: manifest unknown');
  assert.equal(first.status, 0, first.stderr);
  assert.equal(first.published[2], '{}\n');
});

test('every step that runs a script of this repository on Node follows the setup of the pinned version', () => {
  // A runner image brings whatever Node it was built with, and the retry wrapper does nothing on one before 24.2.
  const runsScript = /\bnode (?:-\S+ )*[\w./-]+\.(?:[cm]?js|ts)\b/;
  const missing = [];
  let scripts = 0;
  for (const file of readdirSync(join(root, '.github/workflows')).filter(file => /\.ya?ml$/.test(file))) {
    for (const [name, job] of Object.entries(yaml.load(read(`.github/workflows/${file}`)).jobs)) {
      (job.steps ?? []).forEach((step, index) => {
        if (!runsScript.test(step.run ?? '')) return;
        scripts += 1;
        if (!job.steps.slice(0, index).some(setup => setup.uses?.startsWith('actions/setup-node@') &&
          setup.with['node-version-file'] === '.node-version' && (setup.if === undefined || setup.if === step.if)))
          missing.push(`${file} ${name}: ${step.name ?? step.run}`);
      });
    }
  }
  assert.ok(scripts > 0);
  assert.deepEqual(missing, []);
});

test('every upload and every download is tried twice by a shared action, and fails when the second try fails too', () => {
  const direct = {
    upload: step => /^actions\/upload-artifact@/i.test(step.uses ?? ''),
    download: step => /^actions\/download-artifact@/i.test(step.uses ?? ''),
  };
  const retried = (kind, steps, where) => {
    assert.deepEqual(steps.map(direct[kind]), [true, false, true], where);
    const [first, wait, second] = steps;
    const failed = `steps.${first.id}.outcome == 'failure'`;
    assert.match(first.uses, /@[0-9a-f]{40}$/, where);
    assert.equal(first['continue-on-error'], true, `${where}: a first failure must reach the second try`);
    assert.deepEqual([wait.if, wait.run, second.if, second.uses], [failed, 'sleep 30', failed, first.uses], where);
    assert.equal(second['continue-on-error'], undefined, `${where}: a second failure must fail the job`);
    assert.deepEqual(second.with, kind === 'upload' ? {...first.with, overwrite:true} : first.with, where);
    return first;
  };
  const shared = Object.fromEntries(Object.keys(direct).map(kind => {
    const {inputs, runs} = yaml.load(read(`.github/actions/${kind}/action.yml`));
    const {if:condition, with:passed} = retried(kind, runs.steps, `shared ${kind}`);
    assert.equal(condition, undefined, `${kind}: the condition of the calling step decides alone`);
    assert.deepEqual(passed, Object.fromEntries(Object.keys(inputs).map(input => [input, `\${{ inputs.${input} }}`])));
    return [`./.github/actions/${kind}`, inputs];
  }));

  // The one direct download: the cache may be missing, and its two minutes leave no room for a second try.
  const [cacheFile, cacheJob] = ['ci.yml', 'backend-cache'];
  const called = new Set();
  for (const file of readdirSync(join(root, '.github/workflows')).filter(file => /\.ya?ml$/.test(file))) {
    const workflow = yaml.load(read(`.github/workflows/${file}`));
    for (const [name, {steps = [], permissions = workflow.permissions}] of Object.entries(workflow.jobs)) {
      const where = `${file} ${name}`;
      const checkout = steps.findIndex(step => step.uses?.startsWith('actions/checkout@'));
      steps.forEach((step, index) => {
        if (!step.uses?.startsWith('./')) return;
        assert.ok(step.uses in shared, `${where}: this test reads no other local action than ${Object.keys(shared)}`);
        called.add(step.uses);
        assert.ok(checkout >= 0 && checkout < index, `${where}: a local action needs the checkout first`);
        assert.equal(steps[checkout].if, undefined, `${where}: a checkout without a condition`);
        for (const key of ['path', 'sparse-checkout', 'repository']) assert.equal(steps[checkout].with?.[key], undefined, `${where}: checkout ${key}`);
        for (const input of Object.keys(step.with)) assert.ok(input in shared[step.uses], `${where}: ${input}`);
        if (step.with['run-id'] === undefined && step.with['github-token'] === undefined) return;
        assert.ok(step.with['run-id'] && step.with['github-token'], `${where}: another run needs its id and a token`);
        assert.ok(['read', 'write'].includes(permissions?.actions), `${where}: another run needs actions: read`);
      });
      // Only a job without a checkout may call an action itself, with the same two tries.
      for (const [kind, isDirect] of Object.entries(direct)) {
        const own = steps.findIndex(isDirect);
        if (own < 0) continue;
        if (kind === 'download' && file === cacheFile && name === cacheJob) {
          const {'continue-on-error':mayFail, 'timeout-minutes':minutes} = steps[own];
          assert.deepEqual([steps.filter(isDirect).length, mayFail, minutes], [1, true, 2], where);
          continue;
        }
        assert.equal(checkout, -1, `${where}: use ./.github/actions/${kind}`);
        assert.equal(steps.filter(isDirect).length, 2, where);
        retried(kind, steps.slice(own, own + 3), where);
      }
    }
  }
  assert.deepEqual([...called].sort(), Object.keys(shared).sort());
});

test('every GitHub attestation retries through a transparency-log outage and its last try fails the job', () => {
  // `conclusion` reads success under continue-on-error, so only `outcome` can guard a retry.
  const failed = id => `steps.${id}.outcome == 'failure'`;
  const sameTry = (a, b) => a?.uses === b.uses && isDeepStrictEqual(a.with, b.with);
  const gated = new Set(Object.values(JSON.parse(read('deploy/gates.json')).checks).flat().map(gate => gate.step).filter(Boolean));
  let tries = 0;
  for (const file of readdirSync(join(root, '.github/workflows')).filter(file => /\.ya?ml$/.test(file))) {
    for (const [name, job] of Object.entries(yaml.load(read(`.github/workflows/${file}`)).jobs)) {
      (job.steps ?? []).forEach((step, index) => {
        if (!step.uses?.startsWith('actions/attest')) return;
        tries += 1;
        const where = `${file} ${name} step ${index} (${step.name ?? step.uses})`;
        if (gated.has(step.name)) assert.equal(step.if, undefined, `${where}: a release gate reads this step, so it must always run`);
        if (step['continue-on-error'] === true) {
          const [wait, retry] = job.steps.slice(index + 1, index + 3);
          assert.ok(step.id, `${where}: a try that may fail needs an id for its retry's guard`);
          assert.match(wait?.run ?? '', /^sleep \d+$/, `${where}: a wait must follow a try that may fail`);
          assert.equal(wait.if, failed(step.id), `${where}: the wait runs only after this try failed`);
          assert.ok(sameTry(retry, step), `${where}: the same action with the same inputs must follow the wait`);
          assert.equal(retry.if, failed(step.id), `${where}: the retry runs only after this try failed`);
        } else {
          const previous = job.steps[index - 2];
          assert.ok(previous?.['continue-on-error'] === true && sameTry(previous, step) && step.if === failed(previous.id),
            `${where}: an attestation is either a try with continue-on-error and a retry, or the last try guarded by the previous try's failure`);
        }
      });
    }
  }
  assert.ok(tries > 0, 'no attestation steps found');
});

test('exit tests require four proofs across both native architectures on every platform run', () => {
  const wf = yaml.load(read('.github/workflows/platform.yml'));
  assert.deepEqual(wf.jobs['exit-test'].strategy.matrix.repetition, [1, 2]);
});

test('the image ships the real API, worker and migrations without development features', () => {
  const dockerfile = read('deploy/images/console.Dockerfile');
  assert.match(dockerfile, /RUN cargo fetch --locked\nRUN --network=none cargo build --locked --release -p console-app --bin console-app --offline/);
  assert.doesNotMatch(dockerfile, /--features.*(?:dev-auth|e2e-test-support)/);
  assert.match(dockerfile, /COPY --from=web.*dist/);
  assert.match(dockerfile, /RUN --network=none npm run build -w @console\/web -w @console\/ops\n/);
  assert.doesNotMatch(dockerfile, /npm run build\n/);
  assert.match(dockerfile, /USER 65532:65532/);
  assert.match(dockerfile, /COPY third-party\/rust\/vendor \/src\/third-party\/rust\/vendor/);
  const lock = JSON.parse(read('deploy/versions.json'));
  for (const name of ['node', 'rust', 'runtime']) assert.match(lock.images[name], /@sha256:[a-f0-9]{64}$/);
  assert.match(dockerfile, /ARG RUST_IMAGE/);
});

test('Flux waits for database and digest-named migration before starting the app', () => {
  const docs = yaml.loadAll(read('deploy/reconcile/kustomizations.yaml'));
  const app = docs.find(d => d.metadata.name === 'console-app');
  const database = docs.find(d => d.metadata.name === 'console-database');
  const migrate = docs.find(d => d.metadata.name === 'console-migrate');
  assert.ok(app.spec.dependsOn.some(d => d.name === 'console-migrate'));
  assert.ok(migrate.spec.dependsOn.some(d => d.name === 'console-database'));
  const databaseReady = database.spec.healthCheckExprs.find(e => e.kind === 'Cluster');
  assert.match(databaseReady.current, /conditions\.exists\(.+type == 'Ready'.+status == 'True'/);
  assert.match(databaseReady.inProgress, /!.*conditions\.exists/);
  assert.equal(migrate.spec.wait, true);
  assert.equal(app.spec.prune, true);
  assert.ok(app.spec.healthCheckExprs.some(e => e.kind === 'Rollout'));
  const source = yaml.load(read('deploy/source/oci.yaml'));
  assert.equal(source.spec.verify.provider, 'cosign');
  assert.match(source.spec.verify.matchOIDCIdentity[0].issuer, /token\\.actions\\.githubusercontent\\.com/);
});

function evaluate(value) {
  const dir = mkdtempSync(join(tmpdir(), 'platform-policy-'));
  try {
    const file = join(dir, 'fixture.json');
    writeFileSync(file, JSON.stringify(value));
    try { return execFileSync('conftest', ['test', file, '-p', join(root, 'deploy/policies/conftest'), '--output', 'json'], { encoding: 'utf8' }); }
    catch (error) { if (error.status !== 1) throw error; return error.stdout; }
  } finally { rmSync(dir, { recursive: true, force: true }); }
}
test('hardened pods are accepted by the actual OPA policy', () => {
  const result = JSON.parse(evaluate(pod()));
  assert.equal(result.flatMap(r => r.failures ?? []).length, 0);
});
test('PLAT_IMAGE_DIGEST: pod policies accept version tags only with a digest in every container list', () => {
  const policy = yaml.loadAll(read('deploy/policies/admission.yaml')).find(doc => doc.kind === 'ValidatingAdmissionPolicy');
  const expression = policy.spec.validations.find(v => v.message.startsWith('PLAT_IMAGE_DIGEST:')).expression;
  const pattern = new RegExp(expression.match(/matches\('([^']+)'\)/)[1]);
  for (const field of ['containers', 'initContainers', 'ephemeralContainers']) {
    const fixture = pod();
    fixture.spec[field] = [structuredClone(fixture.spec.containers[0])];
    const container = fixture.spec[field][0];
    container.image = `registry.invalid:5000/postgresql:18.6-standard-trixie@sha256:${'a'.repeat(64)}`;
    assert.ok(pattern.test(container.image), 'server admission must accept tagged digests');
    assert.equal(JSON.parse(evaluate(fixture)).flatMap(r => r.failures ?? []).length, 0);
    for (const invalid of ['postgres:18.6', container.image.slice(0, -1), container.image + 'a', container.image.replace('@sha256:', '@sha512:')]) {
      container.image = invalid;
      assert.equal(pattern.test(invalid), false);
      assert.match(evaluate(fixture), /PLAT_IMAGE_DIGEST/);
    }
  }
});
for (const [code, mutate] of Object.entries(refusals)) test(`${code}: refuses the unsafe pod and init container`, () => {
  const fixture = pod(); mutate(fixture);
  assert.match(evaluate(fixture), new RegExp(code));
  if (fixture.spec.containers[0].image !== pod().spec.containers[0].image || ['PLAT_READ_ONLY', 'PLAT_RESOURCES', 'PLAT_PRIVILEGE'].includes(code)) {
    fixture.spec.initContainers = fixture.spec.containers;
    fixture.spec.containers = pod().spec.containers;
    assert.match(evaluate(fixture), new RegExp(code));
  }
});

for (const [name, code, mutate] of [
  ['privileged', 'PLAT_PRIVILEGE', c => { c.securityContext.privileged = true; }],
  ['added capabilities', 'PLAT_PRIVILEGE', c => { c.securityContext.capabilities.add = ['NET_ADMIN']; }],
  ['ALL not dropped', 'PLAT_PRIVILEGE', c => { c.securityContext.capabilities.drop = []; }],
  ['root UID', 'PLAT_NON_ROOT', c => { c.securityContext.runAsUser = 0; }],
  ['non-root disabled', 'PLAT_NON_ROOT', c => { c.securityContext.runAsNonRoot = false; }],
]) test(`${code}: independently refuses ${name} in every container list`, () => {
  for (const field of ['containers', 'initContainers', 'ephemeralContainers']) {
    const fixture = pod();
    const container = structuredClone(fixture.spec.containers[0]);
    mutate(container);
    fixture.spec[field] = [container];
    assert.match(evaluate(fixture), new RegExp(code));
  }
});

test('PLAT_IMAGE_DIGEST: database images independently require a digest', () => {
  const fixture = {apiVersion:'postgresql.cnpg.io/v1', kind:'Cluster', metadata:{name:'db'}, spec:{imageName:JSON.parse(read('deploy/versions.json')).images.postgres}};
  assert.equal(JSON.parse(evaluate(fixture)).flatMap(r => r.failures ?? []).length, 0);
  fixture.spec.imageName = `registry.invalid:5000/postgresql:18.6-standard-trixie@sha256:${'a'.repeat(64)}`;
  assert.equal(JSON.parse(evaluate(fixture)).flatMap(r => r.failures ?? []).length, 0, 'a version tag must preserve the digest pin');
  fixture.spec.imageName = 'postgres:latest';
  assert.match(evaluate(fixture), /PLAT_IMAGE_DIGEST/);
  fixture.spec.imageName = 'postgres:18.6';
  assert.match(evaluate(fixture), /PLAT_IMAGE_DIGEST/);
});

// CNPG v1.30.1 validateImageName uses machinery v0.6.0 reference.Tag and version.FromTag:
// https://github.com/cloudnative-pg/cloudnative-pg/blob/v1.30.1/internal/webhook/v1/cluster_webhook.go
// https://github.com/cloudnative-pg/machinery/blob/v0.6.0/pkg/postgres/version/version.go
function cnpgVersion(imageName) {
  const tag = imageName.split('@')[0].split('/').at(-1).split(':')[1] ?? '';
  assert.ok(tag && tag !== 'latest', 'CNPG imageName needs a version tag to detect upgrades');
  const version = tag.match(/^(?:[0-9]\.?)+/)?.[0];
  assert.ok(version, 'CNPG invalid version tag');
  const [major, minor = '0'] = version.split('.');
  for (const part of [major, minor]) assert.ok(/^[0-9]+$/.test(part) && BigInt(part) <= (1n << 63n) - 1n, 'CNPG invalid version component');
  return [Number(major), Number(minor)];
}

test('CNPG image validation accepts version tags and refuses digest-only, latest and invalid versions', () => {
  for (const [tag, version] of [['18.6-standard-trixie',[18,6]], ['14',[14,0]], ['13.3.2.1-1',[13,3]], ['17beta1',[17,0]]]) {
    assert.deepEqual(cnpgVersion(`registry.invalid:5000/postgresql:${tag}@sha256:${'a'.repeat(64)}`), version);
  }
  for (const tag of ['', ':latest', ':stable', ':v18.6', ':18.-trixie', ':99999999999999999999']) {
    assert.throws(() => cnpgVersion(`registry.invalid:5000/postgresql${tag}@sha256:${'a'.repeat(64)}`), /CNPG/);
  }
});

for (const environment of ['exit-test', 'template']) test(`${environment}: rendered images pass CNPG validation and Rollout derives its abort deadline`, () => {
  const dir = mkdtempSync(join(tmpdir(), 'platform-cnpg-'));
  try {
    execFileSync(process.execPath, ['deploy/ci/render.mjs', environment, `example.invalid/console@sha256:${'a'.repeat(64)}`, dir], {cwd:root});
    const resources = yaml.loadAll(readFileSync(join(dir, 'app/resources.yaml'), 'utf8'));
    const rollout = resources.find(doc => doc.kind === 'Rollout');
    const config = JSON.parse(read(`deploy/clusters/${environment}/platform.json`));
    assert.equal(rollout.spec.progressDeadlineAbort, true);
    const deployment = resources.find(doc => doc.kind === rollout.spec.workloadRef.kind && doc.metadata.name === rollout.spec.workloadRef.name);
    const startupBudget = Math.max(...deployment.spec.template.spec.containers.map(c => c.startupProbe.failureThreshold * c.startupProbe.periodSeconds));
    assert.ok(rollout.spec.progressDeadlineSeconds >= startupBudget, 'emitted deadline must protect a healthy slow start');
    assert.ok(!('rolloutProgressDeadlineSeconds' in config), 'environments configure only a margin');
    assert.equal(rollout.spec.progressDeadlineSeconds, rolloutProgressDeadlineSeconds(rollout, resources, config.rolloutProgressDeadlineMarginSeconds));
    assert.ok(rollout.spec.progressDeadlineSeconds > (rollout.spec.minReadySeconds ?? 0), 'Argo requires the deadline to exceed minReadySeconds');
    const derivedDeadline = rolloutProgressDeadlineSeconds(rollout, resources, 0);
    assert.ok(derivedDeadline >= startupBudget, 'shared derivation must protect the rendered startup budget');
    assert.equal(rolloutProgressDeadlineSeconds(rollout, resources, 7), derivedDeadline + 7, 'environment policy supplies only the margin');
    const groups = environment === 'exit-test' ? ['database', 'tests/restore'] : ['database'];
    for (const group of groups) {
      const clusters = yaml.loadAll(readFileSync(join(dir, group, 'resources.yaml'), 'utf8')).filter(doc => doc.kind === 'Cluster');
      assert.equal(clusters.length, group === 'tests/restore' ? 2 : 1);
      for (const cluster of clusters) {
        assert.equal(cluster.spec.imageName, JSON.parse(read('deploy/versions.json')).images.postgres);
        cnpgVersion(cluster.spec.imageName);
      }
      if (group === 'tests/restore') {
        const [current, stale] = clusters;
        assert.deepEqual(current.spec.bootstrap.recovery, {source:'console-db'});
        assert.equal(stale.spec.bootstrap.recovery.recoveryTarget.targetLSN, '${BEFORE_ERASURE_LSN}');
        for (const cluster of clusters) assert.equal(cluster.spec.postgresql.pg_hba[0], 'host console all all reject');
      }
    }
  } finally { rmSync(dir, {recursive:true,force:true}); }
});

test('PLAT_ROLLOUT_DEADLINE: renderer refuses invalid margins and a legacy deadline below startup before writing output', () => {
  const dir = mkdtempSync(join(tmpdir(), 'platform-deadline-'));
  try {
    cpSync(join(root, 'deploy'), join(dir, 'deploy'), {recursive:true});
    symlinkSync(join(root, 'node_modules'), join(dir, 'node_modules'));
    const config = JSON.parse(read('deploy/clusters/exit-test/platform.json'));
    delete config.rolloutProgressDeadlineSeconds;
    for (const margin of [undefined, null, -1, -200, 1.5, '5', Number.MAX_SAFE_INTEGER]) {
      writeFileSync(join(dir, 'deploy/clusters/exit-test/platform.json'), JSON.stringify({...config, rolloutProgressDeadlineMarginSeconds:margin}));
      assert.throws(() => execFileSync(process.execPath, ['deploy/ci/render.mjs', 'exit-test', `example.invalid/console@sha256:${'a'.repeat(64)}`, 'out'], {cwd:dir,stdio:'pipe'}),
        error => error.status === 1 && error.stderr.toString().includes('PLAT_ROLLOUT_DEADLINE'));
      assert.equal(existsSync(join(dir, 'out')), false, 'invalid budgets must not leave a deployable artifact');
    }
    delete config.rolloutProgressDeadlineMarginSeconds;
    for (const margin of [undefined, 0]) {
      writeFileSync(join(dir, 'deploy/clusters/exit-test/platform.json'), JSON.stringify({...config, rolloutProgressDeadlineSeconds:60, rolloutProgressDeadlineMarginSeconds:margin}));
      assert.throws(() => execFileSync(process.execPath, ['deploy/ci/render.mjs', 'exit-test', `example.invalid/console@sha256:${'a'.repeat(64)}`, 'out'], {cwd:dir,stdio:'pipe'}),
        error => error.status === 1 && error.stderr.toString().includes('PLAT_ROLLOUT_DEADLINE'));
      assert.equal(existsSync(join(dir, 'out')), false);
    }
  } finally { rmSync(dir, {recursive:true,force:true}); }
});

test('PLAT_ROLLOUT_DEADLINE: renderer refuses a deadline equal to minReadySeconds before writing output', () => {
  const dir = mkdtempSync(join(tmpdir(), 'platform-min-ready-'));
  try {
    cpSync(join(root, 'deploy'), join(dir, 'deploy'), {recursive:true});
    symlinkSync(join(root, 'node_modules'), join(dir, 'node_modules'));
    const path = join(dir, 'deploy/base/app/api.yaml');
    const docs = yaml.loadAll(readFileSync(path, 'utf8'));
    for (const container of docs.find(doc => doc.kind === 'Deployment').spec.template.spec.containers) {
      delete container.startupProbe;
      delete container.readinessProbe;
    }
    const rollout = docs.find(doc => doc.kind === 'Rollout');
    rollout.spec.minReadySeconds = 20;
    rollout.spec.strategy.canary.steps = [{setWeight:100}];
    writeFileSync(path, docs.map(doc => yaml.dump(doc)).join('---\n'));
    assert.throws(() => execFileSync(process.execPath, ['deploy/ci/render.mjs', 'exit-test', `example.invalid/console@sha256:${'a'.repeat(64)}`, 'out'], {cwd:dir,stdio:'pipe'}),
      error => error.status === 1 && error.stderr.toString().includes('PLAT_ROLLOUT_DEADLINE: progressDeadlineSeconds must exceed minReadySeconds'));
    assert.equal(existsSync(join(dir, 'out')), false, 'invalid Argo timing must not leave a deployable artifact');
  } finally { rmSync(dir, {recursive:true,force:true}); }
});

test('renderer derives the deadline from changed manifest probes and the environment margin', () => {
  const dir = mkdtempSync(join(tmpdir(), 'platform-probe-budget-'));
  try {
    cpSync(join(root, 'deploy'), join(dir, 'deploy'), {recursive:true});
    symlinkSync(join(root, 'node_modules'), join(dir, 'node_modules'));
    const path = join(dir, 'deploy/base/app/api.yaml');
    const docs = yaml.loadAll(readFileSync(path, 'utf8'));
    const container = docs.find(doc => doc.kind === 'Deployment').spec.template.spec.containers[0];
    container.startupProbe.failureThreshold *= 2;
    container.readinessProbe.successThreshold = 3;
    writeFileSync(path, docs.map(doc => yaml.dump(doc)).join('---\n'));
    const config = JSON.parse(read('deploy/clusters/template/platform.json'));
    delete config.rolloutProgressDeadlineSeconds;
    config.rolloutProgressDeadlineMarginSeconds = 13;
    writeFileSync(join(dir, 'deploy/clusters/template/platform.json'), JSON.stringify(config));
    execFileSync(process.execPath, ['deploy/ci/render.mjs', 'template', `example.invalid/console@sha256:${'a'.repeat(64)}`, 'out'], {cwd:dir});
    const rendered = yaml.loadAll(readFileSync(join(dir, 'out/app/resources.yaml'), 'utf8'));
    const rollout = rendered.find(doc => doc.kind === 'Rollout');
    assert.equal(rollout.spec.progressDeadlineSeconds, rolloutProgressDeadlineSeconds(rollout, rendered, config.rolloutProgressDeadlineMarginSeconds));
    assert.ok(rollout.spec.progressDeadlineSeconds >= container.startupProbe.failureThreshold * container.startupProbe.periodSeconds);
  } finally { rmSync(dir, {recursive:true,force:true}); }
});

test('PLAT_IMAGE_DIGEST and PLAT_OVERLAY: renderer refuses tags and unknown environments before output', () => {
  for (const [environment, image, code] of [
    ['exit-test', 'example.invalid/console:latest', 'PLAT_IMAGE_DIGEST'],
    ['exit-test', `example.invalid/console:latest@sha256:${'a'.repeat(64)}`, 'PLAT_IMAGE_DIGEST'],
    ['../production', `example.invalid/console@sha256:${'a'.repeat(64)}`, 'PLAT_OVERLAY'],
  ]) {
    assert.throws(() => execFileSync(process.execPath, [join(root, 'deploy/ci/render.mjs'), environment, image, '.tmp/invalid'], {encoding:'utf8',stdio:'pipe'}), error => error.status === 1 && error.stderr.includes(code));
  }
});

test('class B executes signature and identity controls, drift, real HTTP, canary and S3 recovery', () => {
  const script = read('deploy/ci/exit-test.sh');
  for (const name of ['image-admission.mjs','stack.e2e.mjs','canary.mjs','restore.mjs']) assert.ok(script.includes(name));
  assert.match(script, /VerificationError/);
  assert.match(script, /kubectl scale deployment console-worker/);
  assert.match(script, /flux reconcile kustomization console-app/);
  const signer = yaml.load(read('.github/workflows/platform-negative-signer.yml'));
  assert.ok(signer.on.workflow_call);
  assert.match(signer.jobs.sign.if, /github.event_name == 'push' && github.ref == 'refs\/heads\/dev'/);
  const sign = signer.jobs.sign.steps.find(s => s.id === 'sign');
  assert.match(sign.run, /wrong-identity\.txt/);
  assert.match(sign.run, /certificate-identity=.*platform-negative-signer\.yml/);
  assert.match(sign.run, /cosign verify/);
  assert.match(sign.run, /cosign sign --yes "\$\{wrong\}"/);
  for (const action of ['attest-build-provenance', 'attest-sbom']) {
    assert.ok(signer.jobs.sign.steps.some(s => s.uses?.startsWith(`actions/${action}@`) && s.with['push-to-registry'] === true));
  }
  assert.match(script, /test "\$\{actual\}" = "\$\{expected\}"/);
});

test('PLAT_RENDER_GROUP: a missing bundle never passes validation by doing zero work', () => {
  const dir=mkdtempSync(join(tmpdir(),'platform-missing-'));
  try {
    assert.throws(()=>execFileSync('bash',[join(root,'deploy/ci/validate.sh'),dir],{encoding:'utf8',stdio:'pipe'}),error=>error.status===1 && error.stderr.includes('PLAT_RENDER_GROUP'));
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('a failed previous-artifact pull is printed and is bootstrap only for a missing package', () => {
  const wf = yaml.load(read('.github/workflows/platform.yml'));
  const run = wf.jobs.publish.steps.find(step => step.id === 'image').run;
  const pull = run.slice(run.indexOf('flux pull artifact'), run.indexOf('for arch in'));
  assert.match(pull, /cat \.tmp\/previous-error\.txt >&2/);
  assert.match(pull, /packages\/container\//);
  assert.match(pull, /\[\[ "\$\{code\}" == 404 \]\] \|\| \{ echo .+ exit 1; \}/);
});

for (const environment of ['exit-test','template']) test(`${environment}: rendered Barman mTLS secrets have certificate issuers and match the plugin contract`, () => {
  const dir = mkdtempSync(join(tmpdir(), 'backup-render-'));
  try {
    execFileSync(process.execPath, ['deploy/ci/render.mjs', environment, `example.invalid/console@sha256:${'a'.repeat(64)}`, dir], {cwd:root});
    const docs = yaml.loadAll(execFileSync('kustomize', ['build', join(dir,'platform')], {encoding:'utf8',maxBuffer:40*1024*1024})).filter(Boolean);
    const service = docs.find(doc=>doc.kind==='Service' && doc.metadata.name==='barman-cloud');
    const deployment = docs.find(doc=>doc.kind==='Deployment' && doc.metadata.name===service.metadata.name);
    for (const [role,usage] of [['Client','client auth'],['Server','server auth']]) {
      const secret = service.metadata.annotations[`cnpg.io/plugin${role}Secret`];
      const certificate = docs.find(doc=>doc.kind==='Certificate' && doc.metadata.namespace===service.metadata.namespace && doc.spec.secretName===secret);
      assert.ok(certificate, `${role} TLS Secret must be issued declaratively`);
      assert.ok(certificate.spec.usages.includes(usage));
      const issuer = docs.find(doc=>doc.kind===certificate.spec.issuerRef.kind && doc.metadata.name===certificate.spec.issuerRef.name && doc.metadata.namespace===certificate.metadata.namespace);
      assert.deepEqual(issuer?.spec.selfSigned, {});
      assert.ok(deployment.spec.template.spec.volumes.some(volume=>volume.secret?.secretName===secret));
      if (role==='Server') assert.ok(certificate.spec.dnsNames.includes(service.metadata.name));
    }
    assert.ok(deployment.spec.template.spec.containers[0].args.includes('--server-key=/server/tls.key'));
  } finally { rmSync(dir, {recursive:true,force:true}); }
});

// Resolve the locked images before creating the fixture. A retry must never
// start a second container or replay an archive, restore or integrity check.
// GitHub's registry shares one limit among many users and refuses at busy moments. The tries are spread over
// about two minutes, as in the publish jobs, so one busy moment does not fail the check.
function prepareArchiveImage(image, run, pause = ms => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms)) {
  assert.match(image, /@sha256:[a-f0-9]{64}$/);
  const cached = run(['image', 'inspect', '--format', '{{.Id}}', image], 5000);
  if (cached.error) throw cached.error;
  if (cached.status === 0) return;
  for (let attempt = 0; ; attempt++) {
    // The runner's Docker keeps nothing of a stopped pull, so each try is long enough to finish at a slow registry.
    const {error, status, stderr} = run(['pull', '--quiet', image], 120_000);
    if (status === 0) return;
    const again = error ? error.code === 'ETIMEDOUT' : outage.test(stderr);
    if (!again || attempt === backoff.length) throw error ?? new Error(`backup fixture image pull failed for ${image}: ${stderr}`);
    console.error(`backup fixture image pull ${attempt + 1} of ${backoff.length + 1} failed, trying again in ${backoff[attempt]}s: ${error?.code ?? stderr.trim()}`);
    pause(backoff[attempt] * 1000);
  }
}

test('backup fixture outlasts a slow or stalled registry and retries only registry outages before running any container', () => {
  const image = `example.invalid/backup@sha256:${'a'.repeat(64)}`;
  const limited = {status: 1, stderr: 'error pulling image configuration: toomanyrequests: retry-after: 572.383µs'};
  const calls = [], waits = [];
  const run = (args, timeout) => {
    assert.ok(timeout > 0 && timeout <= 120_000);
    assert.equal(args.at(-1), image);
    calls.push(args[0]);
    return calls.length < backoff.length + 2 ? limited : {status: 0};
  };
  prepareArchiveImage(image, run, ms => waits.push(ms));
  const everyWait = backoff.map(seconds => seconds * 1000);
  assert.deepEqual(calls, ['image', ...Array(backoff.length + 1).fill('pull')]);
  assert.deepEqual(waits, everyWait);
  assert.ok(everyWait.reduce((sum, ms) => sum + ms) > 60_000, 'the tries are spread over more than a minute, so one busy moment does not fail the check');
  prepareArchiveImage(image, run);
  assert.equal(calls.at(-1), 'image');
  assert.throws(() => prepareArchiveImage('example.invalid/backup:latest', run));
  // As spawnSync reports a pull that it stopped at its limit.
  const timedOut = {status: null, stderr: '', error: Object.assign(new Error('spawnSync docker ETIMEDOUT'), {code: 'ETIMEDOUT'})};
  const pull = answer => (args, timeout) => args[0] === 'image' ? {status: 1} : answer(timeout);
  // At a slow registry a passing run needed about 40 s for the pull, and a run ten minutes earlier was stopped at 45 s.
  let pulls = 0;
  prepareArchiveImage(image, pull(timeout => { pulls++; return timeout < 90_000 ? timedOut : {status: 0}; }), assert.fail);
  assert.equal(pulls, 1, 'a slow pull finishes in its first try');
  for (const stderr of ['Get "https://ghcr.io/v2/": net/http: TLS handshake timeout', 'received unexpected HTTP status: 503 Service Unavailable']) {
    const answers = [timedOut, {status: 1, stderr}, {status: 0}];
    prepareArchiveImage(image, pull(() => answers.shift()), () => {});
    assert.equal(answers.length, 0, `a stalled pull and an outage are tried again: ${stderr}`);
  }
  assert.throws(() => prepareArchiveImage(image, pull(() => { pulls++; return timedOut; }), () => {}), /ETIMEDOUT/);
  assert.equal(pulls, 1 + backoff.length + 1, 'a registry that never delivers fails after its last try');
  const failures = [];
  assert.throws(() => prepareArchiveImage(image, () => limited, ms => failures.push(ms)), /toomanyrequests/);
  assert.deepEqual(failures, everyWait);
  assert.throws(() => prepareArchiveImage(image, () => ({status: 1, stderr: 'authentication required'}), assert.fail), /authentication required/);
  assert.throws(() => prepareArchiveImage(image, () => ({error: new Error('Docker unavailable')}), assert.fail), /Docker unavailable/);
});

test('rendered object storage archives and restores WAL beyond the former two-volume ceiling', {timeout:180_000}, () => {
  // Docker must see the bind-mounted credentials, so keep the fixture under the checkout.
  mkdirSync(join(root, '.tmp'), {recursive:true});
  const dir = mkdtempSync(join(root, '.tmp', 'backup-capacity-'));
  const name = `platform-backup-${randomBytes(6).toString('hex')}`;
  const docker = args => execFileSync('docker', args, {encoding:'utf8',timeout:120_000,stdio:['pipe','pipe','pipe']});
  let networkCreated = false, containerCreated = false;
  try {
    execFileSync(process.execPath, ['deploy/ci/render.mjs', 'exit-test', `example.invalid/console@sha256:${'a'.repeat(64)}`, dir], {cwd:root});
    const docs = yaml.loadAll(readFileSync(join(dir, 'objects/resources.yaml'), 'utf8'));
    const deployment = docs.find(doc => doc.kind === 'Deployment');
    const container = deployment.spec.template.spec.containers[0];
    const job = docs.find(doc => doc.kind === 'Job').spec.template.spec.containers[0];
    const settings = docs.find(doc => doc.kind === 'ConfigMap').data;
    const store = yaml.loadAll(readFileSync(join(dir, 'database/resources.yaml'), 'utf8')).find(doc => doc.kind === 'ObjectStore');
    const endpoint = new URL(store.spec.configuration.endpointURL);
    assert.equal(new URL(store.spec.configuration.destinationPath).hostname, settings.bucket);
    const reconcile = yaml.loadAll(read('deploy/reconcile/kustomizations.yaml'));
    for (const [consumer, dependency] of [['console-objects','console-secrets'], ['console-database','console-objects']]) {
      assert.ok(reconcile.find(doc => doc.metadata.name === consumer).spec.dependsOn.some(ref => ref.name === dependency));
      assert.equal(reconcile.find(doc => doc.metadata.name === dependency).spec.wait, true);
    }
    const lock = JSON.parse(read('deploy/versions.json'));
    const sidecar = Object.entries(lock.platformImages).find(([ref]) => ref.includes('/plugin-barman-cloud-sidecar:'))[1];
    for (const image of [container.image, sidecar]) {
      prepareArchiveImage(image, (args, timeout) => spawnSync('docker', args, {encoding:'utf8',timeout}));
    }
    const access = randomBytes(16).toString('hex'), secret = randomBytes(32).toString('hex');
    const auth = {identities:[{name:'fixture',credentials:[{accessKey:access,secretKey:secret}],actions:['Admin','Read','Write','List','Tagging']}]};
    mkdirSync(join(dir, 'auth'));
    writeFileSync(join(dir, 'auth/config.json'), JSON.stringify(auth));
    const capacity = docs.find(doc => doc.kind === 'PersistentVolumeClaim').spec.resources.requests.storage;
    assert.match(capacity, /^\d+Gi$/);
    docker(['network','create',name]); networkCreated = true;
    docker(['run','--pull=never','-d','--name',name,'--network',name,'--network-alias',endpoint.hostname,
      '--user',`${deployment.spec.template.spec.securityContext.runAsUser}`,'--read-only',
      '--tmpfs',`/data:uid=${deployment.spec.template.spec.securityContext.runAsUser},size=${capacity.replace('Gi','g')}`,
      '--tmpfs','/tmp','-w',container.workingDir,'-v',`${dir}/auth:/run/s3:ro`,
      '--entrypoint',container.command[0],container.image,...container.args]); containerCreated = true;
    // Run the rendered bootstrap command with the Job's retry budget; its first attempt can precede the filer.
    let bootstrap;
    for (let attempt = 0; attempt <= docs.find(doc => doc.kind === 'Job').spec.backoffLimit; attempt++) {
      bootstrap = spawnSync('docker', ['exec','-e',`BUCKET=${settings.bucket}`,name,...job.command,...job.args], {encoding:'utf8',timeout:15_000});
      if (bootstrap.status === 0) break;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1000);
    }
    assert.equal(bootstrap.status, 0, bootstrap.stdout + bootstrap.stderr);
    const env = {AWS_ACCESS_KEY_ID:access,AWS_SECRET_ACCESS_KEY:secret,
      BACKUP_ENDPOINT:store.spec.configuration.endpointURL,BACKUP_DESTINATION:store.spec.configuration.destinationPath,
      BACKUP_COMPRESSION:store.spec.configuration.wal.compression};
    for (const item of store.spec.instanceSidecarConfiguration.env ?? []) env[item.name] = item.value;
    const result = spawnSync('docker', ['run','--pull=never','--rm','-i','--name',`${name}-client`,'--network',name,
      ...Object.entries(env).flatMap(([key,value]) => ['-e',`${key}=${value}`]),'--entrypoint','python3',sidecar,'-'], {
      encoding:'utf8',timeout:120_000,input:`import hashlib, os, pathlib, subprocess
payload = os.urandom(16 * 1024 * 1024)
digest = hashlib.sha256(payload).digest()
destination = os.environ['BACKUP_DESTINATION']
endpoint = ['--endpoint-url', os.environ['BACKUP_ENDPOINT']]
for index in range(1, 13):
    wal = pathlib.Path('/tmp/0000000100000000%08X' % index)
    wal.write_bytes(payload)
    subprocess.run(['barman-cloud-wal-archive', '--' + os.environ['BACKUP_COMPRESSION'], *endpoint, destination, 'console-db', str(wal)], check=True)
    wal.unlink()
    subprocess.run(['barman-cloud-wal-restore', *endpoint, destination, 'console-db', wal.name, str(wal)], check=True)
    assert hashlib.sha256(wal.read_bytes()).digest() == digest, 'restored WAL differs'
    wal.unlink()
    print('restored WAL', index, flush=True)
`,
    });
    const logs = spawnSync('docker', ['logs',name], {encoding:'utf8',timeout:10_000});
    assert.equal(result.status, 0, `${result.stdout}\n${result.stderr}\n${logs.stdout}\n${logs.stderr}`);
    assert.equal(result.stdout.trim().split('\n').length, 12, 'every archived WAL must be restored and compared');
  } finally {
    spawnSync('docker', ['rm','-f',`${name}-client`], {stdio:'ignore',timeout:10_000});
    if (containerCreated) spawnSync('docker', ['rm','-f',name], {stdio:'ignore',timeout:10_000});
    if (networkCreated) spawnSync('docker', ['network','rm',name], {stdio:'ignore',timeout:10_000});
    rmSync(dir, {recursive:true,force:true});
  }
});
