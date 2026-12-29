// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');
const cli = join(root, 'deploy/ci/cosign-retry.mjs');
const {retryOutages} = await import(pathToFileURL(cli));
const ref = `ghcr.io/example/console/console-deploy@sha256:${'d'.repeat(64)}`;
// As execFileSync reports a cosign failure: the command line, which names a certificate identity, then cosign's stderr.
const cosignFailure = (subcommand, detail) => new Error(`Command failed: cosign ${subcommand} --certificate-identity=` +
  `https://github.com/example/console/.github/workflows/promote.yml@refs/heads/dev ${ref}\nError: ${detail}\n` +
  `error during command execution: ${detail}\n`);
// Waits are skipped in the processes a test starts.
const noWait = {NODE_OPTIONS:'--import=data:text/javascript,Atomics.wait=()=>0'};
const rekorOutage = status => `signing ${ref}: creating bundle: signing bundle: error signing bundle: ` +
  `Post "https://rekor.sigstore.dev/api/v1/log/entries": giving up after 2 attempt(s): status ${status}: ` +
  `{"code":${status},"message":"unexpected result from transparency log"}`;

// A tool that throws the queued failures and then answers, with every wait recorded rather than waited for.
function tool(...failures) {
  const calls = [];
  const slept = [];
  const run = retryOutages((bin, args) => {
    calls.push([bin, ...args]);
    if (failures.length) throw failures.shift();
    return 'answer';
  }, ms => slept.push(ms));
  return {run, calls, slept};
}

test('a Sigstore or registry outage is tried again after a wait, and the answer returned', t => {
  const log = t.mock.method(console, 'error', () => {});
  for (const [subcommand, detail] of [
    ['attest', rekorOutage(500)],
    ['sign', rekorOutage(503)],
    ['sign', 'getting signer: Fulcio returned 429: rate limited'],
    ['verify', `GET https://ghcr.io/v2/example/console/console-deploy/manifests/sha256-${'b'.repeat(64)}.sig: unexpected status code 502 Bad Gateway`],
    ['verify-attestation', 'Get "https://ghcr.io/v2/": read tcp: read: connection reset by peer'],
    ['attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": dial tcp: connect: connection refused'],
    ['sign', 'Post "https://fulcio.sigstore.dev/api/v2/signingCert": context deadline exceeded'],
    ['attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": net/http: TLS handshake timeout'],
    // GitHub's registry names throttling by its error code alone.
    ['verify', 'GET https://ghcr.io/v2/: TOOMANYREQUESTS: retry-after: 120.878µs, allowed: 44000/minute'],
  ]) {
    log.mock.resetCalls();
    const {run, calls, slept} = tool(cosignFailure(subcommand, detail));
    assert.equal(run('cosign', [subcommand, '--yes', ref]), 'answer', detail);
    assert.deepEqual(calls, [['cosign', subcommand, '--yes', ref], ['cosign', subcommand, '--yes', ref]], detail);
    assert.deepEqual(slept, [5000]);
    assert.deepEqual(log.mock.calls.map(call => call.arguments.join(' ')),
      [`cosign ${subcommand} attempt 1 of 5 failed, trying again in 5s: ${detail}`]);
  }
});

test('what cosign did not find is looked for again, except where nothing is signed yet', t => {
  t.mock.method(console, 'error', () => {});
  for (const [subcommand, detail] of [
    ['verify', 'no signatures found'],
    ['verify-attestation', 'no matching attestations: '],
    ['verify', 'no valid bundles exist in registry'],
    // One of the two records is lost: only the signature is found.
    ['verify-attestation', 'none of the attestations matched the predicate type: https://spdx.dev/Document/v2.3, found: https://sigstore.dev/cosign/sign/v1'],
  ]) {
    const found = tool(cosignFailure(subcommand, detail));
    assert.equal(found.run('cosign', [subcommand, ref]), 'answer', detail);
    assert.deepEqual(found.slept, [5000]);
    // Never signed: every try says so, and the call fails.
    const failures = Array.from({length:5}, () => cosignFailure(subcommand, detail));
    const {run, calls, slept} = tool(...failures);
    assert.throws(() => run('cosign', [subcommand, ref]), actual => actual === failures.at(-1), detail);
    assert.equal(calls.length, 5);
    assert.deepEqual(slept, [5000, 15000, 30000, 60000]);
    // Before the signing it is the answer.
    const failure = cosignFailure(subcommand, detail);
    let asked = 0;
    const control = retryOutages(() => { asked += 1; throw failure; }, () => assert.fail('no wait'), ['cosign'], false);
    assert.throws(() => control('cosign', [subcommand, ref]), actual => actual === failure, detail);
    assert.equal(asked, 1);
  }
});

