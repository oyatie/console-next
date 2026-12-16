// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { correctionFieldLabel, correctionValueText } from "./correction-ledger-format";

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
