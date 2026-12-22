// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { PayrollRunDetail } from "../domain/run-register";
import { LockRunPeriod } from "./run-period-lock";

const state = vi.hoisted(() => ({ error: null as unknown }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: state.error, mutate: vi.fn() }) }));
vi.mock("../../../lib/react/command-error", () => ({ CommandError: () => null }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-to={to}>{children}</span> }));
beforeAll(() => loadCatalog("ko"));

const run = { pay_group_id: "pg", period_start: "2026-10-01", period_end: "2026-10-31" } as PayrollRunDetail["run"];
const check = { note: "period_uncovered:2026-09-26:2026-10-25" };

// A refused one-press lock (its reason switched off, or a lock already covering part of the period) never dead-ends: the
// full lock form is offered beside the reason.
test("a refused lock offers the period lock form; an unrefused one does not", () => {
  expect(renderToStaticMarkup(<LockRunPeriod run={run} check={check} />)).not.toContain("/people/period-locks");
  state.error = new Error("refused");
  const html = renderToStaticMarkup(<LockRunPeriod run={run} check={check} />);
  expect(html).toContain('data-to="/people/period-locks"');
  expect(html).toContain(t("periodLocks.title"));
});

// The lock press needs the days the check found unlocked; a check that names none offers no press.
test("no lock is offered without the unlocked days", () => {
  state.error = null;
  expect(renderToStaticMarkup(<LockRunPeriod run={run} check={{ note: null }} />)).toBe("");
});
