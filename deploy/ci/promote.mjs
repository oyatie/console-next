// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { load } from 'js-yaml';
import { refusedSigner, refusedUnsigned, retryOutages } from './cosign-retry.mjs';
import { readEnvironment } from './environment.mjs';
import { attemptJobs, calledSuite, candidateRuns, collectSuiteRuns, devNightly, jobNames, missingRun, rerunGate } from './gates.mjs';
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

const suiteGate = workflow => workflow.replace(/\.yml$/, '');

// The gates workflow's predicate carries the release gates; an environment's attested predicate adds a passing gate
// per suite in its policy and the first-attempt suite runs it was published from.
export function validatePredicate(predicate, sha, runUrl, environment) {
  const suites = environment ? gatesPolicy.environmentSuites[environment] : [];
  const names = [...Object.keys(gatesPolicy.checks), ...suites.map(suiteGate)];
  assert.ok(predicate?.inputs?.backend === sha && predicate.inputs.web === sha &&
    predicate.runner?.kind === 'gha' && typeof runUrl === 'string' &&
    /^https:\/\/github\.com\/[^/]+\/[^/]+\/actions\/runs\/[1-9][0-9]*\/attempts\/[1-9][0-9]*$/.test(runUrl) &&
    predicate.runner.url === runUrl &&
    ['normal', 'long'].includes(predicate.bake) && predicate.approver === null &&
    Array.isArray(predicate.gates) && predicate.gates.length === names.length &&
    new Set(predicate.gates.map(gate => gate?.name)).size === predicate.gates.length &&
    predicate.gates.every(gate => names.includes(gate?.name) && gate.result === 'pass') &&
    (suites.length ? Array.isArray(predicate.suites) && suites.every(workflow => predicate.suites.some(run => run?.workflow === workflow)) &&
      predicate.suites.every(run => suites.includes(run?.workflow) && Number.isSafeInteger(run.id) && run.id > 0 && run.run_attempt === 1)
      : predicate.suites === undefined),
  'PROMOTE_GATES: require the complete passing predicate for this SHA and promotion run');
}

