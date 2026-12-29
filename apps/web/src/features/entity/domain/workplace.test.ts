import { expect, test } from "vitest";
import type { InsuranceRelation } from "@console/api/pending";
import { changedRows, emptyWorkplace, INSURANCE_CHOICES, insurerChange, insurers, planWorkplace, reachesUntil, recordedRows, rowsFor, workplaceProblems, type InsuranceRow, type WorkplaceDraft } from "./workplace";

const base = (over: Partial<WorkplaceDraft> = {}): WorkplaceDraft => ({
  ...emptyWorkplace(),
  name: "부산지점", regMode: "LATER", address: { road: "부산광역시 중구 중앙대로 2", zip: "48939", detail: "", verified: false }, openedOn: "2026-09-01", independentAccounts: false, insurance: "ALL_ESTABLISHED_NUMBERS_LATER",
  ...over,
});
const facts = { askHeadOffice: false, showRequired: true };

test("nothing is defaulted: registration, insurance, where withholding is filed and (when unsettled) the head office are asked", () => {
  expect(workplaceProblems(emptyWorkplace(), { askHeadOffice: true, showRequired: true })).toMatchObject({ name: "required", regMode: "required", insurance: "required", independentAccounts: "required", headOffice: "required" });
  expect(workplaceProblems(emptyWorkplace(), facts).headOffice).toBeUndefined();
});

test("established-with-numbers-later needs no numbers; established now needs each number and date", () => {
  expect(workplaceProblems(base(), facts)).toEqual({});
  expect(planWorkplace(base(), { corp: true, registrationId: null, headOffice: null }).insurance).toEqual({ shortcut: "ALL_ESTABLISHED_NUMBERS_LATER", insurers: [] });
  expect(workplaceProblems(base({ insurance: "ALL_ESTABLISHED_NOW" }), facts)).toMatchObject({ "row.NPS.mgmtNo": "required", "row.IACI.establishedOn": "required" });
  expect(rowsFor(base({ insurance: "NONE_YET" })).every((r) => r.status === "NOT_ESTABLISHED")).toBe(true);
});

test("per insurer: each status is chosen, and a number outside the 8–13 digit band is refused", () => {
  const rows = emptyWorkplace().rows.map((r) => (r.insurer === "EI" ? { ...r, status: "ESTABLISHED" as const, mgmtNo: "1234", establishedOn: "2026-09-01" } : r));
  expect(workplaceProblems(base({ insurance: "PER_INSURER", rows }), facts)).toMatchObject({ "row.NPS.status": "required", "row.EI.mgmtNo": "insuranceNoLength" });
});

test("a unit-taxation sub-workplace needs a four-digit serial other than 0000, and keeps its own address", () => {
  expect(workplaceProblems(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "0000" }), facts).subSerial).toBe("subSerial");
  const body = planWorkplace(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "0001" }), { corp: true, registrationId: "r1", headOffice: false });
  expect(body).toMatchObject({ registration_id: "r1", sub_serial: "0001", same_address_as_registration: false, address: { source: "MANUAL_UNVERIFIED", si_nm: "부산광역시" } });
});

test("a workplace from a certificate takes its place and date; withholding is only sent when it is not the statute's", () => {
  const body = planWorkplace(base({ regMode: "EXISTING", registrationId: "r1", address: null, openedOn: "" }), { corp: true, registrationId: "r1", openedOn: "2019-03-04", headOffice: true });
  expect(body).toMatchObject({ registration_id: "r1", same_address_as_registration: true, address: null, opened_on: "2019-03-04", withholding_mode: null, is_head_office: true });
  expect(planWorkplace(base({ independentAccounts: true }), { corp: true, registrationId: null, headOffice: null }).withholding_mode).toBe("OWN_INDEPENDENT_ACCOUNTS");
  expect(planWorkplace(base(), { corp: false, registrationId: null, headOffice: null }).withholding_mode).toBe("HEAD_OFFICE");
});

