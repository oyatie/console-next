<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->

Reason: Stryker 10.2.0 requests minimatch ~10.2.4. Keep the override scoped to the mutation runner. Other minimatch versions resolve independently.

Provenance: The [minimatch 11.0.31 registry entry](https://registry.npmjs.org/minimatch/11.0.31) supplies the tarball and SHA-512 integrity in the lockfile. Its Node engine supports Node 26. Only two other development pins changed, [@isaacs/nonrecursive-glob-match 1.1.14](https://registry.npmjs.org/@isaacs%2Fnonrecursive-glob-match/1.1.14) and [brace-expansion 5.1.6](https://registry.npmjs.org/brace-expansion/5.1.6).

License: minimatch and @isaacs/nonrecursive-glob-match use BlueOak-1.0.0. brace-expansion uses MIT.

Security: [GHSA-p9q2-3w37-w9wr](https://github.com/isaacs/minimatch/security/advisories/GHSA-p9q2-3w37-w9wr) affects the previous 11.0.10 pin. Its first fix in 11.0.25 still has a separate compile-time issue, [GHSA-j45f-28x4-x885](https://github.com/isaacs/minimatch/security/advisories/GHSA-j45f-28x4-x885), fixed in 11.0.31. This release also includes the earlier cache fixes for [GHSA-x3pc-7mcg-p4r2](https://github.com/isaacs/minimatch/security/advisories/GHSA-x3pc-7mcg-p4r2) and [GHSA-69rp-mmxg-f33g](https://github.com/isaacs/minimatch/security/advisories/GHSA-69rp-mmxg-f33g).

Removal condition: Remove the override when Stryker resolves a patched minimatch >=11.0.31 on its own. Regenerate the lockfile and repeat the checks below.

Verification: After a clean install, run both npm audits, verify registry signatures and run `scripts/dependency-overrides.test.ts` to check Stryker's installed version against the lockfile and ledger. Run a focused Stryker pass on a domain file to exercise glob discovery and mutation testing.
