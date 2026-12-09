// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, createHmac, randomUUID } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { setTimeout } from 'node:timers/promises';
import yaml from 'js-yaml';

const source = 'console-db';
const stale = 'console-restore-before-erase';
const current = 'console-restore';
const evidence = '.tmp/evidence';
const witnessPath = `${evidence}/erasure-witness.json`;
const run = (command, args, options = {}) => execFileSync(command, args, {encoding:'utf8', ...options}).trim();
const kubectl = (...args) => run('kubectl', args);
const flux = (...args) => run('flux', args);
const sha256Hex = data => createHash('sha256').update(data).digest('hex');
const hmac = (key, data) => createHmac('sha256', key).update(data).digest();

export const OBJECT_CHECK_MODES = Object.freeze({
  LIVE_STORAGE_READBACK: 'live-storage-readback',
  INDEPENDENT_OBJECT_RESTORE: 'independent-object-restore',
});

const SOURCE_OBJECT_SERVICE = 'service/console-objects';
const SOURCE_OBJECT_NAMESPACE = 'console';
const SOURCE_OBJECT_PORT = '8333';

function normalizeBucket(bucket) {
  assert.ok(typeof bucket === 'string' && bucket.trim().length > 0, 'object-storage bucket must be non-empty');
  return bucket.trim();
}

