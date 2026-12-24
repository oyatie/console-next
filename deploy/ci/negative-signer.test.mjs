// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import yaml from 'js-yaml';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const read = path => readFileSync(join(root, path), 'utf8');
const signer = yaml.load(read('.github/workflows/platform-negative-signer.yml'));
const run = signer.jobs.sign.steps.find(step => step.id === 'sign').run;
const digest = `sha256:${'a'.repeat(64)}`;
const repository = 'ghcr.io/example/console';
const unsigned = `${repository}/console-unsigned@${digest}`;
const wrong = `${repository}/console-wrong-identity@${digest}`;
const bundleDigest = `sha256:${'b'.repeat(64)}`;
const artifact = `oci://${repository}/console-deploy@${bundleDigest}`;

function sign(failure = '', throttled = '') {
  const dir = mkdtempSync(join(tmpdir(), 'platform-negative-'));
  try {
    // Registry and OIDC boundaries are fake; execute the workflow's actual shell on a fresh runner.
    symlinkSync(join(root, 'deploy'), join(dir, 'deploy'));
    const stub = (name, body) => writeFileSync(join(dir, name), `#!/usr/bin/env bash\n${body}\n`, {mode:0o755});
    const registry = (name, body) => stub(name, `call="${name} $*"
printf '%s\\n' "$call" >> tries
if [[ -n "$THROTTLED" ]] && (( $(grep -cxF -- "$call" tries) == 1 )); then
  echo 'GET https://ghcr.io/v2/: TOOMANYREQUESTS: retry-after: 2.205µs, allowed: 44000/minute' >&2; exit 1
fi
${body}`);
    stub('docker', 'cat >/dev/null; [[ "$FAILURE" != login ]]');
    registry('flux', `if [[ "$1" == pull ]]; then
  [[ -d .tmp/negative ]] || { echo 'invalid output path .tmp/negative: no such file or directory' >&2; exit 1; }
  [[ "$FAILURE" != pull ]] || exit 17
  printf '%s' "$REVISION" > .tmp/negative/revision.json
else
  [[ "$FAILURE" != push ]] || exit 18
  test -s .tmp/negative/wrong-identity.txt || exit 19
  if [[ "$FAILURE" == push-digest ]]; then printf '{}\\n'; exit; fi
  printf '{"digest":"%s"}\\n' "$BUNDLE_DIGEST"
fi`);
    registry('buildx', `[[ "$FAILURE" != "$2" ]] || exit 20
if [[ "$2" == inspect ]]; then
  if [[ "$FAILURE" == mismatch ]]; then printf '{"digest":"sha256:unexpected"}\\n';
  else printf '{"digest":"%s"}\\n' "$DIGEST"; fi
fi`);
    registry('cosign', `printf '%s\\n' "$*" >> calls
[[ "$FAILURE" != "$1" ]] || exit 21`);
    writeFileSync(join(dir, 'sign.sh'), run);
    writeFileSync(join(dir, 'tries'), '');
    writeFileSync(join(dir, 'output'), '');
    writeFileSync(join(dir, 'calls'), '');
    const result = spawnSync('bash', ['--noprofile', '--norc', '-e', '-o', 'pipefail', 'sign.sh'], {
      cwd: dir, encoding: 'utf8', env: {
        ...process.env, PATH: `${dir}:${process.env.PATH}`, NODE_OPTIONS: '--import=data:text/javascript,Atomics.wait=()=>0',
        THROTTLED: throttled, FAILURE: failure, DIGEST: digest, BUNDLE_DIGEST: bundleDigest,
        REVISION: JSON.stringify(failure === 'revision' ? {} : { unsignedImage: unsigned, wrongIdentityImage: wrong }),
        ARTIFACT: `oci://${repository}/console-deploy@sha256:${'c'.repeat(64)}`,
        REGISTRY_TOKEN: 'fixture-token-must-stay-secret',
        GITHUB_ACTOR: 'fixture', GITHUB_SHA: 'fixture-revision',
        GITHUB_SERVER_URL: 'https://github.com', GITHUB_REPOSITORY: 'example/console',
        GITHUB_OUTPUT: join(dir, 'output'),
      },
    });
    return { ...result, output: readFileSync(join(dir, 'output'), 'utf8'), calls: readFileSync(join(dir, 'calls'), 'utf8'),
      tries: readFileSync(join(dir, 'tries'), 'utf8').trim().split('\n').filter(Boolean) };
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

test('negative signer creates the Flux output directory on a fresh runner and signs only rejection fixtures', () => {
  const result = sign();
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.output.includes(`artifact=${artifact}\n`));
  assert.ok(result.output.includes(`image=${repository}/console-wrong-identity\nimage-digest=${digest}\n`));
  const calls = result.calls.trim().split('\n');
  assert.deepEqual(calls.filter(call => call.startsWith('sign ')), [
    `sign --yes ${wrong}`, `sign --yes ${artifact.slice('oci://'.length)}`,
  ]);
  for (const call of calls.filter(call => call.startsWith('verify '))) {
    assert.ok(call.includes('--certificate-identity=https://github.com/example/console/.github/workflows/platform-negative-signer.yml@refs/heads/dev'));
    assert.ok(call.includes('--certificate-oidc-issuer=https://token.actions.githubusercontent.com'));
  }
  assert.equal(calls.filter(call => call.startsWith('verify ')).length, 2);
});

test('a registry that throttles every call once gets the same rejection fixtures', () => {
  const quiet = sign(), slow = sign('', '1');
  assert.equal(slow.status, 0, slow.stderr);
  assert.deepEqual([slow.output, slow.calls], [quiet.output, quiet.calls]);
  // Flux stamps a push with its own clock, so without a fixed time a second push would move the tag to another digest.
  const created = / --annotations=org\.opencontainers\.image\.created=\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ /;
  assert.equal(slow.tries.filter(call => created.test(call)).length, 2, slow.tries.join('\n'));
  const once = tries => tries.map(call => call.replace(created, ' '));
  assert.deepEqual(once(slow.tries), once(quiet.tries).flatMap(call => [call, call]), 'each call is tried again unchanged');
});

for (const failure of ['login', 'pull', 'revision', 'create', 'inspect', 'mismatch', 'sign', 'verify', 'push', 'push-digest']) {
  test(`negative signer explains ${failure} failure and publishes no artifact output`, () => {
    const result = sign(failure);
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /PLAT_NEGATIVE_SIGNER:/);
    if (failure !== 'mismatch') assert.match(result.stderr, /line.*exit/);
    assert.doesNotMatch(result.stderr, /fixture-token-must-stay-secret/);
    assert.doesNotMatch(result.output, /^artifact=/m);
    assert.equal(new Set(result.tries).size, result.tries.length, 'a failure that is no outage is not tried again');
    if (failure === 'mismatch') {
      assert.match(result.stderr, /PLAT_NEGATIVE_IMAGE_DIGEST/);
      assert.ok(result.stderr.includes(digest) && result.stderr.includes('sha256:unexpected'));
      assert.equal(result.calls, '', 'never sign bytes that differ from the publisher revision');
    }
  });
}

const workflow = yaml.load(read('.github/workflows/platform.yml'));
for (const [script, directory] of [
  [workflow.jobs.publish.steps.find(step => step.id === 'image').run, '.tmp/previous'],
  [read('deploy/ci/exit-test.sh'), '.tmp/exit-bundle'],
]) {
  test(`platform creates ${directory} before Flux pulls`, () => {
    const dir = mkdtempSync(join(tmpdir(), 'platform-pull-'));
    try {
      const prefix = script.slice(0, script.indexOf('flux pull artifact'));
      // mkdir is the prerequisite; stop before any registry or cluster operation.
      const mkdirs = prefix.split('\n').filter(line => /^\s*mkdir -p /.test(line)).join('\n');
      const result = spawnSync('bash', ['-e', '-c', `${mkdirs}\ntest -d ${directory}`], { cwd: dir, encoding: 'utf8' });
      assert.equal(result.status, 0, `${directory} must exist before Flux pulls: ${result.stderr}`);
    } finally { rmSync(dir, { recursive: true, force: true }); }
  });
}
