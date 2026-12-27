// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtKrw } from "@console/i18n/format";
import { PAY_UNIT, label } from "../../../lib/labels";
import { correctionChange, correctionFieldLabel, correctionValueText } from "./correction-ledger-format";

beforeAll(() => loadCatalog("ko"));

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