function normalizeServiceRef(serviceRef, defaultNamespace = SOURCE_OBJECT_NAMESPACE) {
  assert.ok(typeof serviceRef === 'string' && serviceRef.trim().length > 0, 'object-storage service must be non-empty');
  const cleaned = serviceRef.trim().replace(/^(?:service|svc)\//i, '');
  const parts = cleaned.split('/').filter(Boolean);
  if (parts.length === 1) return `service:${defaultNamespace.toLowerCase()}/${parts[0].toLowerCase()}`;
  if (parts.length === 2) return `service:${parts[0].toLowerCase()}/${parts[1].toLowerCase()}`;
  assert.fail(`invalid object-storage service reference: ${serviceRef}`);
}

function normalizeEndpointRef(endpoint) {
  assert.ok(typeof endpoint === 'string' && endpoint.trim().length > 0, 'object-storage endpoint must be non-empty');
  const parsed = new URL(endpoint.trim());
  assert.ok(parsed.protocol === 'http:' || parsed.protocol === 'https:', 'object-storage endpoint must use http or https');
  const path = parsed.pathname.replace(/\/+$/, '');
  return `url:${parsed.origin.toLowerCase()}${path}`;
}

function canonicalTargetIdentities({endpoint, service, namespace = SOURCE_OBJECT_NAMESPACE, bucket}) {
  const normBucket = normalizeBucket(bucket);
  const identities = new Set();
  if (service) identities.add(`${normalizeServiceRef(service, namespace)}|${normBucket}`);
  if (endpoint) identities.add(`${normalizeEndpointRef(endpoint)}|${normBucket}`);
  assert.ok(identities.size > 0, 'object-storage target requires an endpoint or service');
  return identities;
}

export function buildObjectProbe(id, mode = OBJECT_CHECK_MODES.LIVE_STORAGE_READBACK) {
  assert.ok(typeof id === 'string' && id.length > 0, 'object probe requires a non-empty id');
  assert.ok(
    mode === OBJECT_CHECK_MODES.LIVE_STORAGE_READBACK || mode === OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE,
    `unsupported object probe mode: ${mode}`,
  );
  const kind = mode === OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE
    ? 'object-storage-restore-probe'
    : 'object-storage-live-readback-probe';
  const body = Buffer.from(`${JSON.stringify({kind, id})}\n`, 'utf8');
  return {key:`restore-drill/object-probe-${id}.json`, kind, mode, body, sha256:sha256Hex(body)};
}

export function signS3Request({method, url, body = Buffer.alloc(0), accessKey, secretKey, region = 'us-east-1', now = new Date()}) {
  const parsed = new URL(url);
  const amzDate = now.toISOString().replace(/[:-]|\.\d{3}/g, '');
  const dateStamp = amzDate.slice(0, 8);
  const payloadHash = sha256Hex(body);
  const canonicalUri = parsed.pathname.split('/').map(seg => encodeURIComponent(decodeURIComponent(seg))).join('/');
  const canonicalHeaders = `host:${parsed.host}\nx-amz-content-sha256:${payloadHash}\nx-amz-date:${amzDate}\n`;
  const signedHeaders = 'host;x-amz-content-sha256;x-amz-date';
  const canonicalRequest = [method.toUpperCase(), canonicalUri, '', canonicalHeaders, signedHeaders, payloadHash].join('\n');
  const scope = `${dateStamp}/${region}/s3/aws4_request`;
  const stringToSign = ['AWS4-HMAC-SHA256', amzDate, scope, sha256Hex(canonicalRequest)].join('\n');
  const signingKey = hmac(hmac(hmac(hmac(`AWS4${secretKey}`, dateStamp), region), 's3'), 'aws4_request');
  const signature = hmac(signingKey, stringToSign).toString('hex');
  return {
    'x-amz-date': amzDate,
    'x-amz-content-sha256': payloadHash,
    authorization: `AWS4-HMAC-SHA256 Credential=${accessKey}/${scope}, SignedHeaders=${signedHeaders}, Signature=${signature}`,
  };
}

export async function putProbeObject(endpoint, bucket, probe, credentials, fetchImpl = fetch) {
  const url = `${endpoint.replace(/\/$/, '')}/${bucket}/${probe.key}`;
  const headers = {
    'content-type': 'application/json',
    ...signS3Request({method:'PUT', url, body:probe.body, ...credentials}),
  };
  const response = await fetchImpl(url, {method:'PUT', headers, body:probe.body});
  assert.ok(response.ok, `object-storage PutObject failed with HTTP ${response.status}`);
  return {bucket, key:probe.key, sha256:probe.sha256, bytes:probe.body.length};
}

export async function getProbeObject(endpoint, bucket, key, credentials, fetchImpl = fetch) {
  const url = `${endpoint.replace(/\/$/, '')}/${bucket}/${key}`;
  const headers = signS3Request({method:'GET', url, ...credentials});
  const response = await fetchImpl(url, {method:'GET', headers});
  assert.equal(response.status, 200, `object-storage GetObject failed with HTTP ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}

export function verifyObjectReadback(expected, actualBytes) {
  assert.match(expected?.sha256 ?? '', /^[a-f0-9]{64}$/, 'missing object probe digest');
  assert.ok(Buffer.isBuffer(actualBytes) || actualBytes instanceof Uint8Array, 'object readback must be bytes');
  const actual = Buffer.from(actualBytes);
  const actualSha256 = sha256Hex(actual);
  assert.equal(actualSha256, expected.sha256, 'withhold recovery: object-storage readback SHA-256 mismatch');
  if (expected.body) {
    assert.equal(Buffer.compare(actual, expected.body), 0, 'withhold recovery: object-storage readback bytes differ');
  }
  return {key:expected.key, sha256:actualSha256, bytes:actual.length};
}

export async function verifyLiveStorageReadback({endpoint, bucket, credentials, probe, fetchImpl = fetch}) {
  const normalizedBucket = normalizeBucket(bucket);
  const bytes = await getProbeObject(endpoint, normalizedBucket, probe.key, credentials, fetchImpl);
  const verified = verifyObjectReadback(probe, bytes);
  return {
    mode: OBJECT_CHECK_MODES.LIVE_STORAGE_READBACK,
    independentObjectRestoreVerified: false,
    bucket: normalizedBucket,
    ...verified,
    scope: 'same-service-and-pvc-durability-only',
  };
}

export async function verifyIndependentObjectRecovery({source, target, probe, fetchImpl = fetch}) {
  assert.ok(source && typeof source === 'object', 'withhold recovery: source object-store descriptor is required');
  assert.ok(target && typeof target === 'object', 'withhold recovery: independent target object-store descriptor is required');
  assert.ok(probe && typeof probe === 'object' && probe.key, 'withhold recovery: object probe is required');

  const sourceIdentities = canonicalTargetIdentities(source);
  const targetIdentities = canonicalTargetIdentities(target);
  for (const identity of targetIdentities) {
    assert.ok(
      !sourceIdentities.has(identity),
      `withhold recovery: independent object recovery target must not resolve to the same object store and bucket as source (${identity})`,
    );
  }

  assert.ok(source.endpoint, 'withhold recovery: source endpoint is required to confirm source unavailability');
  const sourceUrl = `${source.endpoint.replace(/\/$/, '')}/${normalizeBucket(source.bucket)}/${probe.key}`;
  const sourceHeaders = signS3Request({method:'GET', url:sourceUrl, ...source.credentials});
  let sourceUnavailableCheck;
  try {
    const sourceResponse = await fetchImpl(sourceUrl, {method:'GET', headers:sourceHeaders});
    if (sourceResponse.status >= 200 && sourceResponse.status < 300) {
      assert.fail(
        `withhold recovery: source object store still serves probe object (HTTP ${sourceResponse.status}); independent object recovery cannot be claimed while source remains readable`,
      );
    }
    if (sourceResponse.status === 404 || sourceResponse.status === 410 || sourceResponse.status >= 500) {
      sourceUnavailableCheck = `http-${sourceResponse.status}`;
    } else {
      assert.fail(
        `withhold recovery: source object store returned HTTP ${sourceResponse.status} instead of confirming unavailability`,
      );
    }
  } catch (error) {
    if (error instanceof assert.AssertionError) throw error;
    sourceUnavailableCheck = 'unreachable';
  }

  const targetBucket = normalizeBucket(target.bucket);
  const bytes = await getProbeObject(target.endpoint, targetBucket, probe.key, target.credentials, fetchImpl);
  const verified = verifyObjectReadback(probe, bytes);
  return {
    mode: OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE,
    independentObjectRestoreVerified: true,
    sourceUnavailableVerified: true,
    sourceUnavailableCheck,
    bucket: targetBucket,
    ...verified,
  };
}

export function resolveIndependentObjectTarget(env = process.env) {
  const endpoint = env.RESTORE_OBJECT_ENDPOINT?.trim() ?? '';
  const service = env.RESTORE_OBJECT_SERVICE?.trim() ?? '';
  const bucket = env.RESTORE_OBJECT_BUCKET?.trim() ?? '';
  const accessKey = env.RESTORE_OBJECT_ACCESS_KEY_ID?.trim() ?? '';
  const secretKey = env.RESTORE_OBJECT_SECRET_KEY?.trim() ?? '';
  const namespace = env.RESTORE_OBJECT_NAMESPACE?.trim() || SOURCE_OBJECT_NAMESPACE;
  const port = env.RESTORE_OBJECT_PORT?.trim() || SOURCE_OBJECT_PORT;
  const secretName = env.RESTORE_OBJECT_SECRET?.trim() ?? '';

  if (!endpoint && !service && !bucket && !accessKey && !secretKey && !secretName) {
    return null;
  }

  assert.ok(bucket, 'withhold recovery: RESTORE_OBJECT_BUCKET is required when configuring an independent object recovery target');
  assert.ok(
    endpoint || service,
    'withhold recovery: RESTORE_OBJECT_ENDPOINT or RESTORE_OBJECT_SERVICE is required for independent object recovery',
  );
  assert.ok(
    (Boolean(accessKey) === Boolean(secretKey)),
    'withhold recovery: RESTORE_OBJECT_ACCESS_KEY_ID and RESTORE_OBJECT_SECRET_KEY must be provided together',
  );

  if (endpoint) {
    normalizeEndpointRef(endpoint);
    assert.ok(
      accessKey && secretKey,
      'withhold recovery: RESTORE_OBJECT_ACCESS_KEY_ID and RESTORE_OBJECT_SECRET_KEY are required with RESTORE_OBJECT_ENDPOINT',
    );
    return {
      kind: 'endpoint',
      endpoint,
      ...(service ? {service, namespace} : {}),
      bucket,
      credentials: {accessKey, secretKey},
    };
  }

  normalizeServiceRef(service, namespace);
  assert.match(port, /^[1-9][0-9]{0,4}$/, 'withhold recovery: RESTORE_OBJECT_PORT must be a valid TCP port');
  assert.ok(Number(port) <= 65535, 'withhold recovery: RESTORE_OBJECT_PORT must be <= 65535');
  return {
    kind: 'service',
    service,
    namespace,
    port,
    bucket,
    credentials: accessKey ? {accessKey, secretKey} : null,
    secretName: secretName || 'console-object-credentials',
  };
}

function readClusterObjectCredentials(secretName = 'console-object-credentials', namespace = SOURCE_OBJECT_NAMESPACE) {
  const secretField = field => Buffer.from(
    kubectl('get', 'secret', secretName, '-n', namespace, '-o', `jsonpath={.data.${field}}`),
    'base64',
  ).toString('utf8');
  const credentials = {accessKey:secretField('ACCESS_KEY_ID'), secretKey:secretField('ACCESS_SECRET_KEY')};
  assert.ok(credentials.accessKey && credentials.secretKey, `missing ${secretName} credentials`);
  return credentials;
}

async function withServicePortForward({service, namespace = SOURCE_OBJECT_NAMESPACE, port = SOURCE_OBJECT_PORT}, task) {
  const targetRef = service.includes('/') ? service : `service/${service}`;
  const forward = spawn('kubectl', ['port-forward', '-n', namespace, targetRef, `0:${port}`], {stdio:['ignore', 'pipe', 'pipe']});
  try {
    const localPort = await new Promise((resolvePort, rejectPort) => {
      let stdout = '';
      let stderr = '';
      const timer = globalThis.setTimeout(() => rejectPort(new Error(`object-storage port-forward timed out: ${stderr}`)), 30_000);
      forward.stdout.on('data', chunk => {
        stdout += chunk.toString('utf8');
        const match = stdout.match(new RegExp(`Forwarding from 127\\.0\\.0\\.1:(\\d+) -> ${port}`));
        if (match) { globalThis.clearTimeout(timer); resolvePort(match[1]); }
      });
      forward.stderr.on('data', chunk => { stderr += chunk.toString('utf8'); });
      forward.once('error', error => { globalThis.clearTimeout(timer); rejectPort(error); });
      forward.once('exit', code => { globalThis.clearTimeout(timer); rejectPort(new Error(`object-storage port-forward exited (${code}): ${stderr}`)); });
    });
    return await task(`http://127.0.0.1:${localPort}`);
  } finally {
    forward.kill();
  }
}

function readSourceObjectStoreConfig() {
  const bucket = kubectl('get', 'configmap', 'console-object-settings', '-n', SOURCE_OBJECT_NAMESPACE, '-o', 'jsonpath={.data.bucket}');
  assert.ok(bucket, 'missing console-object-settings bucket');
  const credentials = readClusterObjectCredentials('console-object-credentials', SOURCE_OBJECT_NAMESPACE);
  return {service:SOURCE_OBJECT_SERVICE, namespace:SOURCE_OBJECT_NAMESPACE, port:SOURCE_OBJECT_PORT, bucket, credentials};
}

async function withObjectStoreEndpoint(task) {
  const sourceConfig = readSourceObjectStoreConfig();
  return withServicePortForward(sourceConfig, endpoint => task({...sourceConfig, endpoint}));
}

function sql(cluster, statement, variables = {}) {
  const primary = kubectl('get', 'cluster', cluster, '-n', 'console', '-o', 'jsonpath={.status.currentPrimary}');
  assert.ok(primary, `missing primary for ${cluster}`);
  const bindings = Object.entries(variables).flatMap(([key, value]) => ['-v', `${key}=${value}`]);
  return run('kubectl', ['exec', '-i', '-n', 'console', primary, '-c', 'postgres', '--',
    'psql', '-XqAt', '-U', 'postgres', '-d', 'console', '-v', 'ON_ERROR_STOP=1', ...bindings], {input:statement});
}

// Owner-only historical approval fixture, matching the governed_erase fixture in platform test support.
// The live erasure command checks both proofs, the cooling period and legal holds.
export const seed = `
  BEGIN;
  INSERT INTO organizations (id, slug, name, status)
    VALUES (:'org', 'exit-erase-probe', 'Synthetic restore probe', 'ARCHIVED');
  INSERT INTO tenant_encryption_keys
    (org_id, key_scope, key_version, state, alg_id, kek_id, wrapped_dek, key_fingerprint)
    VALUES (:'org', 'mail', 1, 'ACTIVE', 'fixture', 'exit-test', gen_random_bytes(48), gen_random_bytes(32));
  COMMIT;`;

export const erase = `
  BEGIN;
  INSERT INTO organizations (id, slug, name) VALUES ('00000000-0000-0000-0000-00000000face', 'platform', 'Platform')
    ON CONFLICT (id) DO NOTHING;
  SELECT id AS platform FROM organizations WHERE slug = 'platform' \\gset
  INSERT INTO users (id, org_id, display_name, roles)
    SELECT id, :'platform', 'Synthetic erasure operator', ARRAY['SUPER_ADMIN']
    FROM (VALUES (:'requester'::uuid), (:'approver'::uuid)) AS operators(id);
  WITH credentials AS (
    INSERT INTO auth_webauthn_credentials (user_id, org_id, credential_id, passkey_json)
      SELECT id, org_id, gen_random_uuid()::text, '{}' FROM users WHERE id IN (:'requester', :'approver')
      RETURNING id, org_id, user_id
  ) INSERT INTO step_up_assertions
      (ceremony_id, org_id, user_id, credential_row_id, action_kind, object_id, payload_hash, user_verified, asserted_at)
    SELECT CASE WHEN user_id = :'requester' THEN :'opened'::uuid ELSE :'approved'::uuid END,
      org_id, user_id, id, 'OPERATOR_RECOVERY', :'request',
      encode(digest('tenant_erase:' || :'org' || ':' || :'request' || ':' ||
        CASE WHEN user_id = :'requester' THEN 'open' ELSE 'approve' END, 'sha256'), 'hex'),
      true, now() - interval '8 days' FROM credentials;
  INSERT INTO tenant_erase_requests (org_id, id, target_org_id, requested_by, opened_at, open_assertion)
    VALUES (:'platform', :'request', :'org', :'requester', now() - interval '8 days', :'opened');
  UPDATE tenant_erase_requests SET approved_by = :'approver', approved_at = now() - interval '8 days',
    cooling_until = now() - interval '1 day', approve_assertion = :'approved' WHERE id = :'request';
  SELECT platform_force_remove_organization_command(:'org', :'approver',
    replace(gen_random_uuid()::text, '-', '')::char(32), left(replace(gen_random_uuid()::text, '-', ''), 16)::char(16),
    clock_timestamp()) AS outcome \\gset
  COMMIT;
  SELECT json_build_object('org', target_org_id, 'request', id, 'seq', erasure_witness_seq,
    'hash', encode(erasure_witness_hash, 'hex')) FROM tenant_erase_requests
    WHERE id = :'request' AND :'outcome' = 'removed' AND erased_at IS NOT NULL;`;

export const inspect = `
  SELECT json_build_object(
    'tenantPresent', EXISTS (SELECT 1 FROM organizations WHERE id = :'org'),
    'wrappedKeys', (SELECT count(*) FROM tenant_encryption_keys WHERE org_id = :'org' AND wrapped_dek IS NOT NULL),
    'shreddedScopes', (SELECT count(DISTINCT key_scope) FROM tenant_encryption_keys WHERE org_id = :'org'
      AND shredded_request_id = :'request' AND state = 'SHREDDED' AND wrapped_dek IS NULL),
    'hash', (SELECT encode(entry_hash, 'hex') FROM erasure_ledger WHERE org_id = :'org' AND seq = :'seq'));`;

export function verifyErasure(witness, restored) {
  assert.match(witness.hash, /^[a-f0-9]{64}$/, 'missing independent erasure witness');
  assert.ok(Number.isSafeInteger(witness.seq) && witness.seq > 0, 'invalid erasure sequence');
  assert.equal(restored.hash, witness.hash, 'withhold recovery: erasure witness missing or different');
  assert.equal(restored.tenantPresent, false, 'withhold recovery: erased tenant present');
  assert.equal(restored.wrappedKeys, 0, 'withhold recovery: wrapped tenant key present');
  assert.equal(restored.shreddedScopes, 2, 'withhold recovery: missing key scope tombstones');
}

async function drill() {
  assert.match(kubectl('config', 'current-context'), /^kind-platform-exit-[0-9]+$/);
  assert.equal(kubectl('get', 'namespace', 'console', '-o', 'jsonpath={.metadata.labels.env}'), 'exit-test');

  const ids = {org:randomUUID(), request:randomUUID(), requester:randomUUID(), approver:randomUUID(),
    opened:randomUUID(), approved:randomUUID()};
  const census = cluster => sql(cluster, `SELECT
    (SELECT count(*) FROM users WHERE id NOT IN (:'requester', :'approver'))::text || ':' ||
    (SELECT count(*) FROM _sqlx_migrations)::text`, ids);
  const before = census(source);
  assert.ok(Number(before.split(':')[0]) > 0, 'restore must contain the synthetic OTP account');
  const independentTarget = resolveIndependentObjectTarget();
  const objectMode = independentTarget
    ? OBJECT_CHECK_MODES.INDEPENDENT_OBJECT_RESTORE
    : OBJECT_CHECK_MODES.LIVE_STORAGE_READBACK;
  const objectProbe = buildObjectProbe(ids.org, objectMode);
  const sourceObjectConfig = readSourceObjectStoreConfig();
  const objectSeeded = await withServicePortForward(sourceObjectConfig, endpoint =>
    putProbeObject(endpoint, sourceObjectConfig.bucket, objectProbe, sourceObjectConfig.credentials));
  flux('create', 'kustomization', 'console-backup', '--source=OCIRepository/console-deploy',
    '--path=./tests/backup', '--prune', '--interval=1m');
  flux('reconcile', 'kustomization', 'console-backup', '--timeout=120s');
  kubectl('wait', '--for=jsonpath={.status.phase}=completed', 'backup/console-exit-backup', '-n', 'console', '--timeout=600s');

  // Both the insertion and the erasure must be recovered from WAL after the base backup.
  sql(source, seed, ids);
  const beforeErasure = sql(source, "SELECT pg_create_restore_point('exit_before_erasure')");
  assert.match(beforeErasure, /^[0-9A-F]+\/[0-9A-F]+$/);
  const original = JSON.parse(sql(source, erase, ids));
  assert.equal(original.org, ids.org);
  assert.equal(original.request, ids.request);
  writeFileSync(witnessPath, JSON.stringify(original, null, 2));
  const segment = sql(source, "SELECT pg_walfile_name(pg_create_restore_point('exit_after_erasure'))");
  assert.match(segment, /^[0-9A-F]{24}$/);
  sql(source, 'SELECT pg_switch_wal()');
  const deadline = Date.now() + 180_000;
  while (sql(source, `SELECT coalesce(last_archived_wal ~ '^[0-9A-F]{24}$' AND
      last_archived_wal >= :'segment', false) FROM pg_stat_archiver`, {segment}) !== 't') {
    assert.ok(Date.now() < deadline, 'erasure WAL segment did not reach the archive');
    await setTimeout(1000);
  }

  const restore = yaml.load(flux('create', 'kustomization', 'console-restore', '--source=OCIRepository/console-deploy',
    '--path=./tests/restore', '--prune', '--wait', '--interval=1m', '--timeout=8m', '--export'));
  restore.spec.postBuild = {substitute:{BEFORE_ERASURE_LSN:beforeErasure}};
  run('kubectl', ['apply', '-f', '-'], {input:JSON.stringify(restore)});
  flux('reconcile', 'kustomization', 'console-restore', '--timeout=10m');
  for (const cluster of [stale, current]) {
    kubectl('wait', '--for=condition=Ready', `cluster/${cluster}`, '-n', 'console', '--timeout=180s');
  }

  const witness = JSON.parse(readFileSync(witnessPath, 'utf8'));
  const state = cluster => JSON.parse(sql(cluster, inspect, witness));
  const preErasure = state(stale);
  assert.deepEqual(preErasure, {tenantPresent:true, wrappedKeys:1, shreddedScopes:0, hash:null},
    'PITR must reach the tenant and key before erasure');
  assert.throws(() => verifyErasure(witness, preErasure), /withhold recovery/);
  const postErasure = state(current);
  verifyErasure(witness, postErasure);
  const after = census(current);
  assert.equal(after, before, 'synthetic users and migration lineage must survive S3 recovery');

  let objectStorageCheck;
  if (independentTarget) {
    const runIndependentVerification = async (sourceDescriptor, fetchImpl = fetch) => {
      if (independentTarget.kind === 'endpoint') {
        return verifyIndependentObjectRecovery({
          source: sourceDescriptor,
          target: independentTarget,
          probe: objectProbe,
          fetchImpl,
        });
      }
      const targetCredentials = independentTarget.credentials
        ?? readClusterObjectCredentials(independentTarget.secretName, independentTarget.namespace);
      return withServicePortForward(independentTarget, targetEndpoint => verifyIndependentObjectRecovery({
        source: sourceDescriptor,
        target: {
          endpoint: targetEndpoint,
          service: independentTarget.service,
          namespace: independentTarget.namespace,
          bucket: independentTarget.bucket,
          credentials: targetCredentials,
        },
        probe: objectProbe,
        fetchImpl,
      }));
    };

    let sourceForwarded = false;
    try {
      objectStorageCheck = await withServicePortForward(sourceObjectConfig, sourceEndpoint => {
        sourceForwarded = true;
        return runIndependentVerification({...sourceObjectConfig, endpoint:sourceEndpoint});
      });
    } catch (error) {
      if (sourceForwarded || error instanceof assert.AssertionError || !String(error?.message ?? '').startsWith('object-storage port-forward')) {
        throw error;
      }
      const unreachableSourceEndpoint = 'http://source-object-store.unavailable.invalid';
      const unreachableSourceOrigin = new URL(unreachableSourceEndpoint).origin;
      objectStorageCheck = await runIndependentVerification(
        {...sourceObjectConfig, endpoint:unreachableSourceEndpoint},
        (url, init) => {
          if (new URL(String(url)).origin === unreachableSourceOrigin) {
            return Promise.reject(new Error('source object-store service is unavailable'));
          }
          return fetch(url, init);
        },
      );
    }
  } else {
    objectStorageCheck = await withObjectStoreEndpoint(({endpoint, bucket, credentials}) =>
      verifyLiveStorageReadback({endpoint, bucket, credentials, probe:objectProbe}));
  }

  assert.equal(objectStorageCheck.sha256, objectSeeded.sha256);
  writeFileSync(`${evidence}/restore.json`, JSON.stringify({before, after, source, recovered:current,
    withheld:stale, beforeErasure, erasureWal:segment, preErasure, postErasure, objectStorageCheck}, null, 2));
}

if (import.meta.main) await drill();
