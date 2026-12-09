<!-- SPDX-License-Identifier: LicenseRef-Proprietary -->
# Post-Quantum Cryptography Readiness and Transition Plan

This document inventories the cryptographic primitives currently shipped in the platform and defines the phased migration plan and concrete activation triggers for post-quantum (PQ) cryptography.

## Threat Model and Prioritization

The primary near-term quantum risk is **Harvest-Now, Decrypt-Later (HNDL)** against traffic and long-retention encrypted records (resident registration numbers, mailbox credentials, recovery contacts, and statutory backups retained for multi-year legal windows). Symmetric 256-bit primitives (AES-256-GCM, SHA-256, HKDF-SHA256, HMAC-SHA256) retain at least a 128-bit post-quantum security margin under Grover's algorithm, whereas classical asymmetric key exchange and signatures (X25519, ECDH/ECDSA P-256, Ed25519) are broken by a cryptographically relevant quantum computer (CRQC) running Shor's algorithm.

Accordingly, migration prioritizes:
1. Transport key exchange first (immediate HNDL exposure at edge and egress).
2. Envelope key encapsulation for long-lived tenant data at rest (`AlgId 0x0101`).
3. Long-lived tamper-evident audit signatures and short-lived authentication tokens.
4. External KMS/HSM custody and database/object-storage backup cutover.

## Current Cryptographic Inventory

