// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup as html } from "react-dom/server";
import { afterAll, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import type { CloseJob, ClosePlanView } from "../../../reference/close/api";
import { CloseJobPanel } from "./close-job";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, search, children, ...props }: { to: string; search?: object; children: ReactNode }) => <span {...props} data-to={`${to}?${JSON.stringify(search)}`}>{children}</span>,
}));
const unlocks = vi.hoisted(() => ({ allowed: true }));
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => (feature: string, scope: string) => unlocks.allowed && feature === "period_lock_manage" && scope === "tenant" }));
beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  vi.useFakeTimers({ toFake: ["Date"] });
});
afterAll(() => void vi.useRealTimers());
beforeEach(() => {
  unlocks.allowed = true;
  vi.setSystemTime("2026-12-31T03:00:00Z");
});

const view = { people: [{ employee_id: "p1", name: "Kim" }], units: [] } as unknown as ClosePlanView;
const failed = (failure: object) => html(<CloseJobPanel view={view} job={{ state: "FAILED", closed_on: "2026-12-31", lines: [], failure } as unknown as CloseJob} />);
const locked = (domain: string, lock_id: string) => ({ code: "period_locked", domain, lock_id, period_start: "2026-12-01", period_end: "2026-12-31" });
const people = (count: number) => t("workplace.close.job.failure", { count });

test("a locked period is told once, as the period and the way to unlock it, not as people", () => {
  const page = failed({ code: "close_plan_refused", refusals: [locked("payroll", "l1"), locked("accounting", "l2")] });
  expect(page.match(/<li>/g)).toHaveLength(1);
  expect(page).toContain("Payroll December 2026, Accounting December 2026: locked · unlock, or choose another closing date");
  expect(page.match(/target="_blank"[^>]*>Unlock/g)).toHaveLength(2);
  expect(page).toContain("l1");
  expect(page).not.toContain(people(0));
  expect(page).not.toContain(people(2));
  expect(page).toContain("Nothing changed. Plan again.");
});

test("after the closing day only another date helps, so nobody is sent to unlock", () => {
  vi.setSystemTime("2026-12-31T15:00:00Z");
  const page = failed({ code: "close_plan_refused", refusals: [locked("payroll", "l1")] });
  expect(page).toContain("Payroll December 2026: was locked · choose another closing date");
  expect(page).toContain("Nothing changed. Plan again.");
  expect(page).not.toMatch(/unlock/i);
});

test("who may not unlock a period reads who can, and gets no link", () => {
  unlocks.allowed = false;
  const page = failed({ code: "close_plan_refused", refusals: [locked("payroll", "l1")] });
  expect(page).toContain("Payroll December 2026: locked · a period lock manager can unlock, or choose another closing date");
  expect(page).not.toContain("l1");
});

test("whoever else could not go is still named beside a locked period", () => {
  const page = failed({ code: "close_plan_refused", refusals: [{ employee_id: "p1", code: "assignment_after_move" }, locked("payroll", "l1")] });
  expect(page).toContain("Payroll December 2026: locked");
  expect(page).toContain(people(1));
  expect(page.match(/<li>Kim:/g)).toHaveLength(1);
});

test("a failure that is about nobody gives its reason, never a plan for nobody", () => {
  for (const refusals of [null, [{ fields: [], remedy: "none" }]]) {
    const page = failed({ code: "workplace_not_open", refusals });
    expect(page).toContain("workplace_not_open");
    expect(page).toContain("Nothing changed. Plan again.");
    expect(page).not.toContain(people(0));
    expect(page).not.toContain(people(1));
  }
});
