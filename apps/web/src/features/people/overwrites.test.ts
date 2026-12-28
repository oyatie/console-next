// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { ApiError, configure } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { correctEmployee, isStale, type CorrectionChanges } from "./api";
import { correctContact } from "./api/list-entry";
import type { PersonalFacts } from "./api/record";
import { staleFields } from "./api/stale-fields";
import { changedBy, conflictHead } from "./present";

// The server as it is: it judges by the whole record, keeps a ledger row per corrected field, and an event per personnel action.
const COLLEAGUE = "Kim Colleague";
let person: string;
let version: number;
let record: Record<string, unknown>;
let ledger: { field: string; recorded_at: string; actor_name: string }[];
let events: { event_type: string; state: string; created_at: string; created_by_name: string; from_position?: string; to_position?: string }[];
let attempts: string[];
/** Whether the ledger answers: its read is released with the screen that lists corrections. */
let released: boolean;
/** Runs once a write has been refused: what a colleague does while it is on its way again. */
let between: (() => void) | undefined;
const at = (n = version) => `2026-12-28T00:00:00.${String(n).padStart(6, "0")}Z`;
const write = (changes: Record<string, unknown>, actor_name: string) => {
  version += 1000;
  Object.assign(record, changes);
  ledger.unshift(...Object.keys(changes).map((field) => ({ field, recorded_at: at(), actor_name })));
};
const answer = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
/** The server's plain refusal: who wrote last, and the keys of that audit line in place of the record's fields. */
const refuse = (code: string) => answer(409, { error: { code, message: "", last_change: { actor_name: ledger[0]?.actor_name ?? null, actor_kind: "TENANT_USER", recorded_at: ledger[0]?.recorded_at ?? null, fields: ["applied", "pending", "reason_code"], audit_id: null, redacted: !ledger[0] } } });

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  person = crypto.randomUUID();
  version = 1000;
  record = { phone: "7000", name_en: "Lee", emergency_contacts: [] };
  ledger = [];
  events = [];
  attempts = [];
  between = undefined;
  released = true;
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  vi.stubGlobal("fetch", async (request: Request) => {
    const path = new URL(request.url).pathname;
    if (request.method === "PATCH") {
      const body = (await request.json()) as { expected_updated_at: string; changes: Record<string, unknown> };
      attempts.push(body.expected_updated_at);
      if (body.expected_updated_at !== at()) return refuse("conflict");
      if (body.changes.phone === "no profile") return refuse("conflict");
      write(body.changes, "Me");
      return answer(200, { employee_id: person, updated_at: at(), applied: Object.keys(body.changes), review_required: false });
    }
    if (path.endsWith("/corrections")) return released ? answer(200, { items: ledger, next_cursor: null }) : answer(403, { error: { code: "feature_not_released", message: "" } });
    if (path.endsWith("/lifecycle-events")) return answer(200, { items: events, head_version: 1, next_cursor: null });
    if (path.endsWith("/personal-facts")) return answer(200, { employee_id: person, updated_at: at(), emergency_contacts: record.emergency_contacts });
    const detail = answer(200, { employee: { id: person, updated_at: at() } });
    between?.();
    between = undefined;
    return detail;
  });
});
afterEach(() => { vi.unstubAllGlobals(); });

const save = (opened: string, changes: CorrectionChanges) => correctEmployee(person, opened, changes, "QUICK_EDIT");
const refusal = (saving: Promise<unknown>) => saving.then(() => { throw new Error("saved"); }, (e: unknown) => e as ApiError);

test("a colleague's change to the same field refuses the save, naming who and when, and theirs stays", async () => {
  const opened = at();
  write({ phone: "7503" }, COLLEAGUE);
  const e = await refusal(save(opened, { phone: "7403" }));
  expect(e).toMatchObject({ status: 409, code: "stale_revision", lastChange: { actor_name: COLLEAGUE, recorded_at: at(), fields: ["phone"] } });
  expect(record.phone).toBe("7503");
});

test("a colleague's change to another field is no conflict: both go in, unasked", async () => {
  const opened = at();
  write({ name_en: "Yi" }, COLLEAGUE);
  const saved = await save(opened, { phone: "7403" });
  expect(saved.updated_at).toBe(at());
  expect(record).toMatchObject({ phone: "7403", name_en: "Yi" });
  expect(attempts).toEqual([at(1000), at(2000)]);
});

