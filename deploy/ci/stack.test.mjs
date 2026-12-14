// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import yaml from 'js-yaml';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');

async function stack({
  meStatus = 403,
  meCode = 'passkey_required',
  consentStatus = 200,
  replayStatus = 401,
  evidenceStatus = 200,
  evidenceContentType = 'application/json',
  evidenceBody = {schema:1, worker_age_seconds:2},
  probePath = '/api/v1/support-sessions',
  probeFile,
  probeStatus = 401,
  probeCode = 'unauthorized',
  extraEnv = {},
} = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'platform-stack-'));
  const calls = [];
  let redemptions = 0;
  const server = createServer(async (request, response) => {
    let body = '';
    for await (const chunk of request) body += chunk;
    calls.push({path:request.url, method:request.method, authorization:request.headers.authorization, body});
    let status = 200, result, contentType = 'application/json';
    switch (request.url) {
      case '/': response.end('<!doctype html><html lang="ko"></html>'); return;
      case '/healthz': result = {status:'ok', role:'api'}; break;
      case '/readyz': result = {status:'ready', ...Object.fromEntries(['database', 'leave_command_database', 'ontology_command_database', 'platform_force_command_database'].map(name => [name, 'ready']))}; break;
      case '/api/v1/status/evidence': status = evidenceStatus; contentType = evidenceContentType; result = evidenceBody; break;
      case probePath: status = probeStatus; contentType = 'application/problem+json'; result = {error:{code:probeCode}}; break;
      case '/api/v1/dev-auth/session': status = 404; result = {}; break;
      case '/api/v1/auth/otp/redeem':
        assert.equal(JSON.parse(body).otp, 'fixture-coldstart-otp');
        status = redemptions++ === 0 ? 200 : replayStatus;
        result = status === 200 ? {access_token:'fixture-enrollment-token', requires_passkey_setup:true} : {error:{code:'unauthorized'}};
        break;
      case '/api/v1/auth/privacy-consent/status': status = consentStatus; result = {accepted:false}; break;
      case '/api/v1/users/me': status = meStatus; result = {error:{code:meCode}}; break;
      default: status = 404; result = {};
    }
    const payload = typeof result === 'string' ? result : JSON.stringify(result);
    response.writeHead(status, {'content-type':contentType}).end(payload);
  });
  try {
    writeFileSync(join(dir, 'kubectl'), '#!/usr/bin/env node\nprocess.stdout.write(Buffer.from("fixture-coldstart-otp").toString("base64"));\n', {mode:0o755});
    let probeEnv = {};
    if (probeFile) {
      const file = join(dir, 'api-probe.json');
      writeFileSync(file, JSON.stringify(probeFile));
      probeEnv = {PLATFORM_API_PROBE_FILE:file};
    }
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    const result = await new Promise((resolve, reject) => {
      const env = {
        ...process.env, PATH:`${dir}:${process.env.PATH}`, PLATFORM_TEST_URL:`http://127.0.0.1:${server.address().port}`,
        ...probeEnv,
        ...extraEnv,
      };
      delete env.NODE_TEST_CONTEXT;
      const child = spawn(process.execPath, ['--test', join(root, 'deploy/ci/stack.e2e.mjs')], {env, timeout:10000});
      let output = '';
      child.stdout.on('data', chunk => { output += chunk; });
      child.stderr.on('data', chunk => { output += chunk; });
      child.on('error', reject);
      child.on('close', status => resolve({status, output, calls}));
    });
    return result;
  } finally {
    await new Promise(resolve => server.close(resolve));
    rmSync(dir, {recursive:true, force:true});
  }
}

test('stack accepts a cold-start enrollment session, checks its usable surface, exercises real API probes, and refuses business access and replay', async () => {
  const result = await stack();
  assert.equal(result.status, 0, result.output);
  const consent = result.calls.find(call => call.path.endsWith('/privacy-consent/status'));
  assert.equal(consent?.method, 'POST');
  assert.equal(consent.authorization, 'Bearer fixture-enrollment-token');
  assert.equal(result.calls.find(call => call.path.endsWith('/users/me')).authorization, consent.authorization);
  assert.equal(result.calls.filter(call => call.path.endsWith('/otp/redeem')).length, 2);
  assert.ok(result.calls.some(call => call.path === '/api/v1/status/evidence' && call.method === 'GET'));
  const unauthProbe = result.calls.find(call => call.path === '/api/v1/support-sessions');
  assert.equal(unauthProbe?.method, 'GET');
  assert.equal(unauthProbe?.authorization, undefined);
});

