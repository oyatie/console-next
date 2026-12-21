// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtKrw, fmtMinutes } from "@console/i18n/format";
import { buildPanelBasicItems, buildPanelSummaryItems } from "./roster-console-panel-data";

type BasicOpts = Parameters<typeof buildPanelBasicItems>[0];
type SummaryOpts = Parameters<typeof buildPanelSummaryItems>[0];

beforeAll(() => loadCatalog("ko"));

const employee = { id: "emp-1", status: "ACTIVE", hire_date: "2024-03-04", leave_remaining: null } as unknown as BasicOpts["e"];

test("the record pane states no insurance enrolment the server did not send", () => {
  const items = buildPanelBasicItems({
    e: employee,
    c: { readable: true, register: { data: undefined }, personal: { data: undefined } } as unknown as BasicOpts["c"],
    who: "",
    today: "2026-11-24",
  });
  // A hire date says nothing about enrolment in the four insurances, so the pane has no section built from it.
  expect(Object.keys(items).sort()).toEqual(["employmentItems", "personalItems"]);
});

test("the record pane names the worksite a worksite, not a work pattern", () => {
  const { employmentItems } = buildPanelBasicItems({
    e: { ...employee, worksite_name: "Synthetic plant" } as BasicOpts["e"],
    c: { readable: true, register: { data: undefined }, personal: { data: undefined } } as unknown as BasicOpts["c"],
    who: "",
    today: "2026-11-24",
  });
  const row = employmentItems.find(item => item.value === "Synthetic plant");
  expect(row?.label).toBe(t("people.panel.worksite"));
});

test("the month summary counts no absence as leave and shows no pay before tax as net pay", () => {
  const attMonth = {
    days: [
      { recognition: { recognised: 480 }, marks: [] },
      { recognition: { recognised: 0 }, marks: ["ABSENT"] },
      { recognition: { recognised: 0 }, marks: ["ABSENT"] },
    ],
    totals: { approved: 100 },
  } as unknown as SummaryOpts["attMonth"];
  const payDraft = { gross_won: 3_000_000, total_employee_insurance_won: 300_000, remainder_after_insurance_won: 2_700_000 } as unknown as SummaryOpts["payDraft"];
  const items = buildPanelSummaryItems({ e: employee as SummaryOpts["e"], month: "2026-10", monthNum: 10, payDate: "2026-11-25", attMonth, payDraft });
  // 100 approved minutes read as 1 h 40 min, not a rounded 1.7 h.
  expect(items.find(item => item.key === "att")?.value).toBe(t("people.panel.summary.attDetail", { work: 1, ot: fmtMinutes(100) }));
  const pay = String(items.find(item => item.key === "pay")?.value);
  expect(pay).toBe(t("people.panel.summary.payDetail", { gross: fmtKrw("3000000"), ded: fmtKrw("300000") }));
  expect(pay).not.toContain(fmtKrw("2700000"));
});

test("the record pane gives the title, position kind and grade a row each, and none for what is not recorded", () => {
  const rowsFor = (labels: object) => buildPanelBasicItems({
    e: { ...employee, ...labels } as BasicOpts["e"],
    c: { readable: true, register: { data: undefined }, personal: { data: undefined } } as unknown as BasicOpts["c"],
    who: "",
    today: "2026-11-24",
  }).employmentItems.filter(item => item.key.startsWith("title:")).map(item => [item.label, item.value]);
  expect(rowsFor({ job_title_label: "Manager", position_kind_label: "Team Lead", grade_label: "G3" })).toEqual([
    [t("enum.jobTitleKind.TITLE"), "Manager"], [t("enum.jobTitleKind.POSITION"), "Team Lead"], [t("enum.jobTitleKind.GRADE"), "G3"],
  ]);
  // Both a grade and a title: the grade no longer hides the title.
  expect(rowsFor({ job_title_label: "Manager", grade_label: "G3" }).map(([label]) => label)).toEqual([t("enum.jobTitleKind.TITLE"), t("enum.jobTitleKind.GRADE")]);
  expect(rowsFor({ position_kind_label: "Team Lead" })).toEqual([[t("enum.jobTitleKind.POSITION"), "Team Lead"]]);
});

test("the month summary shows leave left as the exact days the server holds", () => {
  const items = buildPanelSummaryItems({ e: { ...employee, leave_remaining: "15.000000" } as SummaryOpts["e"], month: "2026-10", monthNum: 10, payDate: "2026-11-25" });
  expect(items.find(item => item.key === "leave")?.value).toBe(t("people.field.leaveLeft", { days: "15" }));
});
