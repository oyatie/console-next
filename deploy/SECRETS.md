# Deployment secrets

Keep secret values outside this repository. Production provisioning and custody are
maintained in the private console-infra repository; its runbook is authoritative.

API and worker processes with `DATABASE_URL` also require
`PLATFORM_FORCE_COMMAND_DATABASE_URL`, using the dedicated
`console_platform_force_cmd` login and a distinct password. Workers use it to run
approved tenant erasures after the cooling period; a missing value fails startup.

Set `CONSOLE_COLDSTART_OTP` to a fresh one-time secret, or leave it unset to disable
cold-start sign-in. Never use the published development value in a deployment.
Set `CONSOLE_OTP_HMAC_KEY` to a 32-byte key (base64 or 64-char hex) for keyed
HMAC-SHA256 hashing of bootstrap OTPs (required for `api` in non-development
builds); `CONSOLE_OTP_HMAC_KEY_PREV` is optionally accepted during key rotation.
The API also derives the refresh-token successor key from the active key: a
lost-response refresh replayed across a key change counts as reuse and signs that
session out, which only affects the 10 seconds around the change.
Keep `CONSOLE_COOKIE_SECURE` enabled for HTTPS deployments.

Set the API secret `CONSOLE_RECOVERY_CONTACT_KEYRING` to an independent JSON keyring
for encrypting recovery addresses. Retain its previous keys during rotation so
registered contacts remain usable across restarts and deployments. On preview and
production hosts, provision the API environment or its
`CONSOLE_RECOVERY_CONTACT_KEYRING_FILE` through console-infra before updating
the image. A release API with authentication configured checks the key at startup.
The Kubernetes template sources the `CONSOLE_RECOVERY_CONTACT_KEYRING` property of
the environment's `api` external secret and mounts its file into the API pod.

Provide identical `CONSOLE_RRN_KEYRING`, `CONSOLE_RRN_HMAC_KEYRING`, and
`CONSOLE_MAIL_KEYRING` JSON keyrings (`{"active":"...","keys":{...}}`) to both
`api` and `worker` so API writes and worker re-sealing/backfill share the same
master KEKs and HMAC roots.

Set `CONSOLE_REQUEST_FINGERPRINT_KEYRING` to an independent JSON keyring
(`{"active":2,"keys":{"2":"<base64 of 32 bytes>"}}`, versions 2 and above) and
provide the identical value to `api` and `worker`. It keys the HMAC-SHA-256
fingerprints that match idempotent retries, so a stored fingerprint cannot be
searched offline for the registration or account number in its request. A release
`api` or `worker` with a database refuses to start without it (or the single key below). A retry is
matched under the version that stored its fingerprint. A process that lacks that version
cannot tell a retry from another request: it answers 409 with what the stored command came to
(`command_applied`, `command_processing` or `command_settled`), never its result, and never
runs it again. So rotate in two rollouts of both
`api` and `worker`: add the new version while the old one stays active, wait until both
synced secrets carry it, and roll out; once every process holds it, make it active, wait
for the sync, and roll out again. Doing both at once
leaves retries that reach a process still on the old keyring without their stored answer. Remove the old version only
after retries under it have stopped arriving. Provision the keyring through console-infra
before updating the image.

A host whose environment file cannot carry JSON sets `CONSOLE_REQUEST_FINGERPRINT_KEY`
instead: one key, base64 of 32 bytes, read as a keyring that holds only version 2. When
both are set the keyring decides, and a malformed single key still refuses startup. To
rotate from the single key, give both processes a keyring that keeps its bytes as version 2
(`{"active":2,"keys":{"2":"<the single key>","3":"<new key>"}}`), then make version 3
active in the second rollout described above. Replacing the single key in place needs no
keyring, but its new bytes are version 2 as well, so every retry of a request stored under
the old ones is refused as a reused key (409 `idempotency_key_reused`).

When external audit-chain custody uses a private CA,
supply `CONSOLE_AUDIT_CHAIN_CUSTODY_CA_FILE` alongside `CONSOLE_AUDIT_CHAIN_CUSTODY_URL` (`https://`).
