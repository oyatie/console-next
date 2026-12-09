// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import yaml from 'js-yaml';

const root = resolve(process.env.PLATFORM_REPO_ROOT ?? '.');

const sampleDoc = (name, purl) => ({
  spdxVersion: 'SPDX-2.3',
  name,
  documentNamespace: `https://example.invalid/sbom/${name}`,
  SPDXID: 'SPDXRef-DOCUMENT',
  packages: [{
    SPDXID: 'SPDXRef-package',
    name,
    externalRefs: [{referenceCategory:'PACKAGE-MANAGER', referenceType:'purl', referenceLocator:purl}],
  }],
  files: [{SPDXID:'SPDXRef-file', fileName:`/${name}`}],
  relationships: [{spdxElementId:'SPDXRef-DOCUMENT', relatedSpdxElement:'SPDXRef-package', relationshipType:'DESCRIBES'}],
  documentDescribes: ['SPDXRef-package'],
});

test('both native SBOMs retain packages, files and relationships without ID collisions', async () => {
  const {combine} = await import(pathToFileURL(resolve(root, 'deploy/ci/sbom.mjs')));
  const doc = sampleDoc('console', 'pkg:deb/debian/libc6@2.41');
  const result = combine([doc, doc]);
  assert.equal(new Set(result.packages.map(p => p.SPDXID)).size, 2);
  assert.equal(new Set(result.files.map(p => p.SPDXID)).size, 2);
  assert.deepEqual(result.documentDescribes, result.packages.map(p => p.SPDXID));
  assert.deepEqual(result.relationships.map(r => r.relatedSpdxElement), result.documentDescribes);
  assert.equal(result.relationships[0].spdxElementId, 'SPDXRef-DOCUMENT');
  assert.equal(doc.packages[0].SPDXID, 'SPDXRef-package');
});

test('combine merges multiple SPDX documents via CLI without collisions', async () => {
  const {combine} = await import(pathToFileURL(resolve(root, 'deploy/ci/sbom.mjs')));
  assert.throws(() => combine([sampleDoc('only-one', 'pkg:deb/debian/libc6@2.41')]), /at least two/);
  const dir = mkdtempSync(join(tmpdir(), 'sbom-merge-'));
  try {
    const inputs = [
      ['amd64.json', sampleDoc('console-amd64', 'pkg:deb/debian/base-files@13')],
      ['arm64.json', sampleDoc('console-arm64', 'pkg:deb/debian/base-files@13')],
    ];
    for (const [file, doc] of inputs) writeFileSync(join(dir, file), JSON.stringify(doc));
    const output = join(dir, 'merged.json');
    const result = spawnSync(process.execPath, [
      join(root, 'deploy/ci/sbom.mjs'),
      ...inputs.map(([file]) => join(dir, file)),
      output,
    ], {encoding:'utf8'});
    assert.equal(result.status, 0, result.stderr);
    const merged = JSON.parse(readFileSync(output, 'utf8'));
    assert.equal(merged.packages.length, 2);
    assert.equal(new Set(merged.packages.map(p => p.SPDXID)).size, 2);
    assert.deepEqual(
      merged.packages.map(p => p.externalRefs[0].referenceLocator),
      ['pkg:deb/debian/base-files@13', 'pkg:deb/debian/base-files@13'],
    );
  } finally {
    rmSync(dir, {recursive:true, force:true});
  }
});

