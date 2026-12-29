// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { reasonCodesQuery } from "../../../lib/reason-codes";
import { RunConsole } from "./run-console";

const page = vi.hoisted(() => ({ current: {} as Record<string, unknown> }));
vi.mock("./use-run-console", () => ({ useRunConsole: () => page.current }));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: unknown }) => <b>{children as never}</b>, useNavigate: () => () => {}, useRouter: () => undefined,
}));

const run = { id: "run-1", status: "REJECTED", attribution_month: "2026-12" };
const show = (detail: Record<string, unknown>, client = new QueryClient()) => {
  const effectiveDetail = { run, lines_total: 0, exceptions_open: 0, calculation: null, source_summary: {}, ...detail };
  page.current = {
    q: { data: effectiveDetail, isPending: false, isSuccess: true, error: null }, routeDetail: effectiveDetail, effectiveDetail, effectiveRun: effectiveDetail.run,
    pagination: { rangeFrom: 0, rangeTo: 0, showBar: false }, lines: [], visibleLines: [], filter: "all", findQuery: "", debouncedQ: "",
    attentionCount: 0, runHeadcount: 19, scopeState: "ready", checkedIds: new Set(),
  };
  return renderToStaticMarkup(<QueryClientProvider client={client}><RunConsole id="run-1" /></QueryClientProvider>).replace(/<[^>]+>/g, "|");
};
const rejection = { decision: "REJECTED", decided_by_name: "Kwon Approver", decided_at: "2027-01-05T05:20:00Z", reason_code: "INSUFFICIENT_BASIS", comment: "Settle the overtime first" };

beforeEach(() => loadCatalog("en"));

test.each(["ko", "en"] as const)("a run sent back says who did it, when and why, in %s", async (locale) => {
  await loadCatalog(locale);
  const text = show({ rejection });
  expect(text).toContain(`|${t("payroll.run.REJECTED")}|`);
  expect(text).toContain(`|Kwon Approver · ${fmtDateTime(rejection.decided_at)} · ${t("reason.org_change_reject.INSUFFICIENT_BASIS")} · Settle the overtime first|`);
  expect(text).not.toContain("INSUFFICIENT_BASIS");
});

test("a run returned for more says so, and one taken back to calculation still says why", () => {
  const text = show({ run: { ...run, status: "CALCULATED" }, rejection: { ...rejection, decision: "RETURNED", reason_code: "ADD_EVIDENCE", comment: null } });
  expect(text).toContain(`|${t("approvals.status.returned")}|`);
  expect(text).toContain(`${fmtDateTime(rejection.decided_at)} · ${t("reason.approval_return.ADD_EVIDENCE")}|`);
});

test("a reason of the company's own reads by its label once the list is there, and never by its code", async () => {
  const code = "T_0123456789ABCDEF0123456789ABCDEF";
  const own = { ...rejection, reason_code: code };
  expect(show({ rejection: own })).toContain(`${fmtDateTime(rejection.decided_at)} · Settle the overtime first|`);
  const client = new QueryClient();
  const entry = { code, system: false, active: true, label_ko: "Site not closed", requires_note: false };
  await client.fetchQuery({ ...reasonCodesQuery("org_change_reject"), queryFn: async () => ({ domain: "org_change_reject", items: [entry] }) as never });
  expect(show({ rejection: own }, client)).toContain("Site not closed · Settle the overtime first|");
});

test("a run nobody sent back has no such line", () => {
  expect(show({ rejection: null })).not.toContain(t("payroll.run.REJECTED"));
});
