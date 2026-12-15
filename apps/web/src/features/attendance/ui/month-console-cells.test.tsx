// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { GridRow } from "../api";
import { consoleCellContent } from "./month-console-cells";

beforeAll(() => loadCatalog("ko"));

const cell = (over: Partial<GridRow["cells"][number]>): GridRow["cells"][number] =>
  ({ date: "2026-10-13", plan_kind: "WORK", recognised: 0, unrecognised: 0, not_worked: 0, ...over });

test("a work day of approved annual leave shows the leave badge the month board draws", () => {
  const html = renderToStaticMarkup(<>{consoleCellContent(cell({ off_work: "ANNUAL_LEAVE" }))}</>);
  expect(html).toContain('data-badge="annual"');
  expect(html).toContain(`>${t("attendanceRecords.cell.ANNUAL_LEAVE")}<`);
});

test("a day of a leave of absence stays blank, as the board draws no mark for it", () => {
  expect(consoleCellContent(cell({ off_work: "LEAVE_OF_ABSENCE" }))).toBeNull();
});
