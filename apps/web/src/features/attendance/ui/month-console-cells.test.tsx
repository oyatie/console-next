// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog } from "@console/i18n";
import type { GridRow } from "../api";
import { consoleCellContent } from "./month-console-cells";

beforeAll(() => loadCatalog("ko"));
type Cell = GridRow["cells"][number];
const html = (cell: Cell) => renderToStaticMarkup(<>{consoleCellContent(cell)}</>);
const declared = (work: number, overtime: number, marks: Cell["marks"], plan_kind: Cell["plan_kind"] = "WORK"): Cell =>
  ({ date: "2026-10-06", plan_kind, entry_kind: "DECLARED", declared: { work, overtime, holiday: 0, night: 0 }, recognised: work + overtime, unrecognised: 0, not_worked: 0, marks });

test("a day recorded as hours shows them as typed, and a missing schedule does not block it", () => {
  expect(html(declared(480, 0, []))).toBe("8h");
  expect(html(declared(480, 120, []))).toContain(">8h+2<");
  expect(html(declared(480, 120, ["UNAPPROVED_EXCESS"]))).toContain(">8h+2<");
  const unscheduled = html(declared(600, 0, ["NO_SCHEDULE", "UNAPPROVED_EXCESS"], "NO_SCHEDULE"));
  expect(unscheduled).toContain(">10h<");
  expect(unscheduled).not.toContain("blocking");
  expect(html({ ...declared(0, 0, ["NO_SCHEDULE"], "NO_SCHEDULE"), entry_kind: undefined, declared: undefined })).toContain("blocking");
});