// What an environment attests: the release-gate predicate, plus its suite gates and runs when its policy has suites.
export function environmentPredicate(predicate, environment, suiteRuns) {
  const suites = gatesPolicy.environmentSuites[environment];
  // A suite passes only with an accepted run; validation refuses the failed gate rather than this function assuming one.
  const passed = workflow => suiteRuns.some(run => run.workflow === workflow);
  return suites.length ? {...predicate, gates:[...predicate.gates, ...suites.map(workflow => ({name:suiteGate(workflow), result:passed(workflow) ? 'pass' : 'fail'}))],
    suites:suiteRuns.map(({workflow, id, run_attempt}) => ({workflow, id, run_attempt}))} : predicate;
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

// The green first-attempt dev push platform run at a nightly commit, or why the night ships nothing. As for the suites, a
// re-run or red platform run at the commit from any event refuses it, recovery rehearsal included, because re-running
// one would let a person choose what production gets. An unfinished one leaves the commit `pending`.
async function headPlatformProof(github, repository, sha, root = '.') {
  const [owner, repo] = repository.split('/');
  const {refusal, run:refused, green, unfinished} = await candidateRuns(github, {owner, repo, per_page:100}, 'platform.yml', sha);
  if (refusal) return {reason:`platform run ${refused.id} at ${sha} is ${refused.run_attempt === 1 ? refusal : 'a re-run'}`};
  if (unfinished.length) return {reason:`platform run ${unfinished[0].id} at ${sha} is ${unfinished[0].status}`, pending:true};
  const run = green.find(run => run.event === 'push' && run.head_branch === 'dev');
  if (!run) return {reason:`${sha} has no dev push platform run`};
  const rerun = await rerunGate(github, repository, sha);
  if (rerun) return {reason:rerun};
  try {
    return {proof:await collectPlatformProof(github, repository, run.id, root)};
  } catch (error) {
    if (!(error instanceof assert.AssertionError)) throw error;
    return {reason:error.message};
  }
}

const hour = 60 * 60 * 1000;

// A host night runs from 21:00 UTC, when the production host's 00:00-05:59 KST window has just closed, to the next 21:00
// UTC. Production moves at most once a host night.
function hostNight(now) {
  const start = new Date(now).setUTCHours(21, 0, 0, 0);
  return start > now ? start - 24 * hour : start;
}

// Host nights on which production may move once more after its first publish, each named by its start and why. An entry
// changes nothing once its night has ended, and a test fails while any is more than 7 days old, so the list stays short.
export const secondMoveNights = [];

export const staleNights = now => secondMoveNights.filter(({night}) => now - Date.parse(night) > 7 * 24 * hour);

const promotionRuns = 'GET /repos/{owner}/{repo}/actions/workflows/{workflow_id}/runs';
const promotionsSince = (owner, repo, since) => ({owner, repo, per_page:100, workflow_id:'promote.yml', event:'workflow_run',
  created:`>=${new Date(since).toISOString().replace(/\.\d+Z$/, 'Z')}`});

// A listed run that is this repository's promotion, with the nightly run that woke it (`nightly`, from the run name); none
// for a run a platform run woke, which promotes preview alone.
function promotionRun(run, repository) {
  if (run?.path !== '.github/workflows/promote.yml' || run.event !== 'workflow_run' || run.head_repository?.full_name !== repository) return;
  const woken = /^Environment promotion after (.+) run ([1-9]\d*)$/.exec(run.display_title ?? '');
  if (woken?.[1] === 'Platform validation and images') return;
  return {run, ...(woken?.[1] === 'Nightly production candidate' && {nightly:Number(woken[2])})};
}

// The promotion runs woken since `since`, each with the nightly run that woke it and, when its production job moved the
// channel, the commit (`sha`) and when (`at`). That job ends green when it refuses too, so only its last step, which runs
// once the channel has moved and is named for the commit, counts as a publish. A run that ended skipped ran no job: its
// jobs are not read.
async function promotions(github, repository, since) {
  const [owner, repo] = repository.split('/');
  const listed = await github.paginate(promotionRuns, promotionsSince(owner, repo, since));
  const found = [];
  for (const entry of listed.map(run => promotionRun(run, repository)).filter(Boolean)) {
    const jobs = entry.run.conclusion === 'skipped' ? [] : await attemptJobs(github, {owner, repo, per_page:100}, entry.run.id, 1);
    const job = jobs.find(job => job.name === 'Promote environment · production');
    const step = job?.steps?.find(step => step.conclusion === 'success' && /^Published production · [a-f0-9]{40}$/.test(step.name));
    // A publish whose time is unknown counts as this host night's.
    found.push({...entry, ...(step && {sha:step.name.slice(-40), at:Date.parse(step.completed_at) || Infinity})});
  }
  return found;
}

// A plan that waits, calling no suite, on the promotion after the nightly run that proved the commit. Its `watch`, which
// the planning step polls lightly until that promotion settles, is no field of the plan itself.
const awaiting = (watch, promotion) => Object.defineProperty({suites:[], pending:true,
  skip:`nightly run ${watch.nightly} proved this commit, and its promotion ${promotion ? `run ${promotion.id} is ${promotion.status}` : 'has not started'}`},
  'watch', {value:{...watch, ...(promotion && {promotion:promotion.id})}});

const lastPublish = found => found.filter(entry => entry.sha).sort((a, b) => b.at - a.at)[0];

// When this host night's publishes leave production no move: one publish, or two on a listed night. It gives the newest
// publish and the rule, which planning and publishing both name.
function nightSpent(found, night) {
  const tonight = found.filter(entry => entry.sha && entry.at >= night);
  const twice = secondMoveNights.some(entry => Date.parse(entry.night) === night);
  if (tonight.length < (twice ? 2 : 1)) return;
  return {last:lastPublish(tonight), rule:twice ? 'at most twice this host night, by its listed exception' : 'at most once a night'};
}

// The nightly run tests its own commit: nothing when that commit's platform run is not green or it was refused before.
// It calls no suite (`skip`) when the commit is the one production publishes, when production was already published this
// host night, or when another nightly run at the commit is still in progress. It waits, calling no suite, while the
// promotion after the newest green nightly run at the commit can still publish it, so a suite called again then cannot
// refuse a commit that run proved. Otherwise it proves the commit afresh: it calls every suite but one whose dev push run
// is green there, or still in progress (`waiting`), which publishing then requires green. Promotion acts only on a run
// that called a suite, so a run that calls none never publishes.
export async function planNightly(github, repository, sha, run, root = '.', now = Date.now()) {
  // Re-running the nightly run would test its commit again; the rerun itself refuses that commit for good.
  if (run.attempt !== 1) return {suites:[], reason:`nightly run ${run.id} is a re-run`};
  const {proof, reason, pending} = await headPlatformProof(github, repository, sha, root);
  if (reason) return {suites:[], reason, ...(pending && {pending})};
  const {runs, refusals, pending:waiting, covering, proven} = await collectSuiteRuns(github, 'production', proof, {root, ownRun:run.id});
  const refused = refusals.filter(refusal => !refusal.endsWith(` (${missingRun})`));
  if (refused.length) return {suites:[], reason:refused.join(', ')};
  if (covering) return {suites:[], skip:`nightly run ${covering.id} is ${covering.status}`};
  // Only a promotion after a green nightly run at the commit can have published it, and dev only moves forward, so the
  // listing reaches back to the newest such run, and to the host night before this one for the once-a-night rule.
  const night = hostNight(now);
  const found = await promotions(github, repository, Math.min(night - 24 * hour, Date.parse(proven?.created_at) || Infinity));
  const last = lastPublish(found);
  if (last?.sha === sha) return {suites:[], skip:`${sha} is the commit production publishes, from promotion run ${last.run.id}`};
  const spent = nightSpent(found, night);
  if (spent) return {suites:[], skip:`promotion run ${spent.last.run.id} published production this host night, and production moves ${spent.rule}`};
  if (proven) {
    // A promotion not started 12 hours after its nightly run ended, longer than any schedule delay measured here, never will.
    const watch = {nightly:proven.id, since:proven.created_at, expires:Date.parse(proven.updated_at) + 12 * hour};
    const after = found.find(entry => entry.nightly === proven.id)?.run;
    if (after ? after.status !== 'completed' : !(now >= watch.expires)) return awaiting(watch, after);
  }
  const covered = [...runs, ...waiting].map(({workflow}) => workflow);
  return {suites:gatesPolicy.environmentSuites.production.filter(suite => !covered.includes(suite)),
    ...(waiting.length && {waiting:waiting.map(({workflow, id}) => `${workflow} (dev push run ${id})`)})};
}

// One read while a plan waits on a promotion, so waiting stays far inside the token's hourly request limit: the awaited
// run by its ID once a plan has seen it, else one page of the promotion runs since the proving run was created, reading no
// job. It returns the plan that waits on, naming the promotion's status, or nothing once the promotion has completed or
// the expiry has passed without one, when the planning step plans again. Only that full plan decides the run.
export async function pollNightly(github, repository, watch, now = Date.now()) {
  const [owner, repo] = repository.split('/');
  let promotion;
  if (watch.promotion) ({data:promotion} = await github.rest.actions.getWorkflowRun({owner, repo, run_id:watch.promotion}));
  else {
    // Listed newest first, one page holds the awaited run: it started after the full plan listed every page, and 100
    // promotion runs do not start within the wait.
    const {data} = await github.request(promotionRuns, promotionsSince(owner, repo, watch.since));
    promotion = data.workflow_runs.map(run => promotionRun(run, repository)).find(entry => entry?.nightly === watch.nightly)?.run;
    if (!promotion && now >= watch.expires) return;
  }
  if (promotion?.status !== 'completed') return awaiting(watch, promotion);
}

// Production follows only a green first-attempt nightly run on dev in this repository, scheduled or dispatched there, at
// that run's commit. A run that called no suite, such as one that skipped or waited, proves nothing new: it is no fresh
// green, and the run that called the suites was the one promotion acted on.
export async function nightlyProof(github, repository, runId, root = '.') {
  const [owner, repo] = repository.split('/');
  const {data:run} = await github.rest.actions.getWorkflowRun({owner, repo, run_id:runId});
  if (run.id !== runId || !devNightly(run) || run.head_repository?.full_name !== repository ||
    !gatesPolicy.suiteCallers.some(file => run.path === `.github/workflows/${file}`)) {
    return {reason:`run ${runId} is not a nightly production run`};
  }
  if (run.run_attempt !== 1) return {reason:`nightly run ${runId} is a re-run`};
  if (run.status !== 'completed' || run.conclusion !== 'success') return {reason:`nightly run ${runId} is not green`};
  if (!calledSuite(await attemptJobs(github, {owner, repo, per_page:100}, runId, 1))) return {reason:`nightly run ${runId} called no suite`};
  return headPlatformProof(github, repository, run.head_sha, root);
}

// Contract migrations that may ship in the same production release as the expand they name, each with why. Listing one is
// the owner's word that the release production runs works on the contracted schema.
export const contractsWithExpand = [];

// The release production runs is the previous binary a contract must not break, so each migration the candidate adds that
// names `-- contract-of: <version>` needs that version in the tree production was published from.
export function unshippedContracts(root, released, candidate) {
  const git = args => execFileSync('git', args, {cwd:root, encoding:'utf8', maxBuffer:64 * 1024 * 1024});
  const migrations = revision => new Map(git(['ls-tree', '-r', '--name-only', '-z', revision]).split('\0')
    .filter(path => path.endsWith('.sql') && path.split('/').includes('migrations'))
    .map(path => [path, path.split('/').at(-1).split('_')[0]]));
  const shipped = migrations(released);
  // 17-digit versions pass Number's exact range; `0198` and `198` name one version.
  const versions = new Set([...shipped.values()].map(BigInt));
  return [...migrations(candidate)].filter(([path, version]) => !shipped.has(path) &&
    !contractsWithExpand.some(entry => entry.version === version)).flatMap(([path, version]) => {
    // Headers are the comment lines before the first statement, as the migration gate reads them.
    const lines = git(['show', `${candidate}:${path}`]).split('\n').map(line => line.trim());
    const end = lines.findIndex(line => line && !line.startsWith('--'));
    const expands = lines.slice(0, end < 0 ? lines.length : end).filter(line => line.startsWith('-- contract-of:'))
      .map(line => line.slice('-- contract-of:'.length).trim());
    if (!expands.length) return [];
    const [expand] = expands;
    if (expands.length > 1 || !/^\d+$/.test(expand)) return [`migration ${version} must declare one \`-- contract-of: <expand version>\`, digits only`];
    return versions.has(BigInt(expand)) ? []
      : [`migration ${version} is the contract of ${expand}, which production does not carry yet`];
  });
}

const executeTool = (bin, args, options = {}) => execFileSync(bin, args, {
  encoding:'utf8', maxBuffer:64 * 1024 * 1024, ...options,
});

// Resolve mutable tags once, then verify and pull only that digest.
export async function publishEnvironment({github, proof, environment, predicate, runUrl, directory,
  root = '.', candidateRoot = root, now = Date.now(), sleep}, tool = executeTool) {
  // A cosign sign or attest tried again adds a signature or attestation the checks below accept beside any earlier one.
  const execute = retryOutages(tool, sleep);
  validatePredicate(predicate, proof.sha, runUrl);
  assertPromotion(proof, root);
  const {channel} = readEnvironment(environment, root);
  assert.ok(channel, 'PROMOTE_ENVIRONMENT: select a configured channel');
  // Re-running a production promotion would let a person choose when production moves; the next commit a run proves
  // publishes instead.
  if (environment === 'production' && !runUrl.endsWith('/attempts/1')) {
    return {published:false, code:'PROMOTE_ATTEMPT', summary:'production not published: a re-run promotion attempt'};
  }
  if (environment === 'production') {
    const night = hostNight(now);
    const spent = nightSpent(await promotions(github, proof.repository, night - 24 * hour), night);
    if (spent) {
      return {published:false, code:'PROMOTE_ONCE_A_NIGHT',
        summary:`production not published: promotion run ${spent.last.run.id} published ${spent.last.sha} this host night, and production moves ${spent.rule}`};
    }
  }
  const {runs:suiteRuns, refusals, pending} = await collectSuiteRuns(github, environment, proof, {root:candidateRoot});
  const unfinished = pending.map(({workflow, id}) => `${workflow} (run ${id} unfinished)`);
  if (refusals.length || unfinished.length) {
    return {published:false, code:'PROMOTE_SUITES', summary:`${environment} not published: ${[...refusals, ...unfinished].join(', ')}`};
  }
  // What will be attested is checked before any registry read or write, so no artifact is signed for a predicate it would refuse.
  const attested = environmentPredicate(predicate, environment, suiteRuns);
  if (environment === 'production') attested.issued_at = Math.floor(now / 1000);
  validatePredicate(attested, proof.sha, runUrl, environment);
  // A platform run or a release-gate re-run at the commit since the nightly proof refuses it here too, before signing.
  const {reason} = environment === 'production' ? await headPlatformProof(github, proof.repository, proof.sha, root) : {};
  if (reason) return {published:false, code:'PROMOTE_NOT_GREEN', summary:`production not published: ${reason}`};
  const deploy = `ghcr.io/${proof.repository.toLowerCase()}/console-deploy`;
  const issuer = '--certificate-oidc-issuer=https://token.actions.githubusercontent.com';
  const identity = workflow => `--certificate-identity=https://github.com/${proof.repository}/.github/workflows/${workflow}.yml@refs/heads/dev`;
  const type = 'https://cosskorea.com/attestations/console-gates/v1';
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
  // A manual rollback tags the commit it left, so no later run publishes it again; a newer dev commit is tested
  // and published as usual. The tag is only read here.
  if (environment === 'production' && resolve(`${channel}-rolled-back-${proof.sha}`, true)) {
    return {published:false, code:'PROMOTE_ROLLED_BACK', summary:`production not published: ${proof.sha} was rolled back`};
  }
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
  // With nothing published there is no previous release to break.
  const early = environment === 'production' && currentRevision ? unshippedContracts(root, currentRevision, proof.sha) : [];
  if (early.length) return {published:false, code:'PROMOTE_CONTRACT', summary:`production not published: ${early.join(', ')}`};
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
    // Not signed yet, so a signature that is not found is the answer here.
    assert.throws(() => retryOutages(tool, sleep, ['cosign'], false)('cosign', ['verify', issuer, identity('promote'), artifact]), refusedUnsigned,
      'PROMOTE_ARTIFACT: unsigned negative control unexpectedly verified');
  }
  execute('cosign', ['sign', '--yes', artifact]);
  writeFileSync(join(directory, 'console-gates.json'), JSON.stringify(attested, null, 2) + '\n');
  execute('cosign', ['attest', '--yes', '--type', type, '--predicate', join(directory, 'console-gates.json'), artifact]);
  execute('cosign', ['verify', issuer, identity('promote'), artifact]);
  assert.throws(() => execute('cosign', ['verify', issuer, identity('platform'), artifact]), refusedSigner,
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
    validatePredicate(statement.predicate, proof.sha, statement.predicate?.runner?.url, environment);
    assert.ok(statement.predicate.runner.url.startsWith(`https://github.com/${proof.repository}/actions/runs/`),
      'PROMOTE_GATES: attestation must belong to this repository');
  }
  assert.ok(statements.some(s => isDeepStrictEqual(s.predicate, attested)),
    'PROMOTE_GATES: this run’s exact attestation must be visible before tagging');
  execute('flux', ['tag', 'artifact', `oci://${artifact}`, `--tag=${channel}`]);
  const summary = [`${environment}: ${artifact}`,
    'Verified promotion signature, gates attestation and identity negative controls.',
    ...suiteRuns.map(({workflow, id, run_attempt, html_url}) =>
      `- ${workflow}: [run ${id}, attempt ${run_attempt}](${html_url}/attempts/${run_attempt})`),
  ].join('\n');
  return {published:true, artifact, summary};
}