test("a certificate typed in part leaves the workplace to say what it does not", () => {
  const lacks = { address: true, openedOn: true };
  const d = base({ regMode: "EXISTING", registrationId: "r1", openedOn: "2020-05-01" });
  expect(planWorkplace(d, { corp: true, registrationId: "r1", headOffice: true, lacks })).toMatchObject({ registration_id: "r1", same_address_as_registration: false, address: { road_addr_part1: d.address!.road }, opened_on: "2020-05-01" });
  const blank = { ...d, address: null, openedOn: "" };
  expect(workplaceProblems(blank, { ...facts, lacks })).toEqual({ address: "required", openedOn: "required" });
  expect(workplaceProblems(blank, facts)).toEqual({});
});

// Edges the mutation run found unpinned (npm run mutants).
const now = (mgmtNo: string) => base({ insurance: "ALL_ESTABLISHED_NOW", rows: emptyWorkplace().rows.map((r) => ({ ...r, mgmtNo, establishedOn: "2026-09-01" })) });
const plan = (d: WorkplaceDraft) => planWorkplace(d, { corp: true, registrationId: "r1", openedOn: "2019-03-04", headOffice: null });

test("the insurance number band is 8 to 13 digits, both ends included; a filled row needs nothing more", () => {
  expect(INSURANCE_CHOICES).toEqual(["ALL_ESTABLISHED_NUMBERS_LATER", "ALL_ESTABLISHED_NOW", "NONE_YET", "PER_INSURER"]);
  expect(workplaceProblems(now("12345678"), facts)).toEqual({});
  expect(workplaceProblems(now("1234567890123"), facts)).toEqual({});
  expect(workplaceProblems(now("1234567"), facts)["row.NPS.mgmtNo"]).toBe("insuranceNoLength");
  expect(workplaceProblems(now("12345678901234"), facts)["row.NPS.mgmtNo"]).toBe("insuranceNoLength");
  const statusKeys = (d: WorkplaceDraft) => Object.keys(workplaceProblems(d, facts)).filter((k) => k.endsWith(".status"));
  expect(statusKeys(now(""))).toEqual([]);
  expect(statusKeys(emptyWorkplace())).toEqual([]);
  const chosen = emptyWorkplace().rows.map((r) => ({ ...r, status: "NOT_ESTABLISHED" as const }));
  expect(statusKeys(base({ insurance: "PER_INSURER", rows: chosen }))).toEqual([]);
  expect(rowsFor(base()).every((r) => r.status === "ESTABLISHED_NUMBER_PENDING")).toBe(true);
});

test("each draft gap is named, and none is named while required marks are hidden", () => {
  expect(workplaceProblems(base({ name: "  " }), facts).name).toBe("required");
  expect(workplaceProblems(base({ regMode: "EXISTING", registrationId: null }), facts).registrationId).toBe("required");
  expect(workplaceProblems(base({ regMode: "EXISTING", registrationId: "r1" }), facts).registrationId).toBeUndefined();
  expect(workplaceProblems(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "" }), facts).subSerial).toBe("required");
  expect(workplaceProblems(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "001" }), facts).subSerial).toBe("subSerial");
  expect(workplaceProblems(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "0001" }), facts)).toEqual({});
  expect(workplaceProblems(base({ address: null, openedOn: "" }), facts)).toMatchObject({ address: "required", openedOn: "required" });
  expect(workplaceProblems(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "0001", address: null, openedOn: "" }), facts)).toMatchObject({ address: "required", openedOn: "required" });
  expect(workplaceProblems(base({ regMode: "NEW", address: null, openedOn: "" }), facts)).toEqual({});
  expect(workplaceProblems(base({ email: "nope", phone: "12" }), facts)).toEqual({ email: "emailInvalid", phone: "phoneInvalid" });
  expect(workplaceProblems(base({ email: "x-001@example.com", phone: "010-1234-5678" }), facts)).toEqual({});
  expect(workplaceProblems(base({ email: "a@b.example", phone: "010-1234-5678" }), facts)).toEqual({});
  expect(workplaceProblems(emptyWorkplace(), { askHeadOffice: true, showRequired: false })).toEqual({});
  expect(workplaceProblems(base({ headOffice: false }), { askHeadOffice: true, showRequired: true })).toEqual({});
});