test('an outage that outlasts five tries fails with its last error', t => {
  t.mock.method(console, 'error', () => {});
  const failures = [500, 502, 503, 504, 500].map(status => cosignFailure('sign', rekorOutage(status)));
  const {run, calls, slept} = tool(...failures);
  assert.throws(() => run('cosign', ['sign', '--yes', ref]), actual => actual === failures.at(-1));
  assert.equal(calls.length, 5);
  assert.deepEqual(slept, [5000, 15000, 30000, 60000]);
});

// An image is looked up only after it was pushed. GitHub's registry can answer for a moment that it isn't there.
test('an image pushed a moment ago is looked up again, while another tool takes "not found" for its answer', t => {
  t.mock.method(console, 'error', () => {});
  const missing = bin => new Error(`Command failed: ${bin} ${ref}\n#1 DONE 7.8s\nERROR: ghcr.io/example/console/console-wrong-identity:${'a'.repeat(40)}: not found\n`);
  const run = (bin, args, failures) => {
    const slept = [];
    const answer = () => retryOutages(() => { if (failures.length) throw failures.shift(); return 'answer'; },
      ms => slept.push(ms), [bin])(bin, args);
    return {answer, slept};
  };
  for (const command of ['inspect', 'create']) {
    const found = run('buildx', ['imagetools', command, ref], [missing('buildx')]);
    assert.equal(found.answer(), 'answer');
    assert.deepEqual(found.slept, [5000]);
  }
  const never = run('buildx', ['imagetools', 'inspect', ref], Array.from({length:5}, () => missing('buildx')));
  assert.throws(never.answer, /: not found/);
  assert.deepEqual(never.slept, [5000, 15000, 30000, 60000]);
  // The first deploy artifact of a repository is absent, and `flux pull` says so.
  const first = run('flux', ['pull', 'artifact', ref], [missing('flux')]);
  assert.throws(first.answer, /: not found/);
  assert.deepEqual(first.slept, []);
});

test('a refusal, a client error other than throttling, or another tool fails at once', t => {
  const log = t.mock.method(console, 'error', () => {});
  for (const [bin, subcommand, detail] of [
    ['cosign', 'verify', 'no matching signatures: none of the expected identities matched what was in the certificate'],
    // A refusal is the answer even when a later line of it names an outage.
    ['cosign', 'verify', 'no matching signatures: none of the expected identities matched what was in the certificate\n ' +
      'Get "https://rekor.sigstore.dev/api/v1/log/entries": status 500'],
    ['cosign', 'attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": status 400: {"code":400,"message":"invalid entry"}'],
    ['cosign', 'attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": status 408: request timeout'],
    ['cosign', 'sign', 'getting signer: Fulcio returned 401: invalid identity token'],
    ['cosign', 'verify', 'no matching attestations: failed to verify certificate identity: no matching CertificateIdentity found, last error: ' +
      'expected SAN value "a", got "b"'],
    ['buildx', 'imagetools', rekorOutage(500)],
  ]) {
    log.mock.resetCalls();
    const failure = cosignFailure(subcommand, detail);
    // Tried again, the call would answer.
    const {run, calls, slept} = tool(failure);
    assert.throws(() => run(bin, [subcommand, ref]), actual => actual === failure, detail);
    assert.equal(calls.length, 1, detail);
    assert.deepEqual(slept, []);
    assert.equal(log.mock.callCount(), 0);
  }
});

