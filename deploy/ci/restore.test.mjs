// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { test } from 'node:test';
import {
  OBJECT_CHECK_MODES,
  buildObjectProbe,
  getProbeObject,
  putProbeObject,
  resolveIndependentObjectTarget,
  signS3Request,
  verifyErasure,
  verifyIndependentObjectRecovery,
  verifyLiveStorageReadback,
  verifyObjectReadback,
} from './restore.mjs';

// The error document an S3-compatible store sends, so the tests exercise the same body the drill reads.
const s3Error = (code, resource) => `<?xml version="1.0" encoding="UTF-8"?>
<Error><Code>${code}</Code><Message>${code}</Message><Resource>${resource}</Resource><RequestId>0000000000000000</RequestId></Error>`;
const s3ErrorCodes = {403:'AccessDenied', 404:'NoSuchKey', 503:'ServiceUnavailable'};

async function startMockObjectStore() {
  const store = new Map();
  const requests = [];
  let mode = 'normal'; // 'normal' | 'corrupt' | 'status' | 'redirect'
  let forcedGetStatus = 200;
  let forcedGetBody;
  let redirectLocation;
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
    if (mode === 'redirect') {
      response.writeHead(302, {location:`${redirectLocation}${request.url}`}).end();
      return;
    }
    if (request.method === 'PUT') {
      store.set(request.url, body);
      response.writeHead(200).end();
      return;
    }
    if (request.method === 'GET') {
      if (mode === 'status') {
        response.writeHead(forcedGetStatus, {'content-type':'application/xml'}).end(forcedGetBody ?? s3Error(s3ErrorCodes[forcedGetStatus], request.url));
        return;
      }
      if (store.has(request.url)) {
        const stored = store.get(request.url);
        response.writeHead(200, {'content-type':'application/json'}).end(mode === 'corrupt' ? Buffer.from('tampered') : stored);
        return;
      }
    }
    response.writeHead(404, {'content-type':'application/xml'}).end(s3Error('NoSuchKey', request.url));
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  let closed = false;
  return {
    endpoint: `http://127.0.0.1:${server.address().port}`,
    store,
    requests,
    setCorrupt(flag) { mode = flag ? 'corrupt' : 'normal'; },
    setGetStatus(status, body) { mode = 'status'; forcedGetStatus = status; forcedGetBody = body; },
    setRedirect(location) { mode = 'redirect'; redirectLocation = location; },
    setNormal() { mode = 'normal'; },
    async close() {
      if (closed) return;
      closed = true;
      await new Promise(resolve => server.close(resolve));
    },
  };
}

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

test('object-storage probe distinguishes live-readback and independent-restore probe kinds with deterministic SHA-256 and SigV4 headers', () => {
  const liveFirst = buildObjectProbe('11111111-1111-4111-8111-111111111111');
  const liveSecond = buildObjectProbe('11111111-1111-4111-8111-111111111111', OBJECT_CHECK_MODES.LIVE_STORAGE_READBACK);
  assert.deepEqual(liveFirst, liveSecond);
  assert.equal(liveFirst.mode, 'live-storage-readback');
  assert.equal(liveFirst.kind, 'object-storage-live-readback-probe');
  assert.equal(JSON.parse(liveFirst.body.toString('utf8')).kind, 'object-storage-live-readback-probe');
  assert.equal(liveFirst.key, 'restore-drill/object-probe-11111111-1111-4111-8111-111111111111.json');
  assert.match(liveFirst.sha256, /^[a-f0-9]{64}$/);
  assert.equal(liveFirst.sha256, createHash('sha256').update(liveFirst.body).digest('hex'));

  const restoreProbe = buildObjectProbe('11111111-1111-4111-8111-111111111111', OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE);
  assert.equal(restoreProbe.mode, 'independent-object-restore');
  assert.equal(restoreProbe.kind, 'object-storage-restore-probe');
  assert.equal(JSON.parse(restoreProbe.body.toString('utf8')).kind, 'object-storage-restore-probe');
  assert.notEqual(restoreProbe.sha256, liveFirst.sha256);

  assert.throws(() => buildObjectProbe('11111111-1111-4111-8111-111111111111', 'unknown-mode'), /unsupported object probe mode/);

  const headers = signS3Request({
    method: 'PUT',
    url: `http://127.0.0.1:8333/console-exit/${liveFirst.key}`,
    body: liveFirst.body,
    accessKey: 'AKIAFIXTURE',
    secretKey: 'fixture-secret-key',
    now: new Date('2026-12-09T00:00:00.000Z'),
  });
  assert.equal(headers['x-amz-date'], '20261209T000000Z');
  assert.equal(headers['x-amz-content-sha256'], liveFirst.sha256);
  assert.match(
    headers.authorization,
    /^AWS4-HMAC-SHA256 Credential=AKIAFIXTURE\/20261209\/us-east-1\/s3\/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature=[a-f0-9]{64}$/,
  );
});