test("insurers: none for the no-number shortcuts; statuses only per insurer; numbers only where established; the NHIS office only on NHIS", () => {
  expect(insurers(base({ insurance: "NONE_YET" }))).toEqual([]);
  expect(insurers(now("12345678"))[0]).toEqual({ insurer: "NPS", status: undefined, mgmt_no: "12345678", established_on: "2026-09-01" });
  const code = { code: "B1", label: "종로지사", version: "1" };
  const rows = emptyWorkplace().rows.map((r) => ({ ...r, status: r.insurer === "EI" ? ("NOT_ESTABLISHED" as const) : ("ESTABLISHED" as const), mgmtNo: "12345678", establishedOn: "2026-09-01", code }));
  const per = insurers(base({ insurance: "PER_INSURER", rows }));
  expect(per.find((r) => r.insurer === "EI")).toEqual({ insurer: "EI", status: "NOT_ESTABLISHED", mgmt_no: null, established_on: null });
  expect(per.find((r) => r.insurer === "NHIS")).toMatchObject({ status: "ESTABLISHED", nhis_branch_office_code: "B1" });
  expect(per.find((r) => r.insurer === "NPS")).not.toHaveProperty("nhis_branch_office_code");
  expect(insurers(base({ insurance: "PER_INSURER", rows: rows.map((r) => ({ ...r, code: null })) })).some((r) => "nhis_branch_office_code" in r)).toBe(false);
});

test("the request trims what was typed, holds no certificate when later, and sends no empty contact", () => {
  expect(plan(base({ name: " 부산지점 ", email: " x-001@example.com ", phone: "010-1234-5678" }))).toMatchObject({ name: "부산지점", registration_id: null, sub_serial: null, same_address_as_registration: false, email: "x-001@example.com", phone: "+821012345678" });
  expect(plan(base({ name: " 부산지점 ", email: " a@b.example ", phone: "010-1234-5678" }))).toMatchObject({ name: "부산지점", registration_id: null, sub_serial: null, same_address_as_registration: false, email: "a@b.example", phone: "+821012345678" });
  expect(plan(base({ email: "  " }))).toMatchObject({ email: null, phone: null });
  expect(plan(base({ regMode: "NEW", address: null }))).toMatchObject({ registration_id: "r1", same_address_as_registration: true, address: null, opened_on: "2019-03-04" });
  expect(plan(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "0002", address: null }))).toMatchObject({ registration_id: "r1", sub_serial: "0002", address: null, opened_on: "2026-09-01" });
});

test("등록 대상 아님 (NOT_REQUIRED) requires statutory reason, and abstract workplace omits address", () => {
  const reason = { code: "REMOTE_TELEWORK", label: "주소 없는 원격 근무지 묶음", version: "2026-10-22" };
  // Without reason: required
  expect(workplaceProblems(base({ regMode: "NOT_REQUIRED", notRegisteredReason: null }), facts).notRegisteredReason).toBe("required");
  // With reason: valid
  expect(workplaceProblems(base({ regMode: "NOT_REQUIRED", notRegisteredReason: reason }), facts).notRegisteredReason).toBeUndefined();

  // Abstract workplace needs no address
  expect(workplaceProblems(base({ regMode: "NOT_REQUIRED", notRegisteredReason: reason, isAbstract: true, address: null }), facts).address).toBeUndefined();
  // Non-abstract NOT_REQUIRED without address needs address
  expect(workplaceProblems(base({ regMode: "NOT_REQUIRED", notRegisteredReason: reason, isAbstract: false, address: null }), facts).address).toBe("required");

  // Planned request reflects NOT_REQUIRED, reason code, abstract status, and null registration
  const plannedAbstract = plan(base({ regMode: "NOT_REQUIRED", notRegisteredReason: reason, isAbstract: true, address: null }));
  expect(plannedAbstract).toMatchObject({
    registration_id: null,
    reg_mode: "NOT_REQUIRED",
    not_registered_reason: { code: "REMOTE_TELEWORK", version: "2026-10-22" },
    is_abstract: true,
    address: null,
  });
});

