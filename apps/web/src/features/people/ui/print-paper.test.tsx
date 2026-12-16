// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { LifecycleEvent } from "../api";
import { PrintPaper } from "./print-paper";
import type { Card } from "./use-card";

vi.mock("../../../lib/pure/today", () => ({ todayKst: () => "2026-10-23" }));
beforeAll(() => loadCatalog("ko"));

test.each([
  ["TERMINATE", "APPLIED", "2026. 11. 01.", "퇴직"],
  ["TERMINATE", "SCHEDULED", "2026. 11. 01.", "퇴직 (예정)"],
  ["OFFBOARD", "APPLIED", "2026. 11. 01.", "OFFBOARD"],
  ["TRANSFER", "APPLIED", "2026. 10. 31.", "전보"],
  ["LEAVE_OF_ABSENCE", "APPLIED", "2026. 10. 31.", "휴직"],
] as const)("printed %s (%s) uses its actual application date", (event_type, state, date, action) => {
  const html = renderToStaticMarkup(<PrintPaper c={card({ id: "event", event_type, state, effective_date: "2026-10-31" } as LifecycleEvent)} parts={["events"]} at="2026-10-23T00:00:00Z" />);
  expect(html).toContain("적용일");
  expect(html).toContain(`<td>${date}</td><td>${action}</td>`);
  if (event_type === "TERMINATE" || event_type === "OFFBOARD") expect(html).not.toContain("2026. 10. 31.");
});

test("the printed record keeps the locale date form whatever day style the screen draws", () => {
  const screenStyle = i18n.dateStyle;
  i18n.dateStyle = () => "iso";
  try {
    expect(fmtDate("2026-10-31")).toBe("2026-10-31");
    const html = renderToStaticMarkup(<PrintPaper c={card({ id: "event", event_type: "TRANSFER", state: "APPLIED", effective_date: "2026-10-31" } as LifecycleEvent)} parts={["events"]} at="2026-10-23T00:00:00Z" />);
    expect(html).toContain("2026. 10. 23.");
    expect(html).toContain("<td>2020. 01. 02.</td>");
    expect(html).toContain("<td>2026. 10. 31.</td>");
    expect(html).not.toMatch(/\d{4}-\d{2}-\d{2}/);
  } finally {
    i18n.dateStyle = screenStyle;
  }
});

function card(event: LifecycleEvent) {
  return {
    e: { id: "person", name: "Test Person", hire_date: "2020-01-02" },
    d: { classification: {} }, place: { entity: "Test Co", path: [] }, title: () => undefined,
    events: { data: { items: [event] } }, register: {}, personal: {}, facts: {}, records: {},
  } as unknown as Card;
}

test("the printed record has a row each for the title, position kind and grade, with the grade never in the title's place", () => {
  const c = card({ id: "event", event_type: "TRANSFER", state: "APPLIED", effective_date: "2026-10-31" } as LifecycleEvent);
  Object.assign(c.e, { job_title_label: "Manager", position_kind_label: "Team Lead", grade_label: "G3", position: "Staff" });
  const html = renderToStaticMarkup(<PrintPaper c={c} parts={[]} at="2026-10-23T00:00:00Z" />);
  const row = (label: string) => new RegExp(`<th[^>]*>${label}</th><td[^>]*>([^<]*)</td>`).exec(html)?.[1];
  expect([row(t("enum.jobTitleKind.TITLE")), row(t("enum.jobTitleKind.POSITION")), row(t("enum.jobTitleKind.GRADE"))]).toEqual(["Manager", "Team Lead", "G3"]);
  // With a grade alone, the title row is blank (the paper's dash) rather than showing the grade.
  Object.assign(c.e, { job_title_label: null, position_kind_label: null });
  const alone = renderToStaticMarkup(<PrintPaper c={c} parts={[]} at="2026-10-23T00:00:00Z" />);
  expect(new RegExp(`<th[^>]*>${t("enum.jobTitleKind.TITLE")}</th><td[^>]*>([^<]*)</td>`).exec(alone)?.[1]).toBe("—");
});
