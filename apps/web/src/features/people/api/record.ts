import { assertBoundPasskeyHash, sha256Hex, api, ApiError, unwrap, requestDeadline, LONG_REQUEST_TIMEOUT_MS } from "@console/api";
import { bankAccountBinding } from "../../../lib/bank-account-binding";
import { hrWaterfallApi } from "@console/api/hr-waterfall";
import type { components, paths } from "@console/api/schema";
import { get, read } from "../../../lib/query";
import { employeeRecord, pinned } from "../../../lib/record-versions";
import { correctEmployee } from "../api";

const onEmployee = (id: string) => ({ path: { id } });

// --- The personnel card (EMP-UI): personal extras (MR-34), register facts (MR-23), Form No.16 sections (MR-31/33/35), void ---

export type PersonalFacts = components["schemas"]["EmployeePersonalFacts"];
export type RegisterFacts = components["schemas"]["EmployeeRegisterFacts"];
export type RecordEntry = components["schemas"]["PersonRecordEntry"];
export type RecordList = components["schemas"]["PersonRecordList"];
export type Segment = components["schemas"]["PersonRecordSectionSegment"];
export type EmploymentFacts = paths["/api/v1/employees/{id}/employment-facts"]["get"]["responses"]["200"]["content"]["application/json"];

/** Field-level correction ledger for one employee, newest first (audited read). */
export const employeeCorrectionsQuery = (id: string, limit = 100) =>
  get("/api/v1/employees/{id}/corrections", { params: { path: { id }, query: { limit } } });

export const personalFactsQuery = (id: string) => get("/api/v1/employees/{id}/personal-facts", { params: onEmployee(id) });
/** Every open section's entries (the restricted ones are left out by the server unless asked with a purpose). */
export const recordsQuery = (id: string) => get("/api/v1/employees/{id}/records", { params: { path: { id }, query: { include_voided: true } } });
/** A restricted section (discipline, disability, veteran), read with a purpose the server logs. */
export const restrictedQuery = (id: string, section: "discipline" | "disability" | "veteran", purpose: string) =>
  get("/api/v1/employees/{id}/records", { params: { path: { id }, query: { section, purpose } } });
/** Server-computed position of one employee inside their org unit, for "n / m" and J/K walk. */
export const unitPositionQuery = (id: string) =>
  read("/api/v1/employees/{id}/unit-position", ({ signal } = {}) => hrWaterfallApi(api).getEmployeeUnitPosition(id, signal), { path: { id } });

type Fields = components["schemas"]["PersonRecordFields"];
/** A new entry in a section (version 1). */
export const addRecord = (id: string, section: Segment, fields: Fields, key: string) =>
  unwrap(api.POST("/api/v1/employees/{id}/records/{section}", { params: { path: { id, section }, header: { "Idempotency-Key": key } }, body: { fields } }));
/** Corrects an entry: its next version, with why (the previous versions stay in its history). */
export const correctRecord = (id: string, section: Segment, entry: RecordEntry, fields: Fields, reason: string, key: string) =>
  unwrap(
    api.PUT("/api/v1/employees/{id}/records/{section}/{entry_id}", {
      params: { path: { id, section, entry_id: entry.id }, header: { "Idempotency-Key": key } },
      body: { expected_version: entry.version, fields, reason },
    }),
  );
/** Every version of one entry, oldest first (create, corrections, void). */
export const recordHistoryQuery = (id: string, section: Segment, entryId: string) =>
  get("/api/v1/employees/{id}/records/{section}/{entry_id}/history", { params: { path: { id, section, entry_id: entryId } } });
/** Voids an entry: struck in place, its history kept. */
export const voidRecord = (id: string, section: Segment, entry: RecordEntry, reason: string, key: string) =>
  unwrap(
    api.POST("/api/v1/employees/{id}/records/{section}/{entry_id}/void", {
      params: { path: { id, section, entry_id: entry.id }, header: { "Idempotency-Key": key } },
      body: { expected_version: entry.version, reason },
    }),
  );