test('the command line runs any registry tool under the rule, with its notes apart from the tool\'s output', () => {
  const dir = mkdtempSync(join(tmpdir(), 'registry-retry-'));
  try {
    const calls = join(dir, 'calls');
    // As each tool words it: throttled first, then a gateway error, then its answer.
    for (const [tool, args, throttled, gateway] of [
      ['flux', ['push', 'artifact', 'oci://ghcr.io/example/deploy:shadow-sha'], '✗ GET https://ghcr.io/v2/: TOOMANYREQUESTS: retry-after: 2.205µs, allowed: 44000/minute', '✗ PUT https://ghcr.io/v2/example/deploy/manifests/shadow-sha: unexpected status code 502 Bad Gateway'],
      ['buildx', ['imagetools', 'inspect', ref], `ERROR: unexpected status from HEAD request to https://ghcr.io/v2/example/manifests/sha256:${'d'.repeat(64)}: 429 Too Many Requests`, 'ERROR: unexpected status from HEAD request to https://ghcr.io/v2/example/manifests/sha: 503 Service Unavailable'],
      ['gh', ['api', 'orgs/example/packages'], 'gh: API rate limit exceeded (HTTP 429)', 'gh: Bad Gateway (HTTP 502)'],
      ['syft', [`registry:${ref}`, '-o', 'json'], 'could not determine source: errors occurred attempting to resolve:\n  - oci-registry: GET https://ghcr.io/v2/: TOOMANYREQUESTS: retry-after: 2.205µs, allowed: 44000/minute', 'oci-registry: read tcp: connection reset by peer'],
    ]) {
      writeFileSync(calls, '');
      writeFileSync(join(dir, tool), `#!/usr/bin/env node
const fs = require('node:fs');
fs.appendFileSync(process.env.CALLS, JSON.stringify(process.argv.slice(2)) + '\\n');
const error = ${JSON.stringify([throttled, gateway])}[fs.readFileSync(process.env.CALLS, 'utf8').trim().split('\\n').length - 1];
if (error) { console.log('partial output'); console.error(error); process.exit(1); }
console.log('{"digest":"sha256:0"}');
`, {mode:0o755});
      const env = {...process.env, ...noWait, PATH:`${dir}:${process.env.PATH}`, CALLS:calls};
      const result = spawnSync(process.execPath, [cli, tool, ...args], {env, encoding:'utf8'});
      assert.equal(result.status, 0, result.stderr);
      assert.deepEqual(JSON.parse(result.stdout), {digest:'sha256:0'}, 'only the answering try reaches a saved file');
      assert.deepEqual(readFileSync(calls, 'utf8').trim().split('\n').map(line => JSON.parse(line)), [args, args, args]);
      assert.match(result.stderr, new RegExp(`${tool} \\S+ attempt 2 of 5 failed, trying again in 15s`));
    }
    writeFileSync(join(dir, 'flux'), '#!/bin/sh\necho "✗ GET https://ghcr.io/v2/example/manifests/shadow: DENIED: requested access is denied" >&2\necho call >> "$CALLS"\nexit 1\n', {mode:0o755});
    writeFileSync(calls, '');
    const refused = spawnSync(process.execPath, [cli, 'flux', 'pull', 'artifact', 'oci://ghcr.io/example/deploy:shadow', '--timeout=10s'],
      {env:{...process.env, ...noWait, PATH:`${dir}:${process.env.PATH}`, CALLS:calls}, encoding:'utf8'});
    assert.equal(refused.status, 1);
    assert.equal(readFileSync(calls, 'utf8'), 'call\n', 'a refusal is not tried again, whatever the command line says');
  } finally { rmSync(dir, {recursive:true, force:true}); }
});

test('the command line runs cosign under the rule, passing its output and exit code through', () => {
  const dir = mkdtempSync(join(tmpdir(), 'cosign-retry-'));
  try {
    const calls = join(dir, 'calls');
    writeFileSync(join(dir, 'cosign'), `#!/usr/bin/env node
require('node:fs').appendFileSync(process.env.CALLS, process.argv.slice(2).join(' ') + '\\n');
if (process.argv[2] === 'verify') {
  console.error('error during command execution: no matching signatures: none of the expected identities matched');
  process.exit(10);
}
console.log('signed');
`, {mode:0o755});
    const env = {...process.env, PATH:`${dir}:${process.env.PATH}`, CALLS:calls};
    const signed = spawnSync(process.execPath, [cli, 'cosign', 'sign', '--yes', ref], {env, encoding:'utf8'});
    assert.equal(signed.status, 0, signed.stderr);
    assert.equal(signed.stdout, 'signed\n');
    const refused = spawnSync(process.execPath, [cli, 'cosign', 'verify', ref], {env, encoding:'utf8'});
    assert.equal(refused.status, 10);
    assert.match(refused.stderr, /no matching signatures/);
    assert.deepEqual(readFileSync(calls, 'utf8').trim().split('\n'), [`sign --yes ${ref}`, `verify ${ref}`]);
  } finally { rmSync(dir, {recursive:true, force:true}); }
});