test('stack honors an explicit api-probe.json target path', async () => {
  const result = await stack({
    probePath: '/api/v1/custom-protected-probe',
    probeFile: {backend:'a'.repeat(40), path:'/api/v1/custom-protected-probe', code:'unauthorized'},
  });
  assert.equal(result.status, 0, result.output);
  assert.ok(result.calls.some(call => call.path === '/api/v1/custom-protected-probe' && call.authorization === undefined));
});

for (const [name, options] of [
  ['boundary healthy worker heartbeat at 0s', {evidenceBody:{schema:1, worker_age_seconds:0}}],
  ['boundary healthy worker heartbeat at 120s', {evidenceBody:{schema:1, worker_age_seconds:120}}],
  ['custom worker heartbeat threshold at 60s', {evidenceBody:{schema:1, worker_age_seconds:60}, extraEnv:{PLATFORM_WORKER_MAX_AGE_SECONDS:'60'}}],
]) test(`stack accepts ${name}`, async () => {
  const result = await stack(options);
  assert.equal(result.status, 0, result.output);
});

for (const [name, options] of [
  ['business access from an enrollment token', {meStatus:200}],
  ['an unrelated forbidden response', {meCode:'forbidden'}],
  ['an unusable enrollment session', {consentStatus:401}],
  ['a replayed code being accepted', {replayStatus:200}],
  ['an unavailable status evidence endpoint', {evidenceStatus:503}],
  ['non-JSON status evidence response', {evidenceContentType:'text/html', evidenceBody:'<!doctype html>'}],
  ['missing dispatch worker heartbeat (null)', {evidenceBody:{schema:1, worker_age_seconds:null}}],
  ['omitted worker_age_seconds field', {evidenceBody:{schema:1}}],
  ['stale dispatch worker heartbeat at 121s', {evidenceBody:{schema:1, worker_age_seconds:121}}],
  ['stale dispatch worker heartbeat at 300s', {evidenceBody:{schema:1, worker_age_seconds:300}}],
  ['future negative dispatch worker age', {evidenceBody:{schema:1, worker_age_seconds:-1}}],
  ['string worker_age_seconds', {evidenceBody:{schema:1, worker_age_seconds:'3'}}],
  ['boolean worker_age_seconds', {evidenceBody:{schema:1, worker_age_seconds:true}}],
  ['stale heartbeat exceeding custom threshold', {evidenceBody:{schema:1, worker_age_seconds:61}, extraEnv:{PLATFORM_WORKER_MAX_AGE_SECONDS:'60'}}],
  ['an unauthenticated probe returning 200', {probeStatus:200}],
  ['an unauthenticated probe with wrong error code', {probeCode:'forbidden'}],
]) test(`stack fails on ${name}`, async () => {
  const result = await stack(options);
  assert.notEqual(result.status, 0, result.output);
});