| Surface | Codebase Location | Current Primitives | Quantum Posture | Agility / Rotation Mechanism |
| --- | --- | --- | --- | --- |
| Application envelope AEAD & KEK wrap | `backend/crates/platform/crypto/src/esdk_v2.rs`, `header.rs`, `suite.rs`, `kwp.rs` | `"CEV2"` binary wire header; `AlgId = 3` (`AwsEsdkV2Aes256GcmHkdfSha256CommitKeyWrap`): HKDF-SHA256 per-message 256-bit key, 256-bit key-commitment tag (constant-time verified before open), AES-256-GCM, HKDF-SHA256 AES-256-KWP, outer AAD binding via `aws-lc-rs 1.18.1`. Legacy read-only suites: `AlgId = 1` (XChaCha20-Poly1305) and `AlgId = 2` (AES-256-GCM + raw KWP). | Symmetric 256-bit AEAD & KWP are quantum-resistant (128-bit Grover margin); external KMS transport/wrap depends on Phase 1/2/4. | Decoupled `AlgId` (`u16`) + `KekId` (`1..=128` ASCII) in `"CEV2"` header; `AlgId::ReservedMlKem768Aes256Gcm = 0x0101` (`reserved-mlkem768-aes256-gcm`) is reserved and fails closed (`CryptoError::UnsupportedAlgorithm`). |
| Per-tenant DEK hierarchy & crypto-shredding | `backend/crates/platform/crypto/src/tenant_kek.rs`, `tenant_cache.rs` | Per-tenant `tdek:<org>:<scope>:v<ver>` (`rrn`, `mail`) stored in `tenant_encryption_keys` (`ACTIVE`, `RETIRED`, `SHREDDED`); `TenantDekMode` (`active` / `dual_read`). | Symmetric KEK/DEK wrapping; shredding tombstones remain authoritative across restores. | Versioned `key_version` + `TenantDekMode::DualRead` enables zero-downtime N-1 rolling upgrades and re-wrapping without plaintext exposure to operators. |
| Blind indexes | `backend/crates/platform/crypto/src/blind_index.rs` | Versioned HMAC-SHA256 (`BlindIndexKeyring`). | 128-bit post-quantum security floor; upgrade path to HMAC-SHA384/512 if policy mandates 192-bit+. | Versioned key IDs support dual-index backfill and rotation. |
| Remote KMS / HSM ports | `backend/crates/platform/crypto/src/kms.rs`, `providers.rs` | `KmsProvider` and `AsyncKmsProvider` ports; fail-closed HTTPS-only (`rustls`, TLS 1.2+) configs for `OciVaultKmsProvider`, `AwsKmsProvider`, and `HsmKmsProvider`. | Transport depends on TLS key exchange; backend wrapping depends on provider HSM algorithms. | Uniform async trait decouples envelope callers from KMS wire protocol and algorithm suite. |
| Audit chain sealing | `backend/crates/platform/audit-chain/src/lib.rs`, `external.rs` | Domain-separated SHA-256 hash chain (`console.audit-chain.row.v1`, `batch.v1`, `seal.v1`) over `audit_events` into `audit_chain_seals`; Ed25519 signatures via `SealSigner` / `ExternalSealSigner` (locally pinned trust anchors; `InMemoryEd25519Signer` dev/test only). | SHA-256 chain resists HNDL; Ed25519 signatures are vulnerable to forgery once a CRQC exists. | `audit_chain_seals.key_ref` stores the signing key identifier per seal, enabling multi-algorithm trust anchors and dual-signature verification. |
| Access tokens (JWT/JWS) | `backend/crates/platform/auth/src/jwt.rs`, `jwt_keys.rs` | ES256 (ECDSA P-256 + SHA-256) via `jsonwebtoken 12.0.0` (`aws_lc_rs` backend); RFC 7638 JWK SHA-256 thumbprint `kid` selection. | Short-lived bearer tokens (limited HNDL impact), vulnerable to online forgery under CRQC. | Multi-key `KeySet` selected by JWS `kid` header supports staged algorithm/key rollover. |
| Passkeys / WebAuthn | `backend/crates/platform/auth/src/webauthn.rs` | FIDO2/WebAuthn (`webauthn-rs`, ES256 / EdDSA client authenticators). | Online authentication only; PQ transition governed by FIDO Alliance / browser / OS authenticator support. | WebAuthn COSE algorithm negotiation allows adding PQ COSE algorithms alongside existing credentials. |
| Edge, ingress & egress TLS | Cloudflare edge/tunnel, ingress, `rustls 0.23` + `tokio-rustls 0.26.4` + `aws-lc-rs 1.18.1` | TLS 1.3 / TLS 1.2+ for external web/API traffic, outbound KMS/S3/NTS/Juso HTTPS, and SMTP/IMAP TLS. | Classical ECDHE (X25519/P-256) is exposed to HNDL today. | `rustls 0.23` on `aws-lc-rs` already includes FIPS 203 `X25519MLKEM768` hybrid key exchange support. |
| Cluster & backup mTLS + supply-chain signing | `deploy/base/`, `deploy/policies/`, `.github/workflows/platform.yml` | CNPG Barman Cloud mTLS (`cert-manager` X.509), SeaweedFS/S3 WAL & base backups, Sigstore/Cosign keyless OIDC image and deploy-bundle signing. | Classical TLS/X.509 and Sigstore Fulcio ECDSA signatures; backups carry long retention windows. | Declarative `cert-manager` issuers, `ClusterImagePolicy` trust roots, and S3 bucket/KMS configuration allow phased cutover. |

## Phased Post-Quantum Transition Plan

### Phase 1: Hybrid TLS (`X25519MLKEM768`) at Ingress, Edge, and Egress

**Objective:** Eliminate Harvest-Now, Decrypt-Later exposure on all external and internal network paths.

- **Edge and Ingress:** Enable NIST FIPS 203 hybrid key exchange (`X25519MLKEM768`) at Cloudflare edge termination, Cloudflare Tunnel hops, and host ingress proxies, enforcing TLS 1.3 preference while retaining X25519 fallback only for verified legacy clients.
- **Egress Rust Clients:** Configure the shared `rustls 0.23` + `aws-lc-rs` crypto provider (`reqwest` KMS/S3/external API clients and `tokio-rustls` SMTP/IMAP adapters) to advertise `X25519MLKEM768` first in supported key-exchange groups and verify no MTU/middlebox handshake regressions.
- **Database and Backup Transport:** Enable TLS 1.3 with hybrid key exchange on PostgreSQL client/replication connections and CNPG Barman Cloud plugin mTLS links as upstream PostgreSQL/OpenSSL/Go runtimes support it.
- **Verification:** Add automated handshake telemetry and synthetic probes confirming `X25519MLKEM768` negotiation on edge and staging ingress endpoints without latency regression.

