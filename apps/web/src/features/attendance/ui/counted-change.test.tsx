// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { CountedChange } from "./counted-change";

beforeAll(() => loadCatalog("ko"));

const day = (worked: number, overtime: number, night: number) => ({ scheduled_minutes: 480, actual_worked_minutes: worked, overtime_minutes: overtime, night_minutes: night, holiday_minutes: 0, variance_minutes: worked - 480, source_provenance: "MANUAL" });
const show = (before: ReturnType<typeof day> | undefined, after: ReturnType<typeof day> | undefined) => renderToStaticMarkup(<CountedChange before={before} after={after} />);
const lower = () => t("attendanceRecords.correct.lowerNeedsEvidence");

test("a correction that costs only night minutes shows them and asks for its evidence", () => {
  const html = show(day(420, 0, 240), day(420, 0, 210));
  expect(html).toContain(`${t("attendance.hours.bucket.night")} 4:00 → 3:30`);
  expect(html).not.toContain(t("attendance.hours.total.worked"));
  expect(html).toContain(lower());
});

test("a correction that adds minutes shows them without a warning, and one that changes nothing says nothing", () => {
  const html = show(day(480, 0, 0), day(510, 30, 0));
  expect(html).toContain(`${t("attendance.hours.total.worked")} 8:00 → 8:30 · ${t("attendance.hours.bucket.overtime")} 0:00 → 0:30`);
  expect(html).not.toContain(lower());
  expect(show(day(480, 0, 0), day(480, 0, 0))).toBe("");
  expect(show(day(480, 0, 0), undefined)).toBe("");
});