/** The register facts of one person (sex, address, note). */
export const registerFactsQuery = (id: string) => get("/api/v1/employees/{id}/register-facts", { params: onEmployee(id) });

export type RegisterFactsQueryItem = components["schemas"]["RegisterFactsQueryItem"];
export const REGISTER_FACTS_BATCH = 500;
/** Batched register facts (sex, address, careers, register_note, masked birth_date) for <= 500 IDs. */
export const registerFactsBatchQuery = (ids: readonly string[]) => {
  const sorted = [...new Set(ids)].sort();
  return read(
    "/api/v1/employees/register-facts/query",
    () => hrWaterfallApi(api).queryRegisterFacts({ ids: sorted }),
    { ids: sorted },
  );
};

/** The voided registrations (E9 "voided registrations"). */
export const voidedQuery = get("/api/v1/employees/voided");
/** The server's error code of a failed command, if it answered with one. */
export const errorCode = (e: unknown) => (e instanceof ApiError ? e.code : undefined);
/** The resident registration number as stored: masked, or that none is (decision #25; each read is logged). */
export const rrnStatusQuery = (id: string) => get("/api/v1/employees/{id}/rrn", { params: { path: { id } } });
/** The salary account, masked: the bank and last four digits; refused outside the reader's Bank grant. */
export const bankAccountQuery = (id: string) => get("/api/v1/employees/{id}/bank-account", { params: { path: { id } } });
type BankAccountInput = components["schemas"]["EmployeeBankAccountInput"];
const bankStepUp = async (id: string, operation: Parameters<typeof bankAccountBinding>[1]) =>
  assertBoundPasskeyHash("PII_RECORD", id, await sha256Hex(bankAccountBinding(id, operation)));

/** Enters or replaces the account, naming the version seen, with a passkey bound to it; the server answers with the mask only. */
export const recordBankAccount = async (id: string, body: Omit<BankAccountInput, "step_up">) =>
  unwrap(api.PUT("/api/v1/employees/{id}/bank-account", { params: { path: { id } }, body: { ...body, step_up: await bankStepUp(id, body) } }));

/** Confirms, as the second person, the account seen, for an employee with no account of their own. */
export const confirmBankAccount = async (id: string, expected_recorded_at: string) =>
  unwrap(api.POST("/api/v1/employees/{id}/bank-account/confirm", { params: { path: { id } }, body: { expected_recorded_at, step_up: await bankStepUp(id, "CONFIRM") } }));
