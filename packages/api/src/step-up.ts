import { api, unwrap } from "./client";
import { platform } from "./platform";
import type { components } from "./schema";

/** The step-up kinds a web command binds its passkey assertion to (the server's step_up_kind.rs). */
export type StepUpKind = "PII_REVEAL" | "PII_RECORD" | "PERIOD_UNLOCK" | "IDENTITY_MERGE" | "EXCEPTION_DECIDE" | "OPERATOR_RECOVERY" | "SUPPORT_SESSION" | "PRIVACY_REQUEST" | "PRIVACY_REQUEST_DECIDE" | "SETTINGS_CHANGE";
const NIL_UUID = "00000000-0000-0000-0000-000000000000";
const reasonKey = (kind: StepUpKind): `passkey_step_up_${Lowercase<StepUpKind>}` => `passkey_step_up_${kind.toLowerCase() as Lowercase<StepUpKind>}`;

type Envelope = components["schemas"]["MobilePasskeyStepUpEnvelope"];

/** Lowercase hex SHA-256 of the UTF-8 text: the payload hash a bound step-up carries. */
export async function sha256Hex(text: string) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * What a salary account write's passkey is bound to: the operation and the person. An entry adds its bank code and
 * the number's last four digits as the server reads them, never the number: a digest of it could be brute-forced.
 */
export const bankAccountBinding = (
  employeeId: string,
  operation: "CONFIRM" | "REPORT" | { bank_code: string; account_number: string },
) =>
  `BANK_ACCOUNT:${
    typeof operation === "string"
      ? operation
      : `RECORD:${operation.bank_code.trim()}:${operation.account_number.normalize("NFKC").replace(/\D/g, "").slice(-4)}`
  }:${employeeId}`;

/**
 * A passkey assertion bound to one act (`kind`), its object and the hash of the exact payload the command sends:
 * the server starts a ceremony for that binding and accepts the assertion for nothing else.
 */
export async function assertBoundPasskey(kind: StepUpKind, objectId: string, payload: string): Promise<Envelope> {
  return assertBoundPasskeyHash(kind, objectId, await sha256Hex(payload));
}

/** Bind a server-computed fingerprint directly, preserving the payload the reviewer saw. */
export async function assertBoundPasskeyHash(kind: StepUpKind, objectId: string, payloadHash: string): Promise<Envelope> {
  if (!/^[0-9a-f]{64}$/.test(payloadHash)) throw new Error("passkey_payload_hash_invalid");
  const binding: Envelope["binding"] = { action_kind: kind, object_id: objectId, reason_key: reasonKey(kind), replay_attempt: null, payload_hash: payloadHash };
  return assertBinding(binding);
}

/**
 * The passkey of one file with people's birth dates, sexes, phones or addresses, as the header its download carries.
 * `file` is where it is taken out, then what makes it this file, as the server names them.
 */
export const filePasskey = async (...file: string[]) =>
  ({ "X-Passkey-Assertion": JSON.stringify(await assertBoundPasskey("PII_REVEAL", NIL_UUID, file.join("\n"))) });

export function assertWorkOrderApprovalPasskey(objectId: string): Promise<Envelope> {
  return assertBinding({ action_kind: "APPROVAL_DECISION", object_id: objectId, reason_key: "operations_passkey_approval_decision", replay_attempt: null });
}

export function assertPollPasskey(objectId: string): Promise<Envelope> {
  return assertBinding({ action_kind: "POLL_VOTE", object_id: objectId, reason_key: "operations_passkey_poll_vote", replay_attempt: null });
}

async function assertBinding(binding: Envelope["binding"]): Promise<Envelope> {
  const start = await unwrap(api.POST("/api/v1/auth/passkey/step-up/start", { body: { binding: binding } }));
  const { publicKey } = start.challenge as { publicKey: PublicKeyCredentialRequestOptionsJSON };
  const credential = await platform().passkeys.get(publicKey);
  if (!credential) throw new Error("passkey_cancelled");
  return { binding: binding, assertion: { ceremony_id: start.ceremony_id, credential: credential as Record<string, unknown> } };
}

/**
 * Serializes the exact `{ "key": ..., "value": ... }` JSON expected by
 * `backend/crates/settings/adapter-postgres/src/tx.rs::settings_change_payload`.
 */
function settingsChangePayload(key: string, value: unknown): string {
  return JSON.stringify({ key, value });
}

/** Bind a SETTINGS_CHANGE passkey assertion to the target setting key, next value, and optional scope entity. */
export async function assertSettingsChangeStepUp(key: string, value: unknown, scopeEntityId?: string | null): Promise<Envelope> {
  return assertBoundPasskey("SETTINGS_CHANGE", scopeEntityId ?? NIL_UUID, settingsChangePayload(key, value));
}