test('platform workflow separates signed runtime image SBOM from workspace source lockfiles across publish and scan', () => {
  const workflow = yaml.load(readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8'));
  const publishSteps = workflow.jobs.publish.steps;
  const publishImage = publishSteps.find(step => step.id === 'image').run;

  // Signed runtime image SBOM contains ONLY the two shipped native container images.
  assert.match(publishImage, /node deploy\/ci\/sbom\.mjs \.tmp\/sbom-amd64\.json \.tmp\/sbom-arm64\.json \.tmp\/sbom\.json/);
  assert.doesNotMatch(publishImage, /sbom\.mjs[^\n]*(?:sbom-rust|sbom-npm)[^\n]*\.tmp\/sbom\.json/);

  // Workspace lockfiles are cataloged separately into .tmp/source-sbom.json and uploaded as a separate artifact.
  assert.match(publishImage, /syft "file:backend\/Cargo\.lock" -o spdx-json=\.tmp\/sbom-rust\.json/);
  assert.match(publishImage, /syft "file:package-lock\.json" -o spdx-json=\.tmp\/sbom-npm\.json/);
  assert.match(publishImage, /node deploy\/ci\/sbom\.mjs \.tmp\/sbom-rust\.json \.tmp\/sbom-npm\.json \.tmp\/source-sbom\.json/);

  const attestStep = publishSteps.find(step => step.uses?.startsWith('actions/attest-sbom@'));
  assert.equal(attestStep.with['sbom-path'], '.tmp/sbom.json');
  const uploadSourceSbom = publishSteps.find(step => step.uses?.startsWith('actions/upload-artifact@') && step.with?.name === 'source-sbom');
  assert.ok(uploadSourceSbom, 'publish job must upload .tmp/source-sbom.json as a separate source-sbom artifact');
  assert.equal(uploadSourceSbom.with.path, '.tmp/source-sbom.json');
  const artifactStep = publishSteps.find(step => step.id === 'artifact').run;
  assert.match(artifactStep, /cp \.tmp\/sbom\.json \.tmp\/bundle\/image-sbom\.json/);
  assert.doesNotMatch(artifactStep, /source-sbom\.json/);

  const scan = workflow.jobs.scan;
  assert.ok(scan, 'platform.yml must define the image vulnerability scan job');
  assert.deepEqual(scan.needs, ['build', 'publish']);
  assert.match(scan.if, /github\.event_name == 'merge_group' && needs\.build\.result == 'success'/);
  assert.match(scan.if, /github\.event_name == 'push' && github\.ref == 'refs\/heads\/dev' && needs\.publish\.result == 'success'/);
  assert.deepEqual(scan.permissions, {contents:'read', packages:'read'});

  const runtimeScanStep = scan.steps.find(step => step.run?.includes('grype "sbom:.tmp/sbom/candidate-image.json"'));
  assert.ok(runtimeScanStep, 'scan job must scan the candidate runtime image SBOM on merge_group');
  assert.equal(runtimeScanStep.if, "github.event_name == 'merge_group'");
  assert.doesNotMatch(runtimeScanStep.run, /Cargo\.lock|package-lock\.json/);

  const sourceScanStep = scan.steps.find(step => step.run?.includes('grype "sbom:.tmp/sbom/source.json"'));
  assert.ok(sourceScanStep, 'scan job must scan workspace source lockfiles separately on merge_group');
  assert.equal(sourceScanStep.if, "github.event_name == 'merge_group'");
  assert.doesNotMatch(sourceScanStep.run, /docker-archive:|candidate-image\.json/);

  const dir = mkdtempSync(join(tmpdir(), 'candidate-scan-'));
  try {
    mkdirSync(join(dir, 'deploy/ci'), {recursive:true});
    writeFileSync(join(dir, 'deploy/ci/sbom.mjs'), readFileSync(join(root, 'deploy/ci/sbom.mjs'), 'utf8'));
    writeFileSync(join(dir, 'syft'), `#!/usr/bin/env node
const fs = require('node:fs');
const [target, , outFlag] = process.argv.slice(2);
const outPath = outFlag.slice('spdx-json='.length);
const purl = target.includes('Cargo.lock') ? 'pkg:cargo/tokio@1.0.0' : target.includes('package-lock.json') ? 'pkg:npm/react@19.0.0' : 'pkg:deb/debian/libc6@2.41';
fs.writeFileSync(outPath, JSON.stringify({
  spdxVersion: 'SPDX-2.3', name: target, documentNamespace: 'https://example.invalid/' + encodeURIComponent(target),
  SPDXID: 'SPDXRef-DOCUMENT',
  packages: [{SPDXID: 'SPDXRef-pkg', name: target, externalRefs: [{referenceCategory:'PACKAGE-MANAGER', referenceType:'purl', referenceLocator:purl}]}],
  files: [], relationships: [{spdxElementId:'SPDXRef-DOCUMENT', relatedSpdxElement:'SPDXRef-pkg', relationshipType:'DESCRIBES'}],
  documentDescribes: ['SPDXRef-pkg'],
}));
`, {mode:0o755});
    writeFileSync(join(dir, 'grype'), `#!/usr/bin/env node
const fs = require('node:fs');
const args = process.argv.slice(2);
const sbom = JSON.parse(fs.readFileSync(args[0].slice('sbom:'.length), 'utf8'));
fs.writeFileSync(process.env.SCAN_RECORD, JSON.stringify({args, count:sbom.packages.length, purls:sbom.packages.map(p => p.externalRefs[0].referenceLocator)}));
process.exit(Number(process.env.GRYPE_EXIT ?? 0));
`, {mode:0o755});

    const record = join(dir, 'record.json');
    const runtimeOk = spawnSync('bash', ['-euo', 'pipefail', '-c', runtimeScanStep.run], {
      cwd: dir, encoding: 'utf8',
      env: {...process.env, PATH:`${dir}:${process.env.PATH}`, SCAN_RECORD:record},
    });
    assert.equal(runtimeOk.status, 0, runtimeOk.stderr);
    const runtimeObserved = JSON.parse(readFileSync(record, 'utf8'));
    assert.deepEqual(runtimeObserved.args, ['sbom:.tmp/sbom/candidate-image.json', '--only-fixed', '--fail-on', 'high']);
    assert.equal(runtimeObserved.count, 2);
    assert.deepEqual(runtimeObserved.purls, ['pkg:deb/debian/libc6@2.41', 'pkg:deb/debian/libc6@2.41']);

    const runtimeFail = spawnSync('bash', ['-euo', 'pipefail', '-c', runtimeScanStep.run], {
      cwd: dir, encoding: 'utf8',
      env: {...process.env, PATH:`${dir}:${process.env.PATH}`, SCAN_RECORD:record, GRYPE_EXIT:'3'},
    });
    assert.equal(runtimeFail.status, 3);

    const sourceOk = spawnSync('bash', ['-euo', 'pipefail', '-c', sourceScanStep.run], {
      cwd: dir, encoding: 'utf8',
      env: {...process.env, PATH:`${dir}:${process.env.PATH}`, SCAN_RECORD:record},
    });
    assert.equal(sourceOk.status, 0, sourceOk.stderr);
    const sourceObserved = JSON.parse(readFileSync(record, 'utf8'));
    assert.deepEqual(sourceObserved.args, ['sbom:.tmp/sbom/source.json', '--only-fixed', '--fail-on', 'high']);
    assert.equal(sourceObserved.count, 2);
    assert.deepEqual(sourceObserved.purls, ['pkg:cargo/tokio@1.0.0', 'pkg:npm/react@19.0.0']);

    const sourceFail = spawnSync('bash', ['-euo', 'pipefail', '-c', sourceScanStep.run], {
      cwd: dir, encoding: 'utf8',
      env: {...process.env, PATH:`${dir}:${process.env.PATH}`, SCAN_RECORD:record, GRYPE_EXIT:'4'},
    });
    assert.equal(sourceFail.status, 4);
  } finally {
    rmSync(dir, {recursive:true, force:true});
  }
});
