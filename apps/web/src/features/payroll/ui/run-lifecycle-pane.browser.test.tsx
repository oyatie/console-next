// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect as dom } from "@playwright/test";
import { renderToStaticMarkup } from "react-dom/server";
import { afterAll, beforeAll, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { chromium, type Browser, type Page } from "../../../lib/browser-test";
import type { PayrollRunDetail } from "../domain/run-register";
import { RunLifecyclePane } from "./run-lifecycle-pane";

const reads = vi.hoisted(() => new Map<string, unknown>());
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (await import("../../../lib/read-test-helpers")).answerReads(reads),
}));

let browser: Browser;
let page: Page;
beforeAll(async () => { await loadCatalog("en"); browser = await chromium.launch(); page = await browser.newPage(); }, 60_000);
afterAll(async () => { await browser?.close(); });

const check = (key: string, note: string | null) => ({ key, label_ko: key, ok: true, warn: note !== null, note, blocking_refs: [] });

test("the close check says what each coded note means, beside its own check", async () => {
  reads.set("/api/v1/payroll/runs/{id}/close-preflight", {
    can_close: true,
    checks: [
      check("attendance_material", "snapshot_pending:2026-05,2026-06"),
      check("period_lock", "pay_group_lock_at_close"),
      check("pending_leave", null),
      check("workplace_attendance_close", "unclosed_workplaces:2:2026-06"),
    ],
  });
  const detail = { run: { id: "run-1", status: "STAGED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
  await page.setContent(renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="preflight" detail={detail} /></QueryClientProvider>,
  ));
  const value = (label: string) => page.locator("dt", { hasText: label }).locator("xpath=following-sibling::dd[1]");
  await dom(value("attendance_material")).toContainText(t("payrollRun.preflight.snapshotPending", { months: "2026-05, 2026-06" }));
  await dom(value(t("attendance.close.periodLock"))).toContainText(t("payrollRun.preflight.payGroupLock"));
  await dom(value(t("payroll.preflight.workplaceClose"))).toContainText(t("payrollRun.preflight.unclosedWorkplaces", { count: 2, months: "2026-06" }));
  await dom(value("pending_leave")).toHaveText(t("enum.checklistState.DONE"));
});
