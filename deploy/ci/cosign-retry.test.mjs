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
  const log = t.mock.method(console, 'log', () => {});
  for (const [subcommand, detail] of [
    ['attest', rekorOutage(500)],
    ['sign', rekorOutage(503)],
    ['sign', 'getting signer: Fulcio returned 429: rate limited'],
    ['verify', `GET https://ghcr.io/v2/example/console/console-deploy/manifests/sha256-${'b'.repeat(64)}.sig: unexpected status code 502 Bad Gateway`],
    ['verify-attestation', 'Get "https://ghcr.io/v2/": read tcp: read: connection reset by peer'],
    ['attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": dial tcp: connect: connection refused'],
    ['sign', 'Post "https://fulcio.sigstore.dev/api/v2/signingCert": context deadline exceeded'],
    ['attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": net/http: TLS handshake timeout'],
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

test('an outage that outlasts five tries fails with its last error', t => {
  t.mock.method(console, 'log', () => {});
  const failures = [500, 502, 503, 504, 500].map(status => cosignFailure('sign', rekorOutage(status)));
  const {run, calls, slept} = tool(...failures);
  assert.throws(() => run('cosign', ['sign', '--yes', ref]), actual => actual === failures.at(-1));
  assert.equal(calls.length, 5);
  assert.deepEqual(slept, [5000, 15000, 30000, 60000]);
});

test('a refusal, a client error other than throttling, or another tool fails at once', t => {
  const log = t.mock.method(console, 'log', () => {});
  for (const [bin, subcommand, detail] of [
    ['cosign', 'verify', 'no matching signatures: none of the expected identities matched what was in the certificate'],
    // A refusal is the answer even when a later line of it names an outage.
    ['cosign', 'verify', 'no matching signatures: none of the expected identities matched what was in the certificate\n ' +
      'Get "https://rekor.sigstore.dev/api/v1/log/entries": status 500'],
    ['cosign', 'attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": status 400: {"code":400,"message":"invalid entry"}'],
    ['cosign', 'attest', 'Post "https://rekor.sigstore.dev/api/v1/log/entries": status 408: request timeout'],
    ['cosign', 'sign', 'getting signer: Fulcio returned 401: invalid identity token'],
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
