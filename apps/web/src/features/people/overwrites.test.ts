// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, configure } from "@console/api";
import { correctEmployee, type CorrectionChanges } from "./api";
import { correctContact } from "./api/list-entry";
import type { PersonalFacts } from "./api/record";

// The server as it is: it judges by the whole record, keeps a ledger row per corrected field, and an event per personnel action.
const COLLEAGUE = "Kim Colleague";
let person: string;
let version: number;
let record: Record<string, unknown>;
let ledger: { field: string; recorded_at: string; actor_name: string }[];
let events: { state: string; created_at: string; created_by_name: string }[];
let attempts: string[];
/** Runs once a write has been refused: what a colleague does while it is on its way again. */
let between: (() => void) | undefined;
const at = (n = version) => `2026-12-28T00:00:00.${String(n).padStart(6, "0")}Z`;
const write = (changes: Record<string, unknown>, actor_name: string) => {
  version += 1000;
  Object.assign(record, changes);
  ledger.unshift(...Object.keys(changes).map((field) => ({ field, recorded_at: at(), actor_name })));
};
const answer = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const refuse = (code: string) => answer(409, { error: { code, message: "" } });

beforeEach(() => {
  person = crypto.randomUUID();
  version = 1000;
  record = { phone: "7000", name_en: "Lee", emergency_contacts: [] };
  ledger = [];
  events = [];
  attempts = [];
  between = undefined;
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
    if (path.endsWith("/corrections")) return answer(200, { items: ledger, next_cursor: null });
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

test("a field a personnel action writes is judged by the person's events too, as the ledger holds no row of it", async () => {
  const opened = at();
  version += 1000;
  events = [{ state: "SCHEDULED", created_at: at(), created_by_name: COLLEAGUE }];
  const again = (await save(opened, { grade_id: "g2" })).updated_at;
  expect(record.grade_id).toBe("g2");
  version += 1000;
  events = [{ state: "APPLIED", created_at: at(), created_by_name: COLLEAGUE }];
  await expect(save(again, { grade_id: "g3" })).rejects.toMatchObject({ code: "stale_revision", lastChange: { actor_name: COLLEAGUE, fields: ["grade_id"] } });
});

test("a field no ledger row is sure to tell of is asked about, never sent again", async () => {
  const opened = at();
  write({ name_en: "Yi" }, COLLEAGUE);
  await expect(save(opened, { base_pay: 3_000_000 })).rejects.toMatchObject({ code: "stale_revision", lastChange: { fields: ["base_pay"] } });
  expect(attempts).toHaveLength(1);
});

test("a refusal that is nobody's change stays what the server said", async () => {
  await expect(save(at(), { phone: "no profile" })).rejects.toMatchObject({ code: "conflict" });
  expect(attempts).toHaveLength(1);
});

const contact = (name: string) => ({ name, relation: "PARENT" as const, phone: "+821000000000", contact_notified: true });
const facts = () => ({ employee_id: person, updated_at: at(), emergency_contacts: structuredClone(record.emergency_contacts) }) as PersonalFacts;

test("a contact added beside one a colleague added keeps both", async () => {
  const shown = facts();
  write({ emergency_contacts: [contact("First")] }, COLLEAGUE);
  await correctContact(person, shown, { now: contact("Second") });
  expect(record.emergency_contacts).toEqual([contact("First"), contact("Second")]);
});

test("a contact is changed in the list as it is now, and refused once a colleague has changed that contact", async () => {
  record.emergency_contacts = [contact("First"), contact("Second")];
  const shown = facts();
  write({ emergency_contacts: [contact("Second")] }, COLLEAGUE);
  await correctContact(person, shown, { now: contact("Second, corrected"), was: contact("Second"), at: shown.updated_at });
  expect(record.emergency_contacts).toEqual([contact("Second, corrected")]);
  await expect(correctContact(person, facts(), { now: contact("Mine"), was: contact("Second"), at: shown.updated_at })).rejects.toMatchObject({ code: "stale_revision", lastChange: { fields: ["emergency_contacts"] } });
  expect(record.emergency_contacts).toEqual([contact("Second, corrected")]);
});
