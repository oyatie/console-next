// SPDX-License-Identifier: LicenseRef-Proprietary
// Class B uses the deployable binary and synthetic database; no e2e feature or dev-auth is compiled in.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const origin=process.env.PLATFORM_TEST_URL;
assert.ok(origin,'PLATFORM_TEST_URL must target the ephemeral stack');
// Derived from Apalis default keep_alive (30s) * 4, covering the 5s
// /api/v1/status/evidence cache TTL plus brief worker restart headroom.
const rawWorkerMaxAge=process.env.PLATFORM_WORKER_MAX_AGE_SECONDS??'120';
assert.match(rawWorkerMaxAge,/^\d+$/,'PLAT_API_PROBE: PLATFORM_WORKER_MAX_AGE_SECONDS must be a non-negative integer');
const workerMaxAgeSeconds=Number(rawWorkerMaxAge);

function readApiProbe() {
  if (process.env.PLATFORM_API_PROBE_FILE) {
    return JSON.parse(readFileSync(process.env.PLATFORM_API_PROBE_FILE, 'utf8'));
  }
  if (existsSync('/app/api-probe.json')) {
    return JSON.parse(readFileSync('/app/api-probe.json', 'utf8'));
  }
  if (existsSync('.tmp/exit-bundle/revision.json')) {
    const { image } = JSON.parse(readFileSync('.tmp/exit-bundle/revision.json', 'utf8'));
    if (image) {
      const dir = mkdtempSync(join(tmpdir(), 'platform-api-probe-'));
      let containerId = '';
      try {
        containerId = execFileSync('docker', ['create', image], { encoding: 'utf8' }).trim();
        const target = join(dir, 'api-probe.json');
        execFileSync('docker', ['cp', `${containerId}:/app/api-probe.json`, target], { stdio: 'pipe' });
        return JSON.parse(readFileSync(target, 'utf8'));
      } finally {
        if (containerId) {
          try { execFileSync('docker', ['rm', '-f', containerId], { stdio: 'ignore' }); } catch {}
        }
        rmSync(dir, { recursive: true, force: true });
      }
    }
  }
  const here = dirname(fileURLToPath(import.meta.url));
  const raw = execFileSync(process.execPath, [
    join(here, 'api-probe.mjs'),
    resolve(here, '../../backend/openapi/openapi.yaml'),
    'a'.repeat(40),
  ], { encoding: 'utf8' });
  return JSON.parse(raw);
}

test('both the built Korean web shell and runtime API are served by the image',async()=>{
  const response=await fetch(origin);assert.equal(response.status,200);
  const html=await response.text();assert.match(html,/<!doctype html>/i);assert.match(html,/lang="ko"/);
  const health=await fetch(`${origin}/healthz`).then(r=>r.json());assert.equal(health.status,'ok');assert.equal(health.role,'api');
});
test('readiness proves runtime and all three command database pools',async()=>{
  const response=await fetch(`${origin}/readyz`);assert.equal(response.status,200);
  const body=await response.json();assert.equal(body.status,'ready');
  for(const name of ['database','leave_command_database','ontology_command_database','platform_force_command_database']) assert.equal(body[name],'ready',name);
});
test('real API route probe verifies public status evidence and protected unauthorized refusal',async()=>{
  const evidence=await fetch(`${origin}/api/v1/status/evidence`);
  assert.equal(evidence.status,200,'PLAT_API_PROBE: /api/v1/status/evidence must return 200');
  assert.match(evidence.headers.get('content-type')??'',/^application\/json\b/i,'PLAT_API_PROBE: /api/v1/status/evidence must return JSON');
  const evidenceBody=await evidence.json();
  assert.equal(evidenceBody.schema,1,'PLAT_API_PROBE: status evidence schema must be 1');
  const workerAge=evidenceBody.worker_age_seconds;
  assert.ok(
    typeof workerAge==='number'&&Number.isFinite(workerAge)&&workerAge>=0&&workerAge<=workerMaxAgeSeconds,
    `PLAT_API_PROBE: dispatch worker heartbeat missing or stale (worker_age_seconds=${JSON.stringify(workerAge)}, allowed 0..${workerMaxAgeSeconds}s)`,
  );
  const probe=readApiProbe();
  assert.match(probe.path??'',/^\/api\/[A-Za-z0-9/_-]+$/,'PLAT_API_PROBE: api-probe.json must declare a valid API path');
  assert.equal(probe.code,'unauthorized','PLAT_API_PROBE: api-probe.json must expect unauthorized');
  const unauth=await fetch(`${origin}${probe.path}`);
  assert.equal(unauth.status,401,`PLAT_API_PROBE: unauthenticated ${probe.path} must return 401`);
  const body=await unauth.json();
  assert.equal(body.error?.code,'unauthorized',`PLAT_API_PROBE: unauthenticated ${probe.path} must return error.code unauthorized`);
});
test('the release binary exposes no development identity endpoint',async()=>{
  const response=await fetch(`${origin}/api/v1/dev-auth/session`,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({persona:'vendor'})});
  assert.equal(response.status,404);
});

test('cold-start sign-in seeds an enrollment session and refuses business access and replay',async()=>{
  const encoded=execFileSync('kubectl',['get','secret','console-api','-n','console','-o','jsonpath={.data.CONSOLE_COLDSTART_OTP}'],{encoding:'utf8'});
  const otp=Buffer.from(encoded,'base64').toString();
  const redeem=()=>fetch(`${origin}/api/v1/auth/otp/redeem`,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({otp})});
  const response=await redeem();assert.equal(response.status,200,'PLAT_COLDSTART: one-time code must redeem');
  const session=await response.json();assert.equal(session.requires_passkey_setup,true);
  const headers={authorization:`Bearer ${session.access_token}`};
  const consent=await fetch(`${origin}/api/v1/auth/privacy-consent/status`,{method:'POST',headers});
  assert.equal(consent.status,200,'PLAT_COLDSTART: enrollment session must reach the consent notice');
  assert.equal((await consent.json()).accepted,false,'PLAT_COLDSTART: a fresh account has not accepted consent');
  const me=await fetch(`${origin}/api/v1/users/me`,{headers});
  assert.equal(me.status,403,'PLAT_COLDSTART: enrollment session must not read business APIs');
  assert.equal((await me.json()).error?.code,'passkey_required','PLAT_COLDSTART: business access must require a passkey');
  const replay=await redeem();assert.equal(replay.status,401,'PLAT_COLDSTART: one-time code replay must be refused');
});
