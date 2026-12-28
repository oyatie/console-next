// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError, type LastChange } from "@console/api";
import type { components } from "@console/api/schema";
import { employeeCorrectionsQuery, employeeQuery, eventsQuery } from "./employee-read";

type LifecycleEvent = components["schemas"]["EmployeeLifecycleEvent"];

/** Fields that only a correction writes, whichever way it came (the card, the grid, a file, a request): each leaves its row in the ledger. */
const LEDGERED: ReadonlySet<string> = new Set([
  "name", "name_hanja", "name_en", "sex", "birth_date", "nationality", "residence_status", "address", "phone", "work_email", "personal_email", "emergency_contacts",
  "careers", "photo", "register_note", "first_hire_date", "leave_base_date", "leave_settlement_basis", "work_arrangement", "qualifications", "severance_interim_date", "group_service_start_date",
]);
/** Fields a personnel action writes too, and that leaves an event instead. Any other field is asked about, never sent again. */
const BY_ACTION: ReadonlySet<string> = new Set(["grade_id", "job_title_id", "position_kind_id", "job_id", "job_family_id", "job", "employment_type", "hire_date"]);
/** Which of those an action writes; one not named here may write any of them. */
const WRITES: Partial<Record<LifecycleEvent["event_type"], readonly string[]>> = {
  LEAVE_OF_ABSENCE: [], RETURN_FROM_LEAVE: [], CONTRACT_RENEWAL: [], OFFBOARD: [], TERMINATE: [], EXIT_REVERSAL: [],
  PROMOTE: ["grade_id", "job_title_id"], APPOINT: ["position_kind_id", "job_id", "job_family_id", "job"], EMPLOYMENT_TYPE_CHANGE: ["employment_type"],
};
const writes = (x: LifecycleEvent, field: string) =>
  BY_ACTION.has(field) && (x.event_type === "TRANSFER" ? field === "job_title_id" && x.from_position !== x.to_position : WRITES[x.event_type]?.includes(field) ?? true);
/** The ledger's other name for a field: the card corrects the catalog entry, a file writes its text. */
const TEXT_OF: Readonly<Record<string, string>> = { job_title_id: "position", job_id: "job" };
const sameField = (a: string, b: string) => a === b || TEXT_OF[a] === b || TEXT_OF[b] === a;

/** The refusal of a write over somebody else's change, naming who made it, when, and which of the fields it was about. */
const stale = (e: ApiError, change: Partial<LastChange>) =>
  new ApiError(409, "stale_revision", e.message, e.reasons, e.operationId, e.fromServer, e.refusals, {
    ...e, lastChange: { actor_name: null, actor_kind: null, recorded_at: null, audit_id: null, redacted: false, fields: [], ...change },
  });

const by = (name: string | null | undefined, recorded_at: string) => ({ actor_name: name ?? null, actor_kind: "TENANT_USER" as const, recorded_at });

/**
 * After a write of `fields`, read at `opened` and sent at `sent`, was refused because the record has changed since: the
 * version to send it at now, when nobody touched one of those fields. Otherwise throws the refusal naming who did, with
 * the fields they changed, or with none where the answers do not tell. The masked fields (a phone, an address) cannot be
 * told apart by the values a screen holds, so the server's ledger decides.
 */
export async function versionPast(id: string, opened: string, sent: string, fields: readonly string[], refusal: ApiError): Promise<string> {
  // A read that fails here says nothing of the write, which was refused: the refusal stands.
  const read = <T,>(q: { queryFn: () => Promise<T> }) => q.queryFn().catch((): never => { throw refusal; });
  // The version first: a change that lands between the reads is then seen once too often, never missed.
  const now = (await read(employeeQuery(id))).employee.updated_at;
  // Nobody changed the record: this 409 refuses the write for a reason of its own.
  if (now === sent) throw refusal;
  // To the millisecond, which is all a Date holds: a change in the same one as the opened version counts as later. The
  // version now may be the older of the two, as a write that waited for another carries the time it began.
  const from = Math.min(Date.parse(opened), Date.parse(now));
  const since = (at: string) => at !== opened && Date.parse(at) >= from;
  const [ledger, events] = await Promise.all([read(employeeCorrectionsQuery(id)), read(eventsQuery(id))]);
  const rows = ledger.items.filter((x) => since(x.recorded_at));
  const acts = events.items.map((x) => ({ x, at: x.applied_at ?? x.created_at })).filter(({ at }) => since(at));
  const mine = rows.filter((x) => fields.some((f) => sameField(f, x.field)));
  if (mine[0]) throw stale(refusal, { ...by(mine[0].actor_name, mine[0].recorded_at), fields: fields.filter((f) => mine.some((x) => sameField(f, x.field))) });
  const act = acts.find(({ x }) => x.state === "APPLIED" && fields.some((f) => writes(x, f)));
  if (act) throw stale(refusal, { ...by(act.x.created_by_name, act.at), fields: fields.filter((f) => writes(act.x, f)) });
  // The change this version stands for: a write and its row carry one time. Without a row nobody can say what it was.
  const told = [...rows.map((x) => by(x.actor_name, x.recorded_at)), ...acts.map(({ x, at }) => by(x.created_by_name, at))].find((x) => Date.parse(x.recorded_at) === Date.parse(now));
  // More changes than one page holds: what the rest touched is not known.
  const more = ledger.next_cursor !== null && rows.length === ledger.items.length;
  if (!told || more || fields.some((f) => !LEDGERED.has(f) && !BY_ACTION.has(f))) throw stale(refusal, told ?? {});
  return now;
}
