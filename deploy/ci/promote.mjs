// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, lstatSync, mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { load } from 'js-yaml';
import { readEnvironment } from './environment.mjs';
import { attemptJobs, collectSuiteRuns, jobNames, missingRun } from './gates.mjs';
import gatesPolicy from '../gates.json' with {type:'json'};

export function discoverEnvironments(root = '.', environment) {
  const channels = new Set();
  return readdirSync(join(root, 'deploy/clusters'), {withFileTypes:true})
    .filter(entry => entry.isDirectory()).map(entry => {
      const {target, channel} = readEnvironment(entry.name, root);
      if (channel === undefined) return null;
      assert.ok(!channels.has(channel), 'PROMOTE_ENVIRONMENT: channels must be unique');
      channels.add(channel);
      return {environment:entry.name, target, channel};
    }).filter(row => row && (!environment || row.environment === environment))
    .sort((a, b) => a.environment.localeCompare(b.environment));
}

export function assertPromotion({sha, repository, run, jobs, gatesResult, currentRevision}, root = '.') {
  assert.ok(typeof repository === 'string' && repository.length > 0 && run?.event === 'push' &&
    run.head_branch === 'dev' && run.head_repository?.full_name === repository,
  'PROMOTE_FORK: require a dev push in this repository');
  assert.ok(typeof sha === 'string' && /^(?!0{40}$)[a-f0-9]{40}$/.test(sha) && run.path === '.github/workflows/platform.yml' &&
    run.head_sha === sha && run.status === 'completed' && run.conclusion === 'success' &&
    Number.isSafeInteger(run.id) && run.id > 0 && Array.isArray(jobs) && jobs.length > 0 &&
    new Set(jobs.map(job => job?.id)).size === jobs.length && jobs.every(job =>
      Number.isSafeInteger(job?.id) && job.id > 0 && typeof job.name === 'string' && job.name.length > 0 &&
      job.run_id === run.id && job.head_sha === sha &&
      job.status === 'completed' && job.conclusion === 'success'),
  'PROMOTE_NOT_GREEN: require completed successful jobs for this platform run and SHA');
  const workflow = load(readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8'));
  for (const [id, job] of Object.entries(workflow.jobs)) {
    const name = job.name;
    assert.ok(typeof name === 'string' && name.trim().length > 0,
      `PROMOTE_NOT_GREEN: missing display name for ${id}`);
    const expected = jobNames(job, run.event).sort();
    if (!job.strategy?.matrix) {
      assert.equal(jobs.filter(actual => actual.name === name ||
        (job.uses && actual.name.startsWith(`${name} / `))).length, 1,
        `PROMOTE_NOT_GREEN: missing ${name}`);
      continue;
    }
    const actual = jobs.filter(actualJob => expected.includes(actualJob.name)).map(actualJob => actualJob.name).sort();
    assert.deepEqual(actual, expected, `PROMOTE_NOT_GREEN: require every ${name} matrix job exactly once`);
  }
  assert.equal(gatesResult, 'pass', 'PROMOTE_GATES: release gates must pass');
  assert.ok(currentRevision === null ||
    spawnSync('git', ['rev-parse', '--is-shallow-repository'], {cwd:root, encoding:'utf8'}).stdout?.trim() === 'false',
  'PROMOTE_NOT_DESCENDANT: channel ancestry requires a full checkout (fetch-depth: 0)');
  assert.ok(currentRevision === null || typeof currentRevision === 'string' &&
    /^(?!0{40}$)[a-f0-9]{40}$/.test(currentRevision) &&
    spawnSync('git', ['merge-base', '--is-ancestor', currentRevision, sha], {cwd:root}).status === 0,
  'PROMOTE_NOT_DESCENDANT: channel history must be known and an ancestor of the candidate');
}

export function validatePredicate(predicate, sha, runUrl) {
  assert.ok(predicate?.inputs?.backend === sha && predicate.inputs.web === sha &&
    predicate.runner?.kind === 'gha' && typeof runUrl === 'string' &&
    /^https:\/\/github\.com\/[^/]+\/[^/]+\/actions\/runs\/[1-9][0-9]*\/attempts\/[1-9][0-9]*$/.test(runUrl) &&
    predicate.runner.url === runUrl &&
    ['normal', 'long'].includes(predicate.bake) && predicate.approver === null &&
    Array.isArray(predicate.gates) && predicate.gates.length === Object.keys(gatesPolicy.checks).length &&
    new Set(predicate.gates.map(gate => gate?.name)).size === predicate.gates.length &&
    predicate.gates.every(gate => Object.hasOwn(gatesPolicy.checks, gate?.name) && gate.result === 'pass'),
  'PROMOTE_GATES: require the complete passing predicate for this SHA and promotion run');
}

export async function collectPlatformProof(github, repository, runId, root = '.') {
  assert.ok(Number.isSafeInteger(runId) && runId > 0, 'PROMOTE_NOT_GREEN: select a platform run');
  const [owner, repo] = repository.split('/');
  const {data:run} = await github.rest.actions.getWorkflowRun({owner, repo, run_id:runId});
  assert.ok(run.id === runId && Number.isSafeInteger(run.run_attempt) && run.run_attempt > 0,
    'PROMOTE_NOT_GREEN: require the selected run and a known attempt');
  const jobs = await attemptJobs(github, {owner, repo, per_page:100}, runId, run.run_attempt);
  const proof = {sha:run.head_sha, repository, run, jobs, gatesResult:'pass', currentRevision:null};
  assertPromotion(proof, root);
  return proof;
}

// The green dev push platform run at a nightly commit, or why the night ships nothing.
async function headPlatformProof(github, repository, sha, root = '.') {
  const [owner, repo] = repository.split('/');
  const {data} = await github.rest.actions.listWorkflowRuns({owner, repo, workflow_id:'platform.yml', branch:'dev',
    event:'push', head_sha:sha, per_page:100});
  const [run] = data.workflow_runs.filter(run => run.head_sha === sha).sort((a, b) => b.id - a.id);
  if (!run) return {reason:`${sha} has no dev push platform run`};
  // Re-running a red platform run, recovery rehearsal included, would let a person choose what production gets.
  if (run.run_attempt !== 1) return {reason:`platform run ${run.id} at ${sha} is a re-run`};
  if (run.status !== 'completed' || run.conclusion !== 'success') {
    return {reason:`platform run ${run.id} at ${sha} is ${run.status === 'completed' ? run.conclusion : run.status}`};
  }
  try {
    return {proof:await collectPlatformProof(github, repository, run.id, root)};
  } catch (error) {
    if (!(error instanceof assert.AssertionError)) throw error;
    return {reason:error.message};
  }
}

// The nightly run tests its own commit: nothing when that commit's platform run is not green or it was refused before,
// and otherwise only the suites still without green evidence there. A suite already green is not run again, because
// that would be a retry; with none left, promotion publishes the commit from the evidence it has.
export async function planNightly(github, repository, sha, run, root = '.') {
  // Re-running the nightly run would test its commit again; the rerun itself refuses that commit for good.
  if (run.attempt !== 1) return {suites:[], reason:`nightly run ${run.id} is a re-run`};
  const {proof, reason} = await headPlatformProof(github, repository, sha, root);
  if (reason) return {suites:[], reason};
  const {runs, refusals} = await collectSuiteRuns(github, 'production', proof, {root, ownRun:run.id});
  const refused = refusals.filter(refusal => !refusal.endsWith(` (${missingRun})`));
  if (refused.length) return {suites:[], reason:refused.join(', ')};
  return {suites:gatesPolicy.environmentSuites.production.filter(suite => !runs.some(({workflow}) => workflow === suite))};
}

// Production follows only a green first-attempt scheduled nightly run on dev in this repository, at that run's commit.
export async function nightlyProof(github, repository, runId, root = '.') {
  const [owner, repo] = repository.split('/');
  const {data:run} = await github.rest.actions.getWorkflowRun({owner, repo, run_id:runId});
  if (run.id !== runId || run.event !== 'schedule' || run.head_branch !== 'dev' || run.head_repository?.full_name !== repository ||
    !gatesPolicy.suiteCallers.some(file => run.path === `.github/workflows/${file}`)) {
    return {reason:`run ${runId} is not a nightly production run`};
  }
  if (run.run_attempt !== 1) return {reason:`nightly run ${runId} is a re-run`};
  if (run.status !== 'completed' || run.conclusion !== 'success') return {reason:`nightly run ${runId} is not green`};
  return headPlatformProof(github, repository, run.head_sha, root);
}

const executeTool = (bin, args, options = {}) => execFileSync(bin, args, {
  encoding:'utf8', maxBuffer:64 * 1024 * 1024, ...options,
});

// Resolve mutable tags once, then verify and pull only that digest.
export async function publishEnvironment({github, proof, environment, predicate, runUrl, directory,
  root = '.', candidateRoot = root}, execute = executeTool) {
  validatePredicate(predicate, proof.sha, runUrl);
  assertPromotion(proof, root);
  const {channel} = readEnvironment(environment, root);
  assert.ok(channel, 'PROMOTE_ENVIRONMENT: select a configured channel');
  // Re-running a production promotion would let a person choose when production moves; the next night publishes instead.
  if (environment === 'production' && !runUrl.endsWith('/attempts/1')) {
    return {published:false, code:'PROMOTE_ATTEMPT', summary:'production not published: a re-run promotion attempt'};
  }
  const {runs:suiteRuns, refusals} = await collectSuiteRuns(github, environment, proof, {root:candidateRoot});
  if (refusals.length) {
    return {published:false, code:'PROMOTE_SUITES', summary:`${environment} not published: ${refusals.join(', ')}`};
  }
  const deploy = `ghcr.io/${proof.repository.toLowerCase()}/console-deploy`;
  const issuer = '--certificate-oidc-issuer=https://token.actions.githubusercontent.com';
  const identity = workflow => `--certificate-identity=https://github.com/${proof.repository}/.github/workflows/${workflow}.yml@refs/heads/dev`;
  const type = 'https://cosskorea.com/attestations/console-gates/v1';
  const signatureRefusal = /no (matching )?signatures?|none of the expected identities matched|certificate.*(identity|subject)/i;
  const resolve = (tag, optional = false) => {
    let result;
    try { result = execute('buildx', ['imagetools', 'inspect', `${deploy}:${tag}`, '--format', '{{json .Manifest}}']); }
    catch (error) {
      const absent = /MANIFEST_UNKNOWN|manifest unknown/i.test(String(error.stderr)) ||
        String(error.stderr).trim() === `ERROR: ${deploy}:${tag}: not found`;
      if (optional && absent) return null;
      throw error;
    }
    const {digest} = JSON.parse(result);
    assert.match(digest ?? '', /^sha256:[a-f0-9]{64}$/, 'PROMOTE_ARTIFACT: require an OCI digest');
    return `${deploy}@${digest}`;
  };
  const pull = (ref, name, workflow) => {
    if (workflow) execute('cosign', ['verify', issuer, identity(workflow), ref]);
    const output = join(directory, name);
    mkdirSync(output, {recursive:true});
    execute('flux', ['pull', 'artifact', `oci://${ref}`, `--output=${output}`]);
    return {output, revision:JSON.parse(readFileSync(join(output, 'revision.json'), 'utf8'))};
  };
  const current = resolve(channel, true);
  let currentRevision = null;
  if (current) {
    const {revision} = pull(current, 'current', 'promote');
    assert.equal(revision.environment, environment, 'PROMOTE_ENVIRONMENT: channel environment mismatch');
    currentRevision = revision.revision;
    if (currentRevision === proof.sha) {
      return {published:false, code:'PROMOTE_CURRENT', summary:`${environment} already carries ${proof.sha}`};
    }
  }
  assertPromotion({...proof, currentRevision}, root);
  const immutableTag = `${channel}-${proof.sha}`;
  let artifact = resolve(immutableTag, true);
  const shadow = resolve(`shadow-${proof.sha}`);
  const {output, revision} = pull(shadow, 'shadow', 'platform');
  assert.equal(revision.revision, proof.sha, 'PROMOTE_NOT_GREEN: shadow must match the platform SHA');
  const imageRepository = `ghcr.io/${proof.repository.toLowerCase()}/console`;
  assert.ok(revision.image?.startsWith(`${imageRepository}@sha256:`), 'PROMOTE_ARTIFACT: unexpected image repository');
  assert.match(revision.image, /@sha256:[a-f0-9]{64}$/, 'PROMOTE_ARTIFACT: require the built image digest');
  const bundle = join(directory, 'bundle');
  execute(process.execPath, [join(import.meta.dirname, 'render.mjs'), environment, revision.image, bundle],
    {cwd:candidateRoot, env:{...process.env, GITHUB_SHA:proof.sha}});
  if (readEnvironment(environment, candidateRoot).target === 'kubernetes') {
    execute('bash', [join(import.meta.dirname, 'validate.sh'), bundle], {cwd:candidateRoot});
  }
  cpSync(join(output, 'image-sbom.json'), join(bundle, 'image-sbom.json'));
  if (artifact) {
    // A prior attempt may have pushed before signing; authorize its bytes against the verified build.
    const {output:existing} = pull(artifact, 'immutable');
    const files = readdirSync(bundle, {recursive:true}).sort();
    assert.deepEqual(readdirSync(existing, {recursive:true}).sort(), files,
      'PROMOTE_ARTIFACT: immutable contents differ from the verified build');
    for (const file of files) {
      const expected = lstatSync(join(bundle, file));
      const actual = lstatSync(join(existing, file));
      assert.ok(expected.isDirectory() ? actual.isDirectory() : expected.isFile() && actual.isFile() &&
        readFileSync(join(bundle, file)).equals(readFileSync(join(existing, file))),
      'PROMOTE_ARTIFACT: immutable contents differ from the verified build');
    }
  } else {
    const {digest} = JSON.parse(execute('flux', ['push', 'artifact', `oci://${deploy}:${immutableTag}`,
      `--path=${bundle}`, `--source=https://github.com/${proof.repository}`, `--revision=${proof.sha}`, '--output=json']));
    assert.match(digest ?? '', /^sha256:[a-f0-9]{64}$/, 'PROMOTE_ARTIFACT: require the published digest');
    artifact = `${deploy}@${digest}`;
    assert.throws(() => execute('cosign', ['verify', issuer, identity('promote'), artifact]), signatureRefusal,
      'PROMOTE_ARTIFACT: unsigned negative control unexpectedly verified');
  }
  execute('cosign', ['sign', '--yes', artifact]);
  execute('cosign', ['attest', '--yes', '--type', type, '--predicate', join(directory, 'console-gates.json'), artifact]);
  execute('cosign', ['verify', issuer, identity('promote'), artifact]);
  assert.throws(() => execute('cosign', ['verify', issuer, identity('platform'), artifact]), signatureRefusal,
    'PROMOTE_ARTIFACT: build identity must not verify a promotion');
  let statements;
  try {
    const envelopes = execute('cosign', ['verify-attestation', '--type', type, issuer, identity('promote'), artifact]);
    statements = envelopes.trim().split('\n').flatMap(line => JSON.parse(line))
      .map(envelope => JSON.parse(Buffer.from(envelope.payload, 'base64').toString()));
  } catch (cause) { throw new Error('PROMOTE_GATES: missing or unverifiable gates attestation', {cause}); }
  assert.ok(statements.length > 0, 'PROMOTE_GATES: missing gates attestation');
  for (const statement of statements) {
    assert.ok(statement.predicateType === type && statement.subject?.some(subject =>
      subject.digest?.sha256 === artifact.split(':').at(-1)), 'PROMOTE_GATES: attestation subject mismatch');
    // An immutable artifact may have been attested by an earlier successful promotion attempt.
    validatePredicate(statement.predicate, proof.sha, statement.predicate?.runner?.url);
    assert.ok(statement.predicate.runner.url.startsWith(`https://github.com/${proof.repository}/actions/runs/`),
      'PROMOTE_GATES: attestation must belong to this repository');
  }
  execute('flux', ['tag', 'artifact', `oci://${artifact}`, `--tag=${channel}`]);
  const summary = [`${environment}: ${artifact}`,
    'Verified promotion signature, gates attestation and identity negative controls.',
    ...suiteRuns.map(({workflow, id, run_attempt, html_url}) =>
      `- ${workflow}: [run ${id}, attempt ${run_attempt}](${html_url}/attempts/${run_attempt})`),
  ].join('\n');
  return {published:true, artifact, summary};
}