test('live-storage readback explicitly reports same-service durability scope and never claims independent object recovery', async () => {
  const mock = await startMockObjectStore();
  try {
    const credentials = {accessKey:'fixture-access', secretKey:'fixture-secret'};
    const probe = buildObjectProbe('22222222-2222-4222-8222-222222222222', OBJECT_CHECK_MODES.LIVE_STORAGE_READBACK);
    const seeded = await putProbeObject(mock.endpoint, 'console-exit', probe, credentials);
    assert.equal(seeded.sha256, probe.sha256);

    const readback = await verifyLiveStorageReadback({
      endpoint: mock.endpoint,
      bucket: 'console-exit',
      credentials,
      probe,
    });
    assert.deepEqual(readback, {
      mode: 'live-storage-readback',
      independentObjectRestoreVerified: false,
      bucket: 'console-exit',
      key: probe.key,
      sha256: probe.sha256,
      bytes: probe.body.length,
      scope: 'same-service-and-pvc-durability-only',
    });
    assert.equal(mock.requests.length, 2);
    assert.match(mock.requests[0].authorization, /^AWS4-HMAC-SHA256 /);
    assert.equal(mock.requests[0].payloadHash, probe.sha256);
    assert.match(mock.requests[1].authorization, /^AWS4-HMAC-SHA256 /);

    mock.setCorrupt(true);
    const tampered = await getProbeObject(mock.endpoint, 'console-exit', probe.key, credentials);
    assert.throws(() => verifyObjectReadback(probe, tampered), /withhold recovery: object-storage readback SHA-256 mismatch/);
    await assert.rejects(
      () => verifyLiveStorageReadback({endpoint:mock.endpoint, bucket:'console-exit', credentials, probe}),
      /withhold recovery: object-storage readback SHA-256 mismatch/,
    );
    await assert.rejects(() => getProbeObject(mock.endpoint, 'console-exit', 'restore-drill/missing.json', credentials), /HTTP 404/);
  } finally {
    await mock.close();
  }
});

test('independent object recovery refuses targets that resolve to the same endpoint/service and bucket as source', async () => {
  const mock = await startMockObjectStore();
  try {
    const credentials = {accessKey:'fixture-access', secretKey:'fixture-secret'};
    const probe = buildObjectProbe('33333333-3333-4333-8333-333333333333', OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE);
    await putProbeObject(mock.endpoint, 'console-exit', probe, credentials);

    // Identical endpoint + bucket (including trailing-slash and casing normalization).
    await assert.rejects(
      () => verifyIndependentObjectRecovery({
        source: {endpoint:mock.endpoint, bucket:'console-exit', credentials},
        target: {endpoint:`${mock.endpoint.toUpperCase()}/`, bucket:'console-exit', credentials},
        probe,
      }),
      /withhold recovery/,
    );

    // Distinct local port-forward endpoints pointing at the same Kubernetes service + bucket.
    await assert.rejects(
      () => verifyIndependentObjectRecovery({
        source: {endpoint:mock.endpoint, service:'service/console-objects', namespace:'console', bucket:'console-exit', credentials},
        target: {endpoint:'http://127.0.0.1:19999', service:'svc/console-objects', namespace:'console', bucket:'console-exit', credentials},
        probe,
      }),
      /withhold recovery/,
    );
  } finally {
    await mock.close();
  }
});

test('independent object recovery withholds recovery unless the source answers that it no longer holds the probe object', async () => {
  const sourceStore = await startMockObjectStore();
  const targetStore = await startMockObjectStore();
  try {
    const sourceCreds = {accessKey:'source-access', secretKey:'source-secret'};
    const targetCreds = {accessKey:'target-access', secretKey:'target-secret'};
    const probe = buildObjectProbe('44444444-4444-4444-8444-444444444444', OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE);
    await putProbeObject(sourceStore.endpoint, 'console-primary', probe, sourceCreds);
    await putProbeObject(targetStore.endpoint, 'console-restored', probe, targetCreds);
    const recover = () => verifyIndependentObjectRecovery({
      source: {endpoint:sourceStore.endpoint, bucket:'console-primary', credentials:sourceCreds},
      target: {endpoint:targetStore.endpoint, bucket:'console-restored', credentials:targetCreds},
      probe,
    });

    // Source still answers 200: must withhold recovery.
    await assert.rejects(recover, /withhold recovery.*still serves probe object \(HTTP 200\)/);

    // A 403, a 5xx, a non-S3 404 or a 410 can come from credentials, a broken forward, a proxy or a wrong route;
    // a NoSuchKey proves the object gone only as the <Code> of a 404, not at another status or as loose page text.
    for (const [status, body] of [[403], [503], [404, ''], [404, '<html><body><h1>404 Not Found</h1></body></html>'], [410, ''],
      [410, s3Error('NoSuchKey', '/x')], [403, s3Error('NoSuchKey', '/x')], [404, '<html><body>NoSuchKey</body></html>']]) {
      sourceStore.setGetStatus(status, body);
      await assert.rejects(recover, new RegExp(`withhold recovery.*HTTP ${status}`));
    }
    await sourceStore.close();
    await assert.rejects(recover, /withhold recovery.*could not be reached/);
  } finally {
    await sourceStore.close();
    await targetStore.close();
  }
});

