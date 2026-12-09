// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { test } from 'node:test';
import {
  buildObjectProbe,
  getProbeObject,
  putProbeObject,
  signS3Request,
  verifyErasure,
  verifyObjectReadback,
} from './restore.mjs';

test('only a reconciled restore matches the independently retained erasure receipt', () => {
  const witness = {seq:1, hash:'c'.repeat(64)};
  const reconciled = {hash:witness.hash, tenantPresent:false, wrappedKeys:0, shreddedScopes:2};
  for (const state of [
    {hash:null, tenantPresent:true, wrappedKeys:1, shreddedScopes:0},
    {...reconciled, hash:'d'.repeat(64)},
    {...reconciled, tenantPresent:true},
    {...reconciled, wrappedKeys:1},
    {...reconciled, shreddedScopes:1},
  ]) assert.throws(() => verifyErasure(witness, state), /withhold recovery/);
  assert.throws(() => verifyErasure({seq:0, hash:witness.hash}, reconciled), /sequence/);
  assert.throws(() => verifyErasure({seq:1, hash:''}, {...reconciled, hash:''}), /witness/);
  verifyErasure(witness, reconciled);
});

test('object-storage probe computes deterministic SHA-256 and AWS SigV4 headers', () => {
  const first = buildObjectProbe('11111111-1111-4111-8111-111111111111');
  const second = buildObjectProbe('11111111-1111-4111-8111-111111111111');
  assert.deepEqual(first, second);
  assert.equal(first.key, 'restore-drill/object-probe-11111111-1111-4111-8111-111111111111.json');
  assert.match(first.sha256, /^[a-f0-9]{64}$/);
  assert.equal(first.sha256, createHash('sha256').update(first.body).digest('hex'));
  const headers = signS3Request({
    method: 'PUT',
    url: `http://127.0.0.1:8333/console-exit/${first.key}`,
    body: first.body,
    accessKey: 'AKIAFIXTURE',
    secretKey: 'fixture-secret-key',
    now: new Date('2026-12-09T00:00:00.000Z'),
  });
  assert.equal(headers['x-amz-date'], '20261209T000000Z');
  assert.equal(headers['x-amz-content-sha256'], first.sha256);
  assert.match(
    headers.authorization,
    /^AWS4-HMAC-SHA256 Credential=AKIAFIXTURE\/20261209\/us-east-1\/s3\/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature=[a-f0-9]{64}$/,
  );
});

test('object-storage restore drill writes, reads back, and verifies SHA-256 parity', async () => {
  const store = new Map();
  const requests = [];
  let corruptRead = false;
  const server = createServer(async (request, response) => {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = Buffer.concat(chunks);
    requests.push({
      method: request.method,
      url: request.url,
      authorization: request.headers.authorization,
      payloadHash: request.headers['x-amz-content-sha256'],
    });
    if (request.method === 'PUT') {
      store.set(request.url, body);
      response.writeHead(200).end();
      return;
    }
    if (request.method === 'GET' && store.has(request.url)) {
      const stored = store.get(request.url);
      response.writeHead(200, {'content-type':'application/json'}).end(corruptRead ? Buffer.from('tampered') : stored);
      return;
    }
    response.writeHead(404).end();
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  try {
    const endpoint = `http://127.0.0.1:${server.address().port}`;
    const credentials = {accessKey:'fixture-access', secretKey:'fixture-secret'};
    const probe = buildObjectProbe('22222222-2222-4222-8222-222222222222');
    const seeded = await putProbeObject(endpoint, 'console-exit', probe, credentials);
    assert.equal(seeded.sha256, probe.sha256);
    const actual = await getProbeObject(endpoint, 'console-exit', probe.key, credentials);
    const verified = verifyObjectReadback(probe, actual);
    assert.equal(verified.sha256, probe.sha256);
    assert.equal(verified.bytes, probe.body.length);
    assert.equal(requests.length, 2);
    assert.match(requests[0].authorization, /^AWS4-HMAC-SHA256 /);
    assert.equal(requests[0].payloadHash, probe.sha256);
    assert.match(requests[1].authorization, /^AWS4-HMAC-SHA256 /);

    corruptRead = true;
    const tampered = await getProbeObject(endpoint, 'console-exit', probe.key, credentials);
    assert.throws(() => verifyObjectReadback(probe, tampered), /withhold recovery: object-storage readback SHA-256 mismatch/);
    await assert.rejects(() => getProbeObject(endpoint, 'console-exit', 'restore-drill/missing.json', credentials), /HTTP 404/);
  } finally {
    await new Promise(resolve => server.close(resolve));
  }
});
