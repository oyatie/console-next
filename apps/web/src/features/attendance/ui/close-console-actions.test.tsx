// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { AttendanceMonthCloseItem, ClosePreflight } from "../api";
import { leavePeriodText } from "../../../lib/leave-text";
import { closeCheckDetail, closeCheckLabel } from "../present";
import { CloseConsoleActions } from "./close-console-actions";

beforeAll(() => loadCatalog("ko"));

const preflight: ClosePreflight = {
  month: "2026-10-01",
  branch_scope: "org",
  can_close: false,
  checks: [
    { key: "open_exceptions", ok: true, note: "0" },
    { key: "pending_leave", ok: true, warn: true, note: "2" },
    { key: "not_already_closed", ok: true },
    { key: "blocking_marks", ok: false, note: "3", mark: "NO_RECORD" },
    { key: "blocking_marks", ok: false, note: "22", mark: "NO_SCHEDULE" },
  ],
  undecided_leave: [
    { name: "Kim", start_date: "2026-10-06", end_date: "2026-10-07" },
    { name: "Lee", start_date: "2026-10-30", end_date: "2026-11-02" },
  ],
};

test("the preflight lists each check as a row: its label, the line under it and its state", () => {
  const html = renderToStaticMarkup(
    <CloseConsoleActions
      row={{ closed: false } as AttendanceMonthCloseItem}
      activePreflight={preflight}
      preflightError={null}
      preflightPending={false}
      onRunPreflight={() => {}}
      onOpenConfirm={() => {}}
      onOpenAmend={() => {}}
    />,
  );
  const list = new RegExp(`<ul[^>]*aria-label="${t("attendance.close.preflightTitle")}"[^>]*>(.*?)</ul>`, "s").exec(html)?.[1];
  expect(list, html).toBeDefined();
  expect(list!.split("<li ").length - 1).toBe(preflight.checks.length);
  for (const check of preflight.checks) {
    expect(list).toContain(closeCheckLabel(check));
    expect(list).toContain(closeCheckDetail(check)!);
  }
  expect(list).toContain(`data-tone="warn"`);
  expect(list).toContain(t("attendance.close.warningChip"));
  expect(list!.split(t("attendance.close.blockerChip")).length - 1).toBe(2);
  for (const leave of preflight.undecided_leave!) {
    expect(list).toContain(leave.name);
    expect(list).toContain(leavePeriodText(leave));
  }
});
