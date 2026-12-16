<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->

Reason: Stryker 10.1.1 requires minimatch ~10.2.4. The scoped override patches its glob matcher while retaining Stryker and its existing mutation-testing configuration.

Provenance: [minimatch 11.0.10 registry metadata](https://registry.npmjs.org/minimatch/11.0.10) supplies the version, tarball and SHA-512 integrity recorded in package-lock.json; its one changed dependency, @isaacs/nonrecursive-glob-match 1.1.0, comes from the same publisher and license. Both releases were over two weeks old when taken. Its Node engine (20 or 22 and later) supports the repository's Node 26 runtime.

License: BlueOak-1.0.0, as recorded in npm metadata and the lockfile.

Security: [GHSA-g3hv-75wg-m249](https://github.com/advisories/GHSA-g3hv-75wg-m249) affects minimatch >=7.0.0 <11.0.1, [GHSA-cf2h-pxjq-68xw](https://github.com/advisories/GHSA-cf2h-pxjq-68xw) (quadratic compile time for long wildcard patterns) affects >=11.0.0 <=11.0.6, [GHSA-c859-jr93-m5j4](https://github.com/advisories/GHSA-c859-jr93-m5j4) (minimatch.escape output that does not match its literal input) affects >=7.4.0 <=11.0.7, and [GHSA-3924-r96c-gp9w](https://github.com/advisories/GHSA-3924-r96c-gp9w) affects >=11.0.6 <=11.0.9. This override is limited to the existing Stryker tooling dependency; it does not add an application dependency.

Removal condition: Remove once Stryker depends on minimatch >=11.0.10. Regenerate the lockfile and rerun the resolution test and a focused mutation run without the override.

Verification: scripts/dependency-overrides.test.ts checks the scoped manifest requirement, lock integrity, ledger and installed Stryker resolution. Run a focused Stryker mutation pass to verify its glob discovery and test execution with the patched matcher.
