// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup as html } from "react-dom/server";
import { afterAll, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import type { CloseJob, ClosePlanView } from "../../../reference/close/api";
import { CloseJobPanel, Refused } from "./close-job";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, search, params, children, ...props }: { to: string; search?: object; params?: object; children: ReactNode }) => <span {...props} data-to={`${to}?${JSON.stringify(search ?? params)}`}>{children}</span>,
}));
const unlocks = vi.hoisted(() => ({ allowed: true }));
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<object>()),
  useQuery: () => ({ data: { is_ops: false, entries: [{ domain: "exceptions", level: "edit", enforcement: "ENFORCED", scope: { kind: unlocks.allowed ? "TENANT" : "WORKPLACE" } }] } }),
}));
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
const failed = (failure: object, lines: object[] = []) => html(<CloseJobPanel view={view} job={{ state: "FAILED", closed_on: "2026-12-31", lines, failure } as unknown as CloseJob} />);
const locked = (domain: string, lock_id: string) => ({ code: "period_locked", day: "2026-12-31", domain, lock_id, period_start: "2026-12-01", period_end: "2026-12-31" });
const people = (count: number) => t("workplace.close.job.failure", { count });
/** What the message says besides the refused lines: one fact each, after the plan's own counts. */
const facts = (page: string) => [...page.matchAll(/<(?:p|li|strong[^>]*)>([^<]+)</g)].map((m) => m[1]).slice(1);

test("a locked period is told once, as the period and the way to unlock it, not as people", () => {
  const page = failed({ code: "close_plan_refused", refusals: [locked("payroll", "l1"), locked("accounting", "l2")] });
  expect(page.match(/<li /g)).toHaveLength(1);
  expect(page).toContain("Payroll December 2026 (12/31/2026), Accounting December 2026 (12/31/2026): locked · unlock, or choose another closing date");
  expect(page.match(/target="_blank"[^>]*>Unlock/g)).toHaveLength(2);
  expect(page).toContain("l1");
  expect(page).not.toContain(people(0));
  expect(page).not.toContain(people(2));
  // The list gives the reason, so no sentence above it does.
  expect(facts(page)).toEqual(["Nothing changed. Plan again."]);
});

test("after the closing day only another date helps, so nobody is sent to unlock", () => {
  vi.setSystemTime("2026-12-31T15:00:00Z");
  const page = failed({ code: "close_plan_refused", refusals: [locked("payroll", "l1")] });
  expect(page).toContain("Payroll December 2026 (12/31/2026): was locked · choose another closing date");
  expect(page).toContain("Nothing changed. Plan again.");
  expect(page).not.toMatch(/unlock/i);
});

test("who may not unlock a period reads who can, and gets no link", () => {
  unlocks.allowed = false;
  const page = failed({ code: "close_plan_refused", refusals: [locked("payroll", "l1")] });
  expect(page).toContain("Payroll December 2026 (12/31/2026): locked · a period lock manager can unlock, or choose another closing date");
  expect(page).not.toContain("l1");
});

test("whoever else could not go is still named beside a locked period", () => {
  const page = failed({ code: "close_plan_refused", refusals: [{ employee_id: "p1", code: "assignment_after_move" }, locked("payroll", "l1")] });
  expect(page).toContain("Payroll December 2026 (12/31/2026): locked");
  expect(facts(page)).toEqual([people(1), "Nothing changed. Plan again."]);
  expect(page.match(/<li [^>]*>Kim:/g)).toHaveLength(1);
});

test("a failure that is about nobody gives its reason, never a plan for nobody", () => {
  for (const refusals of [null, [{ fields: [], remedy: "none" }]]) {
    const page = failed({ code: "org_unit_write_refused", refusals });
    expect(page).toContain("org_unit_write_refused");
    expect(page).toContain("Nothing changed. Plan again.");
    expect(page).not.toContain(people(0));
    expect(page).not.toContain(people(1));
  }
});

