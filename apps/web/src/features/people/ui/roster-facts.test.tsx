// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { RosterFacts } from "./roster-facts";
import { qualificationNames } from "../domain/roster-facts";
import type { Card } from "./use-card";
import type { Quick } from "./use-quick";

beforeAll(() => loadCatalog("ko"));

const recorded = {
  residence_status: "E-9",
  residence_statuses: [{ code: "E-9", label_ko: "Synthetic status label", label_en: "Non-professional employment" }],
  residence_end_date: "2027-02-20",
  first_hire_date: "2015-03-02",
  leave_base_date: "2016-01-01",
  leave_settlement_basis: "FISCAL_YEAR",
  work_arrangement: "ROTATION",
  qualifications: ["Forklift operator", "Electrician"],
  severance_interim_date: "2020-12-31",
} as unknown as NonNullable<Card["personal"]["data"]>;

function render(facts: NonNullable<Card["personal"]["data"]> | undefined, manage: boolean, save = vi.fn()) {
  const quick = { save, pending: null, conflictFor: () => undefined } as unknown as Quick;
  return renderToStaticMarkup(<RosterFacts at="2026-11-19T00:00:00Z" facts={facts} manage={manage} quick={quick} />);
}

test("each roster fact shows its label and its recorded value in words", () => {
  const html = render(recorded, false);
  for (const label of ["rosterFacts.residenceStatus", "rosterFacts.residenceEnd", "rosterFacts.firstHire", "rosterFacts.leaveBase", "rosterFacts.leaveBasis", "empCard.f.workForm", "rosterFacts.qualifications", "rosterFacts.severanceInterim"] as const) {
    expect(html).toContain(t(label));
  }
  expect(html).toContain("Synthetic status label · E-9");
  expect(html).toContain(fmtDate("2027-02-20"));
  expect(html).toContain(fmtDate("2015-03-02"));
  expect(html).toContain(fmtDate("2020-12-31"));
  expect(html).toContain(t("rosterFacts.leaveBasis.FISCAL_YEAR"));
  expect(html).toContain(t("attendancePatterns.kind.ROTATION"));
  expect(html).toContain("Forklift operator, Electrician");
});

test("an empty fact reads as none, and only an editor of the record gets the edit marks", () => {
  const empty = render({ residence_statuses: [] } as unknown as NonNullable<Card["personal"]["data"]>, true);
  expect(empty.split(t("empCard.none")).length - 1).toBe(7);
  const marks = (html: string) => html.split("data-k=\"inline\"").length - 1;
  expect(marks(empty)).toBe(7);
  expect(marks(render(recorded, false))).toBe(0);
  // The end date of a stay is asked for beside a recorded status, and stays in sight once it is recorded.
  expect(empty).not.toContain(t("rosterFacts.residenceEnd"));
  const bare = { residence_statuses: [], residence_end_date: "2027-02-20" } as unknown as NonNullable<Card["personal"]["data"]>;
  expect(render(bare, true)).toContain(fmtDate("2027-02-20"));
  expect(marks(render(recorded, true))).toBe(8);
});

test("qualification names split on commas and new lines, each kept once", () => {
  expect(qualificationNames(" Forklift operator,Electrician\n\nElectrician ")).toEqual(["Forklift operator", "Electrician"]);
  expect(qualificationNames(" , ")).toEqual([]);
});
