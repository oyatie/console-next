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

test('combine merges OS, Rust Cargo.lock, and npm package-lock.json SPDX documents via CLI without collisions', async () => {
  const {combine} = await import(pathToFileURL(resolve(root, 'deploy/ci/sbom.mjs')));
  assert.throws(() => combine([sampleDoc('only-one', 'pkg:deb/debian/libc6@2.41')]), /at least two/);
  const dir = mkdtempSync(join(tmpdir(), 'sbom-merge-'));
  try {
    const inputs = [
      ['amd64.json', sampleDoc('console-amd64', 'pkg:deb/debian/base-files@13')],
      ['arm64.json', sampleDoc('console-arm64', 'pkg:deb/debian/base-files@13')],
      ['rust.json', sampleDoc('cargo-lock', 'pkg:cargo/axum@0.8.8')],
      ['npm.json', sampleDoc('package-lock', 'pkg:npm/react@19.2.0')],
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
    assert.equal(merged.packages.length, 4);
    assert.equal(new Set(merged.packages.map(p => p.SPDXID)).size, 4);
    assert.deepEqual(
      merged.packages.map(p => p.externalRefs[0].referenceLocator),
      ['pkg:deb/debian/base-files@13', 'pkg:deb/debian/base-files@13', 'pkg:cargo/axum@0.8.8', 'pkg:npm/react@19.2.0'],
    );
  } finally {
    rmSync(dir, {recursive:true, force:true});
  }
});

test('platform workflow catalogs Rust and npm lockfiles in publish SBOM and scans candidate images on merge_group', () => {
  const workflow = yaml.load(readFileSync(join(root, '.github/workflows/platform.yml'), 'utf8'));
  const publishImage = workflow.jobs.publish.steps.find(step => step.id === 'image').run;
  assert.match(publishImage, /syft "file:backend\/Cargo\.lock" -o spdx-json=\.tmp\/sbom-rust\.json/);
  assert.match(publishImage, /syft "file:package-lock\.json" -o spdx-json=\.tmp\/sbom-npm\.json/);
  assert.match(publishImage, /node deploy\/ci\/sbom\.mjs \.tmp\/sbom-amd64\.json \.tmp\/sbom-arm64\.json \.tmp\/sbom-rust\.json \.tmp\/sbom-npm\.json \.tmp\/sbom\.json/);

  const scan = workflow.jobs.scan;
  assert.ok(scan, 'platform.yml must define the image vulnerability scan job');
  assert.deepEqual(scan.needs, ['build', 'publish']);
  assert.match(scan.if, /github\.event_name == 'merge_group' && needs\.build\.result == 'success'/);
  assert.match(scan.if, /github\.event_name == 'push' && github\.ref == 'refs\/heads\/dev' && needs\.publish\.result == 'success'/);
  assert.deepEqual(scan.permissions, {contents:'read', packages:'read'});
  const scanStep = scan.steps.find(step => step.run?.includes('grype "sbom:.tmp/sbom/candidate.json"'));
  assert.ok(scanStep, 'scan job must scan the merged candidate SBOM with grype on merge_group');
  assert.equal(scanStep.if, "github.event_name == 'merge_group'");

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
    const ok = spawnSync('bash', ['-euo', 'pipefail', '-c', scanStep.run], {
      cwd: dir, encoding: 'utf8',
      env: {...process.env, PATH:`${dir}:${process.env.PATH}`, SCAN_RECORD:record},
    });
    assert.equal(ok.status, 0, ok.stderr);
    const observed = JSON.parse(readFileSync(record, 'utf8'));
    assert.deepEqual(observed.args, ['sbom:.tmp/sbom/candidate.json', '--only-fixed', '--fail-on', 'high']);
    assert.equal(observed.count, 4);
    assert.ok(observed.purls.includes('pkg:cargo/tokio@1.0.0'));
    assert.ok(observed.purls.includes('pkg:npm/react@19.0.0'));

    const failing = spawnSync('bash', ['-euo', 'pipefail', '-c', scanStep.run], {
      cwd: dir, encoding: 'utf8',
      env: {...process.env, PATH:`${dir}:${process.env.PATH}`, SCAN_RECORD:record, GRYPE_EXIT:'3'},
    });
    assert.equal(failing.status, 3);
  } finally {
    rmSync(dir, {recursive:true, force:true});
  }
});