test("a colleague who reaches the field while the save goes again is not overwritten either", async () => {
  const opened = at();
  write({ name_en: "Yi" }, COLLEAGUE);
  between = () => write({ phone: "7503" }, COLLEAGUE);
  await expect(save(opened, { phone: "7403" })).rejects.toMatchObject({ code: "stale_revision", lastChange: { fields: ["phone"] } });
  expect(record.phone).toBe("7503");
});

test("an undo writes the old value back only while nobody has changed it since", async () => {
  const mine = await save(at(), { phone: "7403" });
  write({ name_en: "Yi" }, COLLEAGUE);
  const undone = await save(mine.updated_at, { phone: "7000" });
  expect(record).toMatchObject({ phone: "7000", name_en: "Yi" });
  write({ phone: "7503" }, COLLEAGUE);
  await expect(save(undone.updated_at, { phone: "7403" })).rejects.toMatchObject({ code: "stale_revision", lastChange: { actor_name: COLLEAGUE } });
  expect(record.phone).toBe("7503");
});

const act = (event_type: string, state = "APPLIED", more: Partial<(typeof events)[number]> = {}) => {
  version += 1000;
  events.unshift({ event_type, state, created_at: at(), created_by_name: COLLEAGUE, ...more });
};

test("a field a personnel action writes is judged by the person's events too, as the ledger holds no row of it", async () => {
  let opened = at();
  // None of these wrote a grade, a title or a hire date.
  act("PROMOTE", "SCHEDULED");
  act("LEAVE_OF_ABSENCE");
  act("TRANSFER", "APPLIED", { from_position: "Manager", to_position: "Manager" });
  opened = (await save(opened, { grade_id: "g2", job_title_id: "t2", hire_date: "2024-03-01" })).updated_at;
  expect(record).toMatchObject({ grade_id: "g2", job_title_id: "t2", hire_date: "2024-03-01" });
  act("PROMOTE");
  await expect(save(opened, { grade_id: "g3", hire_date: "2024-04-01" })).rejects.toMatchObject({ code: "stale_revision", lastChange: { actor_name: COLLEAGUE, fields: ["grade_id"] } });
  act("GROUP_TRANSFER");
  await expect(save(at(version - 1000), { hire_date: "2024-04-01" })).rejects.toMatchObject({ lastChange: { fields: ["hire_date"] } });
  expect(record.hire_date).toBe("2024-03-01");
});

test.each([["job_title_id", "position"], ["job_id", "job"], ["job", "job_id"]])("a change to %s meets one a file or a catalog made as %s", async (sent, theirs) => {
  const opened = at();
  write({ [theirs]: "Theirs" }, COLLEAGUE);
  await expect(save(opened, { [sent]: "mine" } as CorrectionChanges)).rejects.toMatchObject({ code: "stale_revision", lastChange: { actor_name: COLLEAGUE, fields: [sent] } });
  expect(attempts).toHaveLength(1);
});

test("a field no ledger row is sure to tell of is asked about, never sent again, and nobody is said to have changed it", async () => {
  const opened = at();
  write({ name_en: "Yi" }, COLLEAGUE);
  await expect(save(opened, { base_pay: 3_000_000 })).rejects.toMatchObject({ code: "stale_revision", lastChange: { actor_name: COLLEAGUE, recorded_at: at(), fields: [] } });
  expect(attempts).toHaveLength(1);
});

test("a change that left no row is asked about, and names nobody", async () => {
  const opened = at();
  write({ name_en: "Yi" }, COLLEAGUE);
  version += 1000;
  await expect(save(opened, { phone: "7403" })).rejects.toMatchObject({ code: "stale_revision", lastChange: { actor_name: null, recorded_at: null, fields: [] } });
  expect(attempts).toHaveLength(1);
});

test("a change that waited for the opened one carries the earlier time it began, and is seen all the same", async () => {
  version = 5000;
  const opened = at();
  version = 2000;
  write({ phone: "7503" }, COLLEAGUE);
  await expect(save(opened, { phone: "7403" })).rejects.toMatchObject({ code: "stale_revision", lastChange: { fields: ["phone"] } });
});