### Phase 2: Activate `AlgId 0x0101` (`ReservedMlKem768Aes256Gcm`) Hybrid KEK Wrapping

**Objective:** Protect encrypted tenant DEKs and envelope keys at rest with ML-KEM-768 hybrid key encapsulation while preserving AWS-ESDK-v2 key commitment and cryptographic shredding.

- **Construction:** Activate `AlgId::ReservedMlKem768Aes256Gcm = 0x0101` (`backend/crates/platform/crypto/src/suite.rs`) using:
  - Hybrid DEK encapsulation combining NIST FIPS 203 ML-KEM-768 shared secret and classical AES-256-KWP/X25519 key agreement into HKDF-SHA384 (guaranteeing security if either primitive holds).
  - Per-message 256-bit encryption key and 256-bit key-commitment tag derived via HKDF-SHA384, verified in constant time prior to AES-256-GCM decryption, with full outer AAD binding (`alg_id`, `kek_id`, `wrapped_dek`, `msg_id`, `commitment_tag`, and `EnvelopeContext`).
  - Existing `"CEV2"` self-describing binary header (`header.rs`), whose 16-bit `dek_len` field already accommodates ML-KEM-768 ciphertext (~1,088 bytes) plus hybrid wrap metadata (~1,128–1,200+ bytes). PostgreSQL storage constraints do **not** yet allow PQ-sized wrapped keys: `tenant_encryption_keys.wrapped_dek` is currently capped at `BETWEEN 40 AND 256` bytes (`backend/crates/platform/db/migrations/20261120213000000_tenant_encryption_keys_and_s3_outbox.sql`), and row-envelope CHECK constraints on `employee_rrn`, `data_import_row_identities`, `email_accounts` (`20261120143000000_credential_envelope_v3_shape_fix.sql`, `0296_import_any_sheet_and_identity.sql`), and `recovery_contacts` (`20261126170000000_ops_holders_recovery_expand.sql`) restrict `dek_wrapped` length and `alg_id` / `key_version`. All of those constraints must be expanded in a readers-first migration before enabling the Phase 2 writer.
- **Dual-Read and Re-Wrap Migration:**
  1. **Readers-First Schema Expansion & `alg_id` Dispatch (N-1 Safety):** Ship an `-- migration-class: expand` migration that widens `tenant_encryption_keys.wrapped_dek` (e.g., `BETWEEN 40 AND 4096` bytes, preserving `CHECK ((state = 'SHREDDED') = (wrapped_dek IS NULL))` and 32-byte `key_fingerprint`) and widens row-envelope CHECK constraints (`NOT VALID` followed by `VALIDATE CONSTRAINT`) on `employee_rrn`, `data_import_row_identities`, `email_accounts`, and `recovery_contacts` to accept `AlgId 0x0101` and PQ-sized wrapped DEKs. Update `PgTenantKeyStore` (`backend/crates/platform/db/src/tenant_keys_sql.rs`, `tenant_keys.rs`) to read and dispatch on `tenant_encryption_keys.alg_id`, and ship `open_v4` (`AlgId 0x0101`) decrypt support while continuing to seal under `AlgId = 3` (`CONSOLE_TENANT_DEK_MODE=dual_read` / feature-gated writer). Verify rollback safety across rolling deployments.
  2. **Enable Hybrid Sealing:** Switch new tenant DEKs (`tenant_encryption_keys`) and newly written envelopes to `AlgId 0x0101` under a fresh `KekId`.
  3. **Offline Background Re-Wrap:** Run an idempotent re-wrap worker (extending the existing credential reseal and tenant DEK rotation CLI) to re-wrap active `AlgId = 3` tenant DEKs under `AlgId 0x0101` without altering `SHREDDED` tombstones or breaking PITR erasure receipts.
  4. **Retire Legacy Read Suites (`AlgId = 1` and `AlgId = 2`) Only After Backup Retention / Recovery Clearance:** Reaching zero live rows in `console-app crypto-census` proves only that active tables hold no legacy ciphertexts; retained CNPG Barman Cloud base backups, WAL archives, and object-storage snapshots inside operational or statutory retention windows may still contain `AlgId = 1` or `AlgId = 2` rows. Remove legacy decryption paths from production binaries **only** when all three conditions hold:
     - `console-app crypto-census` confirms `v1 == 0` and `v2 == 0` across all encrypted tables and all N-1 binaries capable of writing suites 1 or 2 are retired;
     - either every retained backup and PITR target containing `AlgId = 1` or `AlgId = 2` ciphertexts has aged past its DR/statutory retention window and been pruned, **or** a signed, offline-audited recovery image pinned at the last dual-read release is archived in the DR runbook and proven via `deploy/ci/restore.mjs` for pre-cutover snapshots of unshredded tenants; and
     - recovery under either path continues to enforce independent erasure-witness parity (`erasure_ledger` + `tenant_erase_requests.erasure_witness_hash`) and fails closed on `SHREDDED` tombstones in `tenant_encryption_keys` so historical recovery can never revive cryptographically erased tenant keys.