test("a last step refused for what is still there says what it is and what to do, not the code", () => {
  for (const [code, words] of [
    ["org_unit_has_members", "People are still at this workplace · transfer them or report their exit"],
    ["record_in_use", "People or departments are still at this workplace · transfer the people or report their exit, move or dissolve the departments"],
  ] as const) expect(facts(failed({ code, refusals: [{ fields: [], remedy: "move_people_first" }] }))).toEqual([words, "Nothing changed. Plan again."]);
});

test("a failed close with exits or group transfers says what stays, one fact a line, never that nothing changed", () => {
  const line = (action: string, done = false) => ({ action, done });
  const stays = (...lines: object[]) => facts(failed({ code: "org_unit_has_members", refusals: null }, [...lines, line("DISSOLVE")])).slice(1);
  // It had waited for the exits: the others were transferred, one with their department.
  expect(stays(line("TRANSFER", true), line("TRANSFER", true), line("MOVE", true), line("EXIT", true), line("EXIT")))
    .toEqual(["2 people were already transferred", "1 department was already moved", "2 exits of this plan stay as they are", "Plan the rest again."]);
  // Refused at once, or its last attempt rolled back: no line is done, yet the exit and the group transfer are recorded.
  expect(stays(line("TRANSFER"), line("MOVE"), line("EXIT"), line("GROUP_TRANSFER")))
    .toEqual(["No transfers were made", "1 exit of this plan stays as it is", "1 group transfer of this plan stays as it is", "Plan the rest again."]);
  expect(stays(line("GROUP_TRANSFER"))).toEqual(["1 group transfer of this plan stays as it is", "Plan the rest again."]);
  expect(stays(line("TRANSFER"), line("MOVE"))).toEqual(["Nothing changed. Plan again."]);
});

test("an exit from before the plan is named with its own day, and another closing date is not offered", () => {
  const refusals = [locked("payroll", "l1"), locked("accounting", "l2")].map((l) => ({ ...l, code: "exit_day_locked", employee_id: "p1", exit_case_id: "c1", day: "2026-12-20" }));
  let page = html(<Refused view={view} refusals={refusals} />);
  expect(page).toContain("Kim: their exit on 12/20/2026 falls in a locked period (Payroll December 2026, Accounting December 2026) · unlock, or cancel or reject that exit");
  expect(page.match(/<li /g)).toHaveLength(1);
  expect(page).toContain("Unlock Payroll December 2026");
  expect(page).toContain("Unlock Accounting December 2026");
  expect(page.match(/exits[^>]*c1/g)).toHaveLength(1);
  expect(page).not.toContain("closing date");
  expect(page).not.toContain("Nothing changed");
  unlocks.allowed = false;
  page = html(<Refused view={view} refusals={refusals} />);
  expect(page).toContain("a period lock manager can unlock, or you can cancel or reject that exit");
  expect(page).not.toContain("l1");
  expect(page).toMatch(/exits[^>]*c1/);
});

test("the reason and the unlock that answer a press are read out; what a page opens with is not", () => {
  const refusals = [locked("payroll", "l1")];
  expect(html(<Refused view={view} refusals={refusals} />)).toMatch(/^<div[^>]*role="status"[^>]*>.*locked · unlock.*Unlock Payroll December 2026.*<\/div>$/s);
  expect(failed({ code: "close_plan_refused", refusals })).toMatch(/<div class="[^"]*banner[^"]*" data-tone="danger" data-placement="inline">/);
});

test("each way out stands in the line that asks for it", () => {
  const page = failed({ code: "close_plan_refused", refusals: [{ employee_id: "p1", code: "assignment_after_move" }, locked("payroll", "l1")] });
  expect(page.match(/<li .*?<\/li>/g)!.map((line) => [line.includes("locked"), line.includes("l1")])).toEqual([[true, true], [false, false]]);
});

test("a refusal whose words stand in another catalog says them", () => {
  const page = failed({ code: "close_plan_refused", refusals: [{ employee_id: "p1", code: "lifecycle_schedule_conflict" }] });
  expect(page).toContain("Kim: Clashes with a scheduled action");
});