export type BankSoleHolderOffer = NonNullable<components["schemas"]["EmployeeBankAccountStatus"]["sole_holder"]>;
/** Confirms alone, as the account's only Bank holder: the passkey binds the server's offer, never a consent the browser composes. */
export const confirmBankAccountAlone = async (id: string, expected_recorded_at: string, offer: BankSoleHolderOffer) => {
  const sole_holder_step_up = await assertBoundPasskeyHash("EXCEPTION_DECIDE", id, offer.payload_hash);
  return unwrap(api.POST("/api/v1/employees/{id}/bank-account/confirm", { params: { path: { id } }, body: { expected_recorded_at, sole_holder_acknowledged: true, sole_holder_step_up } }));
};
export type RecordableIdType = "RRN" | "ARC" | "DOMESTIC_RESIDENCE";
/** Bind only the employee id: a number-derived hash would expose a brute-forceable secret. */
export const recordRrn = async (id: string, rrn: string, idType?: RecordableIdType, correction?: { reason_code?: string }) => {
  const step_up = await assertBoundPasskeyHash("PII_RECORD", id, await sha256Hex(id));
  return unwrap(
    api.PUT("/api/v1/employees/{id}/rrn", {
      params: { path: { id } },
      body: { rrn, ...(idType ? { id_type: idType } : {}), ...(correction ? { correct: true, ...correction } : {}), step_up },
    }),
  );
};
/** The whole number for a recorded reason (decisions #25); the server logs the reason, never the number. */
const revealProof = async (id: string, field: RevealField, reason: string) => assertBoundPasskeyHash("PII_REVEAL", id, await sha256Hex(`${field}:${reason.trim()}`));
export const revealRrn = async (id: string, reason_code: string, note?: string) => {
  const step_up = await revealProof(id, "RRN", reason_code);
  return unwrap(api.POST("/api/v1/employees/{id}/rrn/reveal", { params: { path: { id } }, body: { reason_code, ...(note ? { note } : {}), step_up } }));
};
export type RevealField = components["schemas"]["EmployeeFieldRevealRequest"]["field"];
export const revealField = async (id: string, field: RevealField, reason_code: string, note?: string) => {
  const step_up = await revealProof(id, field, reason_code);
  return unwrap(api.POST("/api/v1/employees/{id}/reveal", { params: { path: { id } }, body: { field, reason_code, ...(note ? { note } : {}), step_up } }));
};
/** Who an employee number finds: its holder, else the person whose earlier number it was (an alias). */
export const numberMatchQuery = (number: string) => get("/api/v1/employees/by-number/{number}", { params: { path: { number } } });
/**
 * A dated employee-number change (decision #25): the old number stays the person's alias. Its answer names no employee
 * version, so the chain of this tab's own writes ends here until the card re-reads (unit me6-employee-field-preconditions).
 */
export const changeEmployeeNumber = (id: string, body: components["schemas"]["EmployeeNumberChangeRequest"]) =>
  pinned(employeeRecord(id), body.expected_updated_at, ["employee_number"], (at) =>
    unwrap(api.POST("/api/v1/employees/{id}/employee-number", { params: { path: { id } }, body: { ...body, expected_updated_at: at } })));
/** One workplace's people by status (the register's counts), optionally evaluated as of a date. */
export const workplaceCountsQuery = (workplaceId?: string, status?: ("ACTIVE" | "ON_LEAVE" | "EXITED")[], asOf?: string) =>
  get("/api/v1/employees/facets", { params: { query: { ...(workplaceId && { workplace_id: workplaceId }), ...(status && { status }), ...(asOf && { as_of: asOf }) } } });
/** The first lines of one workplace's register, for its preview (the file itself is the server's). */
export const registerPreviewQuery = (workplaceId: string, asOf?: string) =>
  get("/api/v1/employees", { params: { query: { workplace_id: workplaceId, status: ["ACTIVE", "ON_LEAVE"], ...(asOf && { as_of: asOf }), limit: 10 } } });

type PhotoType = components["schemas"]["EmployeePhotoUpload"]["content_type"];
/**
 * Uploads one photo the way the server asks (MR-34): a presigned PUT it signs for this type and size, then confirm (it checks
 * the stored object), then PATCH the employee's `photo` to the confirmed upload. Each step's refusal is the server's own;
 * a refused PUT (the store's own answer) says `putFailed(status)`. The direct storage transfer gets the long deadline.
 */
export async function uploadPhoto(id: string, updatedAt: string, file: File, putFailed: (status: number) => string) {
  const issued = await unwrap(api.POST("/api/v1/employees/{id}/photo-uploads", { params: { path: { id } }, body: { content_type: file.type as PhotoType, byte_size: file.size } }));
  const put = await fetch(issued.put.url, { method: issued.put.method, headers: issued.put.headers.map(([k, v]) => [k ?? "", v ?? ""] as [string, string]), body: file, signal: requestDeadline(LONG_REQUEST_TIMEOUT_MS) });
  if (!put.ok) throw new Error(putFailed(put.status));
  await unwrap(api.POST("/api/v1/employees/{id}/photo-uploads/{upload_id}/confirm", { params: { path: { id, upload_id: issued.upload_id } } }));
  return correctEmployee(id, updatedAt, { photo: issued.upload_id }, "QUICK_EDIT");
}