test("a refusal that is nobody's change stays what the server said", async () => {
  await expect(save(at(), { phone: "no profile" })).rejects.toMatchObject({ code: "conflict" });
  expect(attempts).toHaveLength(1);
});

test("the question says the field was changed only where that is known", async () => {
  const opened = at();
  write({ name_en: "Yi" }, COLLEAGUE);
  const [pay, name] = [await refusal(save(opened, { base_pay: 1 })), await refusal(save(opened, { name_en: "Lee" }))];
  const told = { actor: COLLEAGUE, at: fmtDateTime(at()) };
  expect(conflictHead(name, "Name")).toBe(t("empCard.conflict.headBy", { ...told, field: "Name" }));
  expect(conflictHead(pay, "Base pay")).toBe(t("empCard.conflict.headOf", told));
  expect(changedBy(pay)).toBe(t("empCard.conflict.headOf", told));
  version += 1000;
  expect(changedBy(await refusal(save(opened, { base_pay: 1 })))).toBe(t("empCard.conflict.head"));
});

test.each([["another field", { name_en: "Yi" }], ["the same field", { phone: "7503" }]])("while the ledger is closed, a colleague's change to %s stops the save and asks, naming who and not which field; read again, it is saved", async (_, theirs) => {
  released = false;
  const opened = at();
  write(theirs, COLLEAGUE);
  const e = await refusal(save(opened, { phone: "7403" }));
  expect(isStale(e)).toBe(true);
  const told = t("empCard.conflict.headOf", { actor: COLLEAGUE, at: fmtDateTime(at()) });
  expect(conflictHead(e, "Phone")).toBe(told);
  expect(changedBy(e)).toBe(told);
  // A form of several fields then asks about each one typed, whatever the newest audit line happens to hold.
  expect(staleFields(e)).toEqual([]);
  expect(record).toMatchObject({ phone: "7000", ...theirs });
  expect(attempts).toHaveLength(1);
  await save(at(), { phone: "7403" });
  expect(record).toMatchObject({ ...theirs, phone: "7403" });
});

const contact = (name: string) => ({ name, relation: "PARENT" as const, phone: "+821000000000", contact_notified: true });
const facts = () => ({ employee_id: person, updated_at: at(), emergency_contacts: structuredClone(record.emergency_contacts) }) as PersonalFacts;

test.each([true, false])("a contact added beside one a colleague added keeps both (ledger released: %s)", async (open) => {
  released = open;
  const shown = facts();
  write({ emergency_contacts: [contact("First")] }, COLLEAGUE);
  await correctContact(person, shown, { now: contact("Second") });
  expect(record.emergency_contacts).toEqual([contact("First"), contact("Second")]);
});

test.each([true, false])("a contact is changed in the list as it is now, and refused once a colleague has changed that contact (ledger released: %s)", async (open) => {
  released = open;
  record.emergency_contacts = [contact("First"), contact("Second")];
  const shown = facts();
  write({ emergency_contacts: [contact("Second")] }, COLLEAGUE);
  await correctContact(person, shown, { now: contact("Second, corrected"), was: contact("Second"), at: shown.updated_at });
  expect(record.emergency_contacts).toEqual([contact("Second, corrected")]);
  await expect(correctContact(person, facts(), { now: contact("Mine"), was: contact("Second"), at: shown.updated_at })).rejects.toMatchObject({ code: "stale_revision", ...(open && { lastChange: { fields: ["emergency_contacts"] } }) });
  expect(record.emergency_contacts).toEqual([contact("Second, corrected")]);
});

test("a contact is removed by the list on screen, so one a colleague added meanwhile refuses the removal and stays", async () => {
  record.emergency_contacts = [contact("First"), contact("Second")];
  const opened = at();
  write({ emergency_contacts: [contact("First"), contact("Second"), contact("Theirs")] }, COLLEAGUE);
  await expect(save(opened, { emergency_contacts: [contact("First")] })).rejects.toMatchObject({ code: "stale_revision", lastChange: { actor_name: COLLEAGUE, fields: ["emergency_contacts"] } });
  expect(record.emergency_contacts).toEqual([contact("First"), contact("Second"), contact("Theirs")]);
});
