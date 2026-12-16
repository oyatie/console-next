// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { refusalText } from "./present";

beforeAll(() => loadCatalog("ko"));

// A hire date the first placement cannot take says what to do, not a generic failure.
test.each([
  ["hire_date_after_first_placement_end", "empFix.hire.afterFirstPlacementEnd"],
  ["hire_date_overlaps_earlier_placement", "empFix.hire.overlapsEarlierPlacement"],
  ["hire_date_payroll_closed", "empFix.hire.payrollClosed"],
] as const)("the correction sheet words %s", (code, id) => {
  expect(refusalText(code)).toBe(t(id));
  expect(refusalText(code)).not.toBe(id);
});