### Phase 3: Hybrid / PQ Digital Signatures (ML-DSA / SLH-DSA) for Audit Chains and Tokens

**Objective:** Protect long-lived audit integrity proofs and authentication assertions against post-quantum signature forgery.

- **Audit Chain (`console-platform-audit-chain`):**
  - Extend `SealSigner` and `ExternalSealSigner` (`backend/crates/platform/audit-chain/src/lib.rs`, `external.rs`) to support hybrid **Ed25519 + ML-DSA-65** (NIST FIPS 204) composite signatures—or stateless hash-based **SLH-DSA** (NIST FIPS 205) for long-term archival anchors—identified by versioned `key_ref` prefixes (e.g., `ext:hybrid-ed25519-mldsa65:<id>`).
  - Preserve custody-independent verification against locally pinned trust anchors so historical Ed25519 seals and new hybrid seals verify seamlessly in a single chain traversal.
  - Anchor periodic audit chain head digests into an out-of-band witness signed with hybrid PQ keys to close the tail-rollback residual.
- **Access Tokens (`console-platform-auth`):**
  - Introduce ML-DSA (FIPS 204) JWS verification alongside ES256 in `JwtVerifier` (`jwt_keys.rs`) using `kid` thumbprint dispatch and explicit `alg` allowlisting once IETF JOSE PQ algorithm identifiers and `jsonwebtoken` + `aws-lc-rs` reach GA.
  - Roll out dual-verify -> sign-PQ -> retire-ES256 across token lifetimes without invalidating active sessions.
- **WebAuthn and Supply-Chain Artifacts:**
  - Enable PQ COSE algorithms in `webauthn-rs` registration preferences once browser and OS platform authenticators ship interoperable FIDO2 PQ credentials.
  - Adopt Sigstore/Cosign PQ signing profiles and update `ClusterImagePolicy` trust roots when Fulcio/Rekor publish stable PQ transparency support.

### Phase 4: KMS, HSM, and Backup Encryption Cutover

**Objective:** Complete end-to-end PQ key custody across cloud vaults, hardware security modules, and disaster-recovery storage.

- **Remote KMS/HSM Activation:** Wire `OciVaultKmsProvider`, `AwsKmsProvider`, and `HsmKmsProvider` (`backend/crates/platform/crypto/src/providers.rs`) to vendor-managed PQ/hybrid wrapping APIs over Phase 1 hybrid TLS, replacing static environment-injected master keyrings in production.
- **Backup and Object-Storage Cutover:** Rotate CNPG Barman Cloud backup encryption keys and SeaweedFS/S3 server-side or client-side object-store KEKs to PQ-safe wrapping, and re-run the full PostgreSQL PITR + object-storage SHA-256 read-back restore drill (`deploy/ci/restore.mjs`) to verify recovery integrity end to end.
- **Certificate Authorities:** Rotate `cert-manager` internal issuers and ingress leaf/intermediate certificates to hybrid or ML-DSA X.509 profiles once Kubernetes, Go TLS, and `cert-manager` support them stably.

## Concrete Activation Triggers

