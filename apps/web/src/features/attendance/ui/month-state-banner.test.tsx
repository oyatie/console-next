// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog } from "@console/i18n";
import { pageState } from "../domain/month-state";
import { MonthStateBanner } from "./month-state-banner";

beforeAll(() => loadCatalog("ko"));

test("an open month says nothing once HR has kept every record it was asked about", () => {
  const summary = { scheduled_days: 23, weekday_holidays: 0, recognised_minutes: 0, outside_minutes: 0, unapproved_minutes: 0, blocking_count: 0, decision_count: 0, issue_people_count: 0, overtime_people_count: 0, clock_difference_people: 0, clock_difference_days: 0, clock_difference_as_scheduled_days: 0, clock_difference_unpaid_minutes: 180 };
  expect(renderToStaticMarkup(<MonthStateBanner state={pageState([])} month="2026-12" summary={summary} />)).toBe("");
});