test("abstract state is ignored after leaving NOT_REQUIRED mode", () => {
  const stale = base({ regMode: "LATER", isAbstract: true, address: null });
  expect(workplaceProblems(stale, facts).address).toBe("required");
  expect(plan(stale)).toMatchObject({ reg_mode: "LATER", is_abstract: false, address: null });

  expect(plan(base({ regMode: "UNIT_TAXATION_SUB", subSerial: "0001", isAbstract: true }))).toMatchObject({
    registration_id: "r1",
    is_abstract: false,
  });
});

// A blank opening date is left out of the request: during setup the server records it as not entered.
test("a blank opening date is not sent", () => {
  expect(planWorkplace(base({ openedOn: "" }), { corp: true, registrationId: null, headOffice: null }).opened_on).toBeUndefined();
  expect(planWorkplace(base({ openedOn: "2019-03-04" }), { corp: true, registrationId: null, headOffice: null }).opened_on).toBe("2019-03-04");
});

test("a typed address names its district (Hangul or romanized) or is refused in place, before anything is sent", () => {
  const typed = (road: string, district?: { code: string; label: string; version: string }) => base({ address: { road, zip: "46752", detail: "", verified: false, district } });
  expect(workplaceProblems(typed("Busan Gangseo-gu Noksan-ro 100"), facts)).toEqual({});
  expect(planWorkplace(typed("Busan Gangseo-gu Noksan-ro 100"), { corp: true, registrationId: null, headOffice: null }).address).toMatchObject({ si_nm: "Busan", sgg_nm: "Gangseo-gu" });
  expect(workplaceProblems(typed("Busan Noksan-ro 100"), facts)).toEqual({ address: "district" });
  expect(workplaceProblems(typed("Busan Noksan-ro 100"), { ...facts, showRequired: false })).toEqual({ address: "district" });
  expect(workplaceProblems(typed("Busan Noksan-ro 100", { code: "2644010100", label: "Busan Gangseo-gu Noksan-dong", version: "1" }), facts)).toEqual({});
});

test("changedRows: an edit names the insurers it changed, and an established one is not set back to numbers later", () => {
  const before = emptyWorkplace().rows.map((r) => (r.insurer === "NPS" ? { ...r, status: "ESTABLISHED" as const, mgmtNo: "12345678901", establishedOn: "2020-03-02" } : { ...r, status: "NOT_ESTABLISHED" as const }));
  const sent = (rows: InsuranceRow[], insurance: WorkplaceDraft["insurance"] = "PER_INSURER") => changedRows(before, { insurance, rows }).map((r) => insurerChange(before, r, "2027-01-01"));
  expect(sent(before)).toEqual([]);
  const number = before.map((r) => (r.insurer === "NPS" ? { ...r, mgmtNo: "12345678909" } : r));
  expect(sent(number)).toEqual([{ insurer: "NPS", status: "ESTABLISHED", mgmt_no: "12345678909" }]);
  // A number typed and then left behind by another status is no change.
  expect(sent(before.map((r) => (r.insurer === "EI" ? { ...r, mgmtNo: "12345678909" } : r)))).toEqual([]);
  expect(sent(before, "ALL_ESTABLISHED_NUMBERS_LATER").map((r) => r.insurer)).toEqual(["NHIS", "EI", "IACI"]);
  // Every choice of the edit names the status, so the server never keeps the old one beside a new number.
  expect(sent(number, "ALL_ESTABLISHED_NOW").every((r) => r.status === "ESTABLISHED")).toBe(true);
  expect(sent(before, "NONE_YET")).toEqual([{ insurer: "NPS", status: "NOT_ESTABLISHED" }]);
});

