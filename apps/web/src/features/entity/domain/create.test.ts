import { expect, test } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { corpItems, createProblems, crnWarns, entityBody, entityGaps, itemsDone, registrationBody, registrationGaps, stepsFor, takenBrn } from "./create";
import { emptyDraft, type Draft } from "./draft";

const today = "2026-10-06";
const addr = { key: "b1", road: "충청북도 청주시 흥덕구 오송읍 새온생명로 21", zip: "28160", detail: "", verified: true };
const corp = (over: Partial<Draft> = {}): Draft => ({
  ...emptyDraft(),
  bizKind: "CORPORATION", name: "(주)새온바이오", brn: "0000000029", crn: "0003110029143", representatives: ["윤가온"], openedOn: "2024-09-01",
  businessAddress: addr, headOffice: "SAME", businessTypes: [{ sector: "제조업", item: "의약품 원료", ntsCode: null, ksic: null }],
  taxType: "01", issueReason: "NEW", taxOfficePrinted: "청주세무서장", certIssuedOn: "2024-09-08", eInvoiceEmail: "tax@saeon-bio.example",
  ...over,
});
const held = { id: "e1", closed_on: null, current: { name: "(주)새온정밀" }, registrations: [{ id: "r1", brn: { value: "0000000034" }, holder_workplace_id: "w1", closed_on: null }], workplaces: [{ id: "w1", current: { name: "서울 본사" } }] } as unknown as LegalEntity;

test("pending registration is explicit and appears in the checklist", () => {
  const d = corp({ brn: "", brnPendingReason: "NEW_REGISTRATION_PENDING", unitTaxation: false });
  expect(registrationBody(d)).toMatchObject({ brn: null, brn_pending_reason: "NEW_REGISTRATION_PENDING" });
  expect(corpItems(d, {}).find(item => item.key === "brn")?.state).toBe("ok");
  expect(registrationGaps(d)).toEqual([]);
  expect(registrationGaps({ ...d, brnPendingReason: null, businessAddress: null })).toEqual(["brn", "businessAddress"]);
  expect(registrationBody({ ...d, brn: "0000000029", brnPendingReason: null })).toMatchObject({ brn: "0000000029", brn_pending_reason: null });
});

test("steps follow the certificate kind: only a corporation types its registry extract", () => {
  expect(stepsFor("CORPORATION")).toEqual(["basics", "certificate", "registry", "review"]);
  expect(stepsFor("INDIVIDUAL")).toEqual(["basics", "certificate", "review"]);
  expect(stepsFor("ID_NUMBER_ORG")).toEqual(["basics", "certificate", "review"]);
});

test("refuses only what cannot be right: a short or taken BRN and a future opening date; empty items never refuse", () => {
  expect(createProblems(emptyDraft(), { today, taken: null })).toEqual({});
  const taken = takenBrn("0000000034", [held]);
  expect(taken).toEqual({ entityId: "e1", entity: "(주)새온정밀", holder: "서울 본사" });
  expect(createProblems(corp({ brn: "0000000034", openedOn: "2026-10-16", certIssuedOn: "" }), { today, taken })).toEqual({ brn: "brnTaken", openedOn: "future" });
  expect(createProblems(corp({ brn: "22081" }), { today, taken: null })).toEqual({ brn: "brnLength" });
});

test("the CRN check digit only warns, and only for a corporation formed before 2025-01-31 or of unknown date", () => {
  expect(crnWarns(corp())).toBe(true);
  expect(crnWarns(corp({ incorporatedOn: "2025-03-01" }))).toBe(false);
  expect(crnWarns(corp({ crn: "0001110482138" }))).toBe(false);
});

test("the 법인 saves from kind, name and a representative; the server still asks a corporation for its CRN and head office", () => {
  expect(entityGaps({ ...emptyDraft(), bizKind: "INDIVIDUAL", name: "새온공방", representatives: ["이새온"] })).toEqual([]);
  expect(entityGaps({ ...emptyDraft(), bizKind: "INDIVIDUAL", name: "새온공방" })).toEqual(["representatives"]);
  expect(entityGaps({ ...emptyDraft(), bizKind: "CORPORATION", name: "(주)새온바이오", representatives: ["윤가온"] })).toEqual(["crn", "headOffice"]);
  expect(entityGaps(corp({ representatives: ["윤가온", "한지원"] }))).toEqual(["representationMode"]);
  const body = entityBody(corp());
  expect(body).toMatchObject({ biz_kind: "CORPORATION", representation_mode: "SINGLE", crn: "0003110029143", directors: [] });
  expect(body.head_office_address?.road_addr_part1).toBe(addr.road);
});