test('independent object recovery succeeds from a distinct target once the source answers NoSuchKey or NoSuchBucket and still catches SHA-256 tampering', async () => {
  const sourceStore = await startMockObjectStore();
  const targetStore = await startMockObjectStore();
  try {
    const sourceCreds = {accessKey:'source-access', secretKey:'source-secret'};
    const targetCreds = {accessKey:'target-access', secretKey:'target-secret'};
    const probe = buildObjectProbe('55555555-5555-4555-8555-555555555555', OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE);
    await putProbeObject(sourceStore.endpoint, 'console-primary', probe, sourceCreds);
    await putProbeObject(targetStore.endpoint, 'console-restored', probe, targetCreds);
    const recover = () => verifyIndependentObjectRecovery({
      source: {endpoint:sourceStore.endpoint, bucket:'console-primary', credentials:sourceCreds},
      target: {endpoint:targetStore.endpoint, bucket:'console-restored', credentials:targetCreds},
      probe,
    });

    // Case 1: source answers NoSuchKey (probe removed / source wiped).
    sourceStore.store.clear();
    assert.deepEqual(await recover(), {
      mode: 'independent-object-restore',
      independentObjectRestoreVerified: true,
      sourceUnavailableVerified: true,
      sourceUnavailableCheck: 'http-404',
      bucket: 'console-restored',
      key: probe.key,
      sha256: probe.sha256,
      bytes: probe.body.length,
    });

    // Case 2: source answers NoSuchBucket (bucket deleted).
    sourceStore.setGetStatus(404, s3Error('NoSuchBucket', '/console-primary'));
    assert.equal((await recover()).sourceUnavailableVerified, true);

    // Case 3: tampered object in independent restored target must still withhold recovery.
    targetStore.setCorrupt(true);
    await assert.rejects(recover, /withhold recovery: object-storage readback SHA-256 mismatch/);
  } finally {
    await sourceStore.close();
    await targetStore.close();
  }
});

test('object-storage requests never follow a redirect away from the store they name', async () => {
  const stores = await Promise.all([startMockObjectStore(), startMockObjectStore(), startMockObjectStore()]);
  const [sourceStore, targetStore, elsewhere] = stores;
  try {
    const credentials = {accessKey:'fixture-access', secretKey:'fixture-secret'};
    const probe = buildObjectProbe('66666666-6666-4666-8666-666666666666', OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE);
    await putProbeObject(elsewhere.endpoint, 'console-restored', probe, credentials);
    // Followed, these would write to and read from the other store, and its NoSuchKey would stand in for the source's.
    sourceStore.setRedirect(elsewhere.endpoint);
    targetStore.setRedirect(elsewhere.endpoint);
    await assert.rejects(() => putProbeObject(targetStore.endpoint, 'console-restored', probe, credentials), /HTTP 302/);
    await assert.rejects(() => getProbeObject(targetStore.endpoint, 'console-restored', probe.key, credentials), /HTTP 302/);
    await assert.rejects(() => verifyIndependentObjectRecovery({
      source: {endpoint:sourceStore.endpoint, bucket:'console-primary', credentials},
      target: {endpoint:elsewhere.endpoint, bucket:'console-restored', credentials},
      probe,
    }), /withhold recovery.*HTTP 302/);
    assert.equal(elsewhere.requests.length, 1, 'only the seeding PUT may reach the store behind the redirects');
  } finally {
    await Promise.all(stores.map(store => store.close()));
  }
});

test('resolveIndependentObjectTarget returns null when unconfigured and validates explicit endpoint or service targets', () => {
  assert.equal(resolveIndependentObjectTarget({}), null);
  assert.deepEqual(resolveIndependentObjectTarget({
    RESTORE_OBJECT_ENDPOINT: 'https://objects-dr.example.invalid',
    RESTORE_OBJECT_BUCKET: 'console-dr',
    RESTORE_OBJECT_ACCESS_KEY_ID: 'dr-access',
    RESTORE_OBJECT_SECRET_KEY: 'dr-secret',
  }), {
    kind: 'endpoint',
    endpoint: 'https://objects-dr.example.invalid',
    bucket: 'console-dr',
    credentials: {accessKey:'dr-access', secretKey:'dr-secret'},
  });
  assert.deepEqual(resolveIndependentObjectTarget({
    RESTORE_OBJECT_SERVICE: 'service/console-objects-restored',
    RESTORE_OBJECT_BUCKET: 'console-restored',
  }), {
    kind: 'service',
    service: 'service/console-objects-restored',
    namespace: 'console',
    port: '8333',
    bucket: 'console-restored',
    credentials: null,
    secretName: 'console-object-credentials',
  });
  assert.throws(() => resolveIndependentObjectTarget({RESTORE_OBJECT_ENDPOINT:'https://objects-dr.example.invalid'}), /withhold recovery/);
  assert.throws(() => resolveIndependentObjectTarget({
    RESTORE_OBJECT_ENDPOINT: 'https://objects-dr.example.invalid',
    RESTORE_OBJECT_BUCKET: 'console-dr',
  }), /withhold recovery/);
  assert.throws(() => resolveIndependentObjectTarget({RESTORE_OBJECT_BUCKET:'console-dr'}), /withhold recovery/);
});
