// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtKrw } from "@console/i18n/format";
import { ID_TYPE, PAY_UNIT, label } from "../../../lib/labels";
import { correctionChange, correctionFieldLabel, correctionValueText } from "./correction-ledger-format";

beforeAll(() => loadCatalog("ko"));

const rust = (path: string) => readFileSync(`backend/crates/hr/${path}`, "utf8");
/** Every field of the server's one table a request may ask to change; the rest it refuses with the path that changes them. */
const requestable = [...rust("domain/src/corrections/mod.rs").match(/CORRECTABLE_FIELDS[^=]+= \[([^]*?)\n\];/)![1]!
  .matchAll(/"([a-z_]+)",\s*CorrectionRoute::(\w+)/g)].filter(([, , route]) => route !== "Unavailable").map(([, field]) => field!);
/** What an employee may ask to change about themselves. */
const own = [...rust("adapter-postgres/src/me_profile/mod.rs").matchAll(/Self::\w+ => "([a-z_]+)"/g)].map(([, field]) => field!);

test.each(["ko", "en"] as const)("%s: every field a request may change has a name for whoever decides it", async locale => {
  expect(requestable.length).toBeGreaterThan(30);
  expect(own).toContain("address");
  await loadCatalog(locale);
  i18n.set(locale);
  try {
    // The account's flag is refused: the account itself is entered or confirmed instead.
    for (const field of new Set([...requestable, ...own.filter(x => x !== "bank_account_registered")])) expect(correctionFieldLabel(field), field).not.toBe(field);
  } finally { i18n.set("ko"); }
});

test("what is kept as a list, a code or an upload reads in words", () => {
  const address = { source: "MANUAL_UNVERIFIED", road_addr_part1: "2 Second Road", detail: "3F", si_nm: "Seoul", sgg_nm: "Gangnam-gu" };
  expect(correctionValueText("address", address)).toBe("2 Second Road 3F");
  expect(correctionValueText("careers", [{ employer_name: "Synthetic Co", from: "2020-01", to: "2021-02" }, { employer_name: "Other Co", from: "2022-01" }]))
    .toBe("Synthetic Co 2020-01 ~ 2021-02, Other Co 2022-01");
  expect(correctionValueText("careers", []), "no earlier job is an answer, not a gap").toBe(t("empCard.none"));
  expect(correctionValueText("birth_date", "••••-••-••"), "a masked date is not a missing one").toBe("••••-••-••");
  expect(correctionValueText("emergency_contacts", [{ relation: "SPOUSE", name: "Contact", phone: "+821011110001" }]))
    .toBe(`${t("empCard.relation.SPOUSE")} Contact 010-1111-0001`);
  expect(correctionValueText("photo", "00000000-0000-4000-8000-000000000001")).toBe(t("empCard.photo.on"));
  expect(correctionValueText("exit_reason", "CONTRACT_END")).toBe(t("reason.exit_reason.CONTRACT_END"));
  expect(correctionValueText("id_type", "ARC")).toBe(label(ID_TYPE, "ARC"));
});

test("the roster facts read in the ledger by their labels and their values in words", () => {
  expect(correctionFieldLabel("residence_status")).toBe(t("rosterFacts.residenceStatus"));
  expect(correctionFieldLabel("severance_interim_date")).toBe(t("rosterFacts.severanceInterim"));
  expect(correctionValueText("first_hire_date", "2015-03-02")).toBe(fmtDate("2015-03-02"));
  expect(correctionValueText("leave_settlement_basis", "FISCAL_YEAR")).toBe(t("rosterFacts.leaveBasis.FISCAL_YEAR"));
  expect(correctionValueText("work_arrangement", "ROTATION")).toBe(t("attendancePatterns.kind.ROTATION"));
  expect(correctionValueText("qualifications", ["Forklift operator", "Electrician"])).toBe("Forklift operator, Electrician");
  expect(correctionValueText("residence_status", "E-9")).toBe("E-9");
});

test("a pay change the reader may not see keeps its row and says which right shows it", () => {
  for (const field of ["base_pay", "pay_unit"]) expect(correctionChange({ field, before: null, after: null })).toBe(t("facts.pay.withheld"));
  expect(correctionChange({ field: "base_pay", before: null, after: "3100000" })).toBe(t("empCard.spine.arrow", { from: "—", to: fmtKrw("3100000") }));
  expect(correctionChange({ field: "job", before: null, after: null })).not.toBe(t("facts.pay.withheld"));
  expect(correctionFieldLabel("pay_unit")).toBe(t("facts.payUnit"));
  expect(correctionValueText("pay_unit", "MONTHLY")).toBe(label(PAY_UNIT, "MONTHLY"));
});