test("regression: a certificate typed in part is sent with everything typed; unit taxation is never defaulted", () => {
  const part = registrationBody({ ...emptyDraft(), bizKind: "CORPORATION", name: "Hanbit Bio", brn: "0000000029", taxType: "01", openedOn: "2024-09-01", businessTypes: [{ sector: "", item: "Reagents", ntsCode: null, ksic: null }] })!;
  expect(part).toMatchObject({ brn: "0000000029", tax_type: "01", opened_on: "2024-09-01", business_types: [{ is_main: true, sector: "", item: "Reagents" }] });
  // What was not typed is left out, never sent empty.
  expect(JSON.parse(JSON.stringify(part))).not.toHaveProperty("unit_taxation");
  for (const key of ["business_address", "tax_office_label"]) expect(JSON.parse(JSON.stringify(part)), key).not.toHaveProperty(key);
  expect(registrationGaps(corp())).toEqual(["unitTaxation"]);
  expect(registrationBody(corp({ unitTaxation: false }))).toMatchObject({ brn: "0000000029", unit_taxation: false, tax_type: "01" });
});

test("nothing typed of the certificate is no certificate; an address counts unless the head office keeps it", () => {
  const none: Draft = { ...emptyDraft(), bizKind: "CORPORATION", name: "Hanbit Bio", representatives: ["Ga-on Yun"], crn: "0003110029143", headOffice: "SAME", businessAddress: addr };
  expect(registrationBody(none)).toBeNull();
  expect(registrationBody({ ...none, headOffice: "OTHER" })).toMatchObject({ business_address: { road_addr_part1: addr.road } });
  expect(registrationBody({ ...none, bizKind: "INDIVIDUAL", businessAddress: null })).toBeNull();
  expect(registrationBody({ ...none, unitTaxation: false })).toMatchObject({ unit_taxation: false, business_address: { road_addr_part1: addr.road } });
});

test("a unique number certificate misses only what it prints", () => {
  expect(registrationGaps({ ...emptyDraft(), bizKind: "ID_NUMBER_ORG", brn: "0008200009" })).toEqual(["openedOn", "businessAddress"]);
});

test("the side checklist counts 14 corporate items, with a warned CRN as entered and ⑨ as not applicable", () => {
  const items = corpItems(corp(), {});
  expect(items).toHaveLength(14);
  expect(items.find((i) => i.key === "crn")?.state).toBe("warn");
  expect(items.find((i) => i.key === "unitTaxation")?.state).toBe("todo");
  expect(itemsDone(items)).toBe(13);
});

test("individual certificate body sends the printed trade name; a corporation omits it", () => {
  expect(registrationBody(corp({ bizKind: "INDIVIDUAL", name: " 가나상회 ", unitTaxation: false }))).toHaveProperty("trade_name", "가나상회");
  expect(registrationBody(corp({ unitTaxation: false }))).not.toHaveProperty("trade_name");
});

test("a typed place of business or head office that names no district holds the wizard on the step that shows it", () => {
  const typed = { road: "Busan Noksan-ro 100", zip: "46752", detail: "", verified: false };
  const corp = { ...emptyDraft("entity"), bizKind: "CORPORATION" as const, businessAddress: typed, headOffice: "OTHER" as const, headOfficeAddress: typed };
  expect(createProblems(corp, { today: "2026-12-21", taken: null })).toMatchObject({ businessAddress: "district", headOfficeAddress: "district" });
  // The same head office is not sent for an individual, so nothing hidden holds the save.
  expect(createProblems({ ...corp, bizKind: "INDIVIDUAL", businessAddress: { ...typed, road: "Busan Gangseo-gu Noksan-ro 100" } }, { today: "2026-12-21", taken: null })).toEqual({});
});

test("a capital that is not whole won is refused, and one pasted with decimals keeps its size", () => {
  const facts = { today, taken: null };
  expect(createProblems(corp({ capitalWon: "50000000.00" }), facts)).toEqual({});
  expect(createProblems(corp({ capitalWon: "50000000,50" }), facts)).toEqual({ capitalWon: "wonWhole" });
  expect(entityBody(corp({ capitalWon: "50,000,000.00" }))).toMatchObject({ capital_won: 50_000_000 });
});