Each phase transitions from planned to active execution only when **all** triggers for that phase are met:

| Phase | Mandatory Activation Triggers | Exit / Verification Gate |
| --- | --- | --- |
| **Phase 1: Hybrid TLS (`X25519MLKEM768`)** | 1. Edge/ingress proxy (Cloudflare + host ingress) and `rustls`/`aws-lc-rs` release support NIST FIPS 203 `X25519MLKEM768` by default.<br>2. Staging synthetic probe confirms zero handshake failures across target desktop/mobile browsers and outbound HTTPS/SMTP/IMAP peers. | Production ingress and egress probes verify `X25519MLKEM768` negotiation; p95 handshake latency increase remains within budget. |
| **Phase 2: `AlgId 0x0101` Hybrid KEK Wrap** | 1. `aws-lc-rs` exposes stable FIPS 203 ML-KEM-768 APIs in an owner-approved release (`docs/quality/dependency-register.json`).<br>2. Readers-first expand migration widens `tenant_encryption_keys.wrapped_dek` (beyond 256 bytes to hold >=1,088-byte ML-KEM-768 ciphertext + metadata) and row-envelope CHECK constraints on `employee_rrn`, `data_import_row_identities`, `email_accounts`, and `recovery_contacts`, with `PgTenantKeyStore` dispatching on `alg_id`.<br>3. Live PostgreSQL integration test proves `tenant_encryption_keys` write, read, unwrap, re-wrap, and crypto-shred round-trips with full-size ML-KEM-768 hybrid `wrapped_dek` payloads (~1,128+ bytes), alongside N-1 dual-read/rollback and PITR shredding tests (`tenant_crypto_shred_pitr`).<br>4. Envelope size, `TenantDekCache` memory, and p95 wrap/unwrap latency benchmarks pass against 2,000-employee fixtures. | 100% of newly sealed rows use `AlgId 0x0101`; background re-wrap reaches zero active `AlgId = 3` tenant DEKs; `SHREDDED` tombstones remain unreadable; `AlgId = 1`/`2` reader removal is additionally gated on backup/PITR retention expiry or a verified archived dual-read recovery path that preserves independent erasure-witness checks. |
| **Phase 3: ML-DSA / SLH-DSA Signatures** | 1. External key-custody signer (`ExternalSealSigner` transport) supports FIPS 204 ML-DSA-65 (or FIPS 205 SLH-DSA) signing.<br>2. IETF JOSE PQ `alg` identifiers and `jsonwebtoken` support are finalized (for JWT cutover).<br>3. Korean regulatory guidance (KISA / Personal Information Protection Commission) or enterprise customer compliance timeline specifies PQ signature adoption. | `verify_org_chain` validates mixed Ed25519 + hybrid PQ chains with locally pinned trust anchors; JWT key-rotation tests pass with zero session drops. |
| **Phase 4: KMS & Backup Cutover** | 1. Target production KMS/HSM (OCI Vault / AWS KMS / KMIP HSM) reaches GA for PQ hybrid TLS and PQ/hybrid key wrapping.<br>2. CNPG Barman Cloud + object-storage client support PQ-wrapped KEKs and hybrid mTLS.<br>3. Phase 1–3 exit gates are green in production. | Full disaster-recovery drill (`deploy/ci/restore.mjs`) proves PostgreSQL PITR, erasure-witness parity, and object-storage `GetObject` SHA-256 read-back under PQ-protected keys. |

## Governance and Review Cadence

- **Dependency Discipline:** No new cryptographic crate may bypass `docs/quality/dependency-register.json`; all new PQ primitives must originate from the owner-approved `aws-lc-rs` / `rustls` stack unless explicitly ruled otherwise.
- **No Premature Activation:** `AlgId::ReservedMlKem768Aes256Gcm = 0x0101` must remain fail-closed until Phase 2 activation triggers are signed off and tested.
- **Semi-Annual Review:** Re-evaluate activation triggers every six months against NIST SP 800-227 / CNSA 2.0 milestones, KISA post-quantum transition schedules, and upstream `aws-lc-rs`, `rustls`, OCI Vault, and Sigstore releases.