test('probe workflow checks public status evidence, worker heartbeat freshness, and protected unauthorized API contract', () => {
  const workflow = yaml.load(readFileSync(join(root, '.github/workflows/probe.yml'), 'utf8'));
  const step = workflow.jobs.probe.steps.find(item => item.env?.PROBE_URL);
  assert.ok(step, 'probe.yml must include a real API route probe step');
  assert.equal(step.env.WORKER_MAX_AGE_SECONDS, '120');
  const fakeCurl = `
curl() {
  local out="" format="" url="" body="" meta=""
  while (( $# )); do
    case "$1" in
      -o|--output) out="$2"; shift 2 ;;
      -w|--write-out) format="$2"; shift 2 ;;
      https://*) url="$1"; shift ;;
      *) shift ;;
    esac
  done
  case "$url" in
    https://probe.test/api/v1/status/evidence) body="$EVIDENCE_BODY"; meta="$EVIDENCE_META" ;;
    https://probe.test/api/v1/users/me) body="$ME_BODY"; meta="$ME_META" ;;
    *) return 22 ;;
  esac
  if [[ -n "$out" ]]; then printf '%s' "$body" > "$out"; fi
  if [[ -n "$format" ]]; then printf '%s' "$meta"; fi
}
`;
  const healthy = {
    PROBE_URL: 'https://probe.test',
    WORKER_MAX_AGE_SECONDS: step.env.WORKER_MAX_AGE_SECONDS,
    EVIDENCE_META: '200 application/json; charset=utf-8',
    EVIDENCE_BODY: '{"schema":1,"worker_age_seconds":3}',
    ME_META: '401 application/problem+json',
    ME_BODY: '{"error":{"code":"unauthorized"}}',
  };
  for (const [label, overrides, pass, expectedStderr] of [
    ['healthy API routes', {}, true],
    ['boundary healthy worker age 0', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":0}'}, true],
    ['boundary healthy worker age 120', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":120}'}, true],
    ['custom max age healthy at 60', {WORKER_MAX_AGE_SECONDS:'60', EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":60}'}, true],
    ['evidence 503', {EVIDENCE_META:'503 application/json'}, false],
    ['evidence HTML fallback', {EVIDENCE_META:'200 text/html', EVIDENCE_BODY:'<!doctype html>'}, false],
    ['evidence missing schema', {EVIDENCE_BODY:'{"worker_age_seconds":3}'}, false],
    ['missing worker heartbeat (null)', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":null}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['missing worker_age_seconds key', {EVIDENCE_BODY:'{"schema":1}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['stale worker heartbeat at 121s', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":121}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['stale worker heartbeat at 300s', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":300}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['future negative worker age', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":-1}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['string worker_age_seconds', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":"3"}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['boolean worker_age_seconds', {EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":true}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['custom max age exceeded at 61', {WORKER_MAX_AGE_SECONDS:'60', EVIDENCE_BODY:'{"schema":1,"worker_age_seconds":61}'}, false, /Dispatch worker heartbeat missing or stale/],
    ['protected route 200', {ME_META:'200 application/json'}, false],
    ['protected route wrong problem code', {ME_BODY:'{"error":{"code":"forbidden"}}'}, false],
  ]) {
    const result = spawnSync('bash', ['-eo', 'pipefail', '-c', fakeCurl + step.run], {
      env: {...process.env, ...healthy, ...overrides}, encoding: 'utf8',
    });
    assert.equal(result.status === 0, pass, `${label}: ${result.stderr}`);
    if (expectedStderr) assert.match(result.stderr, expectedStderr, label);
  }
});

test('exit-test prints the failing HTTP assertion before cleanup diagnostics', () => {
  const script = readFileSync(join(root, 'deploy/ci/exit-test.sh'), 'utf8');
  const gate = script.slice(script.search(/^(?:if ! )?node --test deploy\/ci\/stack.e2e.mjs/m), script.indexOf('kill "${forward_pid}"'));
  const dir = mkdtempSync(join(tmpdir(), 'platform-stack-output-'));
  try {
    mkdirSync(join(dir, '.tmp/evidence'), {recursive:true});
    writeFileSync(join(dir, 'node'), '#!/usr/bin/env bash\necho "fixture HTTP assertion: 403 !== 200"\nexit 17\n', {mode:0o755});
    const result = spawnSync('bash', ['-euo', 'pipefail', '-c', gate], {cwd:dir, encoding:'utf8', env:{...process.env, PATH:`${dir}:${process.env.PATH}`}});
    assert.equal(result.status, 1);
    assert.match(result.stderr, /PLAT_STACK:/);
    assert.match(result.stderr, /fixture HTTP assertion: 403 !== 200/);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

for (const actual of ['1', '0']) test(`drift comparison records the observed count ${actual} and names a failed restore`, () => {
  const script = readFileSync(join(root, 'deploy/ci/exit-test.sh'), 'utf8');
  const gate = script.slice(script.indexOf('# Drift control:'), script.indexOf('# Real console HTTP contracts'));
  const dir = mkdtempSync(join(tmpdir(), 'platform-drift-output-'));
  try {
    mkdirSync(join(dir, '.tmp/evidence'), {recursive:true});
    writeFileSync(join(dir, 'flux'), '#!/usr/bin/env bash\nexit 0\n', {mode:0o755});
    writeFileSync(join(dir, 'kubectl'), `#!/usr/bin/env bash
if [[ "$1" == get ]]; then
  if [[ -f read-once ]]; then printf '%s' "$FIXTURE_REPLICAS"; else touch read-once; printf 1; fi
fi
`, {mode:0o755});
    const result = spawnSync('bash', ['-euo', 'pipefail', '-c', gate], {cwd:dir, encoding:'utf8', env:{...process.env, PATH:`${dir}:${process.env.PATH}`, FIXTURE_REPLICAS:actual}});
    assert.equal(result.status, actual === '1' ? 0 : 1);
    assert.equal(readFileSync(join(dir, '.tmp/evidence/drift.txt'), 'utf8'), `edited=0\nexpected=1\nreconciled=${actual}\n`);
    if (actual === '0') assert.match(result.stderr, /FLUX_DRIFT: console-worker expected=1 reconciled=0/);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});
