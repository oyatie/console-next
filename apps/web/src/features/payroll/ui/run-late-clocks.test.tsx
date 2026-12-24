// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { PayrollRunDetail } from "../domain/run-register";
import type { ConfirmAll } from "./confirm-all";
import { RunLifecyclePane } from "./run-lifecycle-pane";

const seen = vi.hoisted(() => ({ reads: new Map<string, unknown>(), shown: [] as Parameters<typeof ConfirmAll>[0][], sent: [] as unknown[] }));
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (await import("../../../lib/read-test-helpers")).answerReads(seen.reads),
}));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
vi.mock("../../../lib/react/command", () => ({ useCommand: ({ run }: { run: (body: unknown) => unknown }) => ({ isPending: false, error: null, mutate: run }) }));
vi.mock("../api", async (original) => ({ ...(await original<typeof import("../api")>()), confirmPayrollExceptions: (...args: unknown[]) => seen.sent.push(args) }));
vi.mock("./confirm-all", async (original) => {
  const { ConfirmAll: Real } = await original<typeof import("./confirm-all")>();
  return { ConfirmAll: (props: Parameters<typeof ConfirmAll>[0]) => { seen.shown.push(props); return <Real {...props} />; } };
});
beforeAll(() => loadCatalog("en"));

const detail = { run: { id: "run-1", status: "CALCULATED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
const asked = (id: string, days: unknown[]) => ({ id, employee_id: id, employee_display_name: id, kind: "RETRO_ADJUSTMENT", severity: "warn", status: "OPEN", summary_ko: "", detail: { late_clock_days: days }, linked_refs: [] });
const day = (work_date: string, in_minutes: number | null, out_minutes: number | null, owed: boolean) => ({ work_date, in_minutes, out_minutes, owed });
const pane = (items: unknown[], people: number) => {
  const settled = { kind: "RETRO_ADJUSTMENT", people, days: 3, won: 50_000 };
  seen.reads.set("/api/v1/payroll/runs/{id}/exceptions", { items, total: items.length, open: items.length, limit: 50, offset: 0, confirm_all: [settled] });
  return { settled, html: renderToStaticMarkup(<RunLifecyclePane tab="exceptions" detail={detail} />) };
};

test("the days clocked after the close are listed, and one press confirms everyone who needs no amount as counted", () => {
  const { settled, html } = pane([
    asked("Kim", [day("2026-12-28", 540, 1080, false), day("2026-12-29", 1320, null, true)]),
    asked("Lee", []),
  ], 2);
  expect(html).toContain("09:00–18:00");
  expect(html).toContain(` · 22:00 · ${t("attendanceRecords.mark.MISSING_OUT")} · ${t("payrollRun.exceptions.lateOwed")}`);
  expect(html.split(t("payrollRun.exceptions.lateOwed"))).toHaveLength(2);
  expect(html).toContain(t("payrollRun.exceptions.lateRecorded"));
  expect(html).toContain(`2 people, 3 days · ${t("payroll.employee.won", { amount: "50,000" })}`);
  seen.shown[0]!.onConfirm();
  expect(seen.sent).toEqual([["run-1", settled]]);
});

test("one person's question is confirmed on its own card", () => {
  expect(pane([asked("Kim", [day("2026-12-28", 540, 1080, false)])], 1).html).not.toContain(t("payrollRun.exceptions.confirmAll"));
});