test("recordedRows: all four stand in the edit, and one that ended starts again without its number and date", () => {
  const row = (insurer: "NPS" | "EI", status: "ESTABLISHED" | "ENDED") => ({ insurer, status, version: 1, effective_from: "2026-01-01", before_first_record: false, mgmt_no: { value: "12345678901", display: "12345678901" }, established_on: "2020-03-02", unit_mode: "OWN" as const, main_workplace_id: null });
  expect(recordedRows([row("NPS", "ESTABLISHED"), row("EI", "ENDED")])).toEqual([
    { insurer: "NPS", status: "ESTABLISHED", mgmtNo: "12345678901", establishedOn: "2020-03-02", since: "2026-01-01" },
    { insurer: "NHIS", status: null, mgmtNo: "", establishedOn: "" },
    { insurer: "EI", status: null, mgmtNo: "", establishedOn: "", since: "2026-01-01" },
    { insurer: "IACI", status: null, mgmtNo: "", establishedOn: "" },
  ]);
  expect(recordedRows([])).toEqual(emptyWorkplace().rows);
});

// The form stands on the row in force today; the server fills what is left out from the row in force on the chosen day.
const onRecord = recordedRows([
  { insurer: "NPS", status: "ESTABLISHED", version: 2, effective_from: "2027-01-02", before_first_record: false, mgmt_no: { value: "12345678901", display: "" }, established_on: "2020-03-02", unit_mode: "OWN", main_workplace_id: null },
  { insurer: "NHIS", status: "ESTABLISHED_NUMBER_PENDING", version: 1, effective_from: "2026-12-28", before_first_record: false, mgmt_no: null, established_on: null, unit_mode: "OWN", main_workplace_id: null },
]);

test("a correction dated before the record it was read from names the whole row, and says until when it reaches", () => {
  const number = { ...onRecord[0]!, mgmtNo: "12345678909" };
  expect(insurerChange(onRecord, number, "2027-01-01")).toEqual({ insurer: "NPS", status: "ESTABLISHED", mgmt_no: "12345678909", established_on: "2020-03-02" });
  expect(insurerChange(onRecord, number, "2027-01-02")).toEqual({ insurer: "NPS", status: "ESTABLISHED", mgmt_no: "12345678909" });
  expect(reachesUntil([number, onRecord[1]!], "2027-01-01")).toBe("2027-01-02");
  expect(reachesUntil([number], "2027-01-02")).toBeUndefined();
});

test("a change on the day of a planned number names only what changed, never today's status", () => {
  const office = { ...onRecord[1]!, code: { code: "0202", version: "1", label: "Office" } as InsuranceRow["code"] };
  expect(insurerChange(onRecord, office, "2027-01-01")).toEqual({ insurer: "NHIS", nhis_branch_office_code: "0202" });
});

test("numbers later leaves alone an insurer whose number is planned by that day", () => {
  const planned = [{ insurer: "NHIS", status: "ESTABLISHED", effective_from: "2027-01-01" }] as unknown as InsuranceRelation[];
  const { rows } = emptyWorkplace();
  const later = (from: string) => changedRows(rows, { insurance: "ALL_ESTABLISHED_NUMBERS_LATER", rows }, from, planned).map((r) => r.insurer);
  expect(later("2027-01-01")).toEqual(["NPS", "EI", "IACI"]);
  expect(later("2026-12-31")).toEqual(["NPS", "NHIS", "EI", "IACI"]);
});
