// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { readIdentity } from "../../../lib/query";
import { ApiError } from "../api";
import { PayslipPage } from "./payslip-page";

type MockPayslipState = {
  experience: "console" | "baseline";
  search: { doc?: string; month?: string };
  listData?: unknown;
  listError?: unknown;
  detailData?: unknown;
  detailError?: unknown;
  detailPending?: boolean;
  detailIsPlaceholderData?: boolean;
};

const mockState = vi.hoisted((): MockPayslipState => ({
  experience: "console",
  search: {},
  listData: { items: [], next_cursor: null },
}));

const qRes = (patch: Record<string, unknown>) => ({
  data: undefined,
  isPending: false,
  isFetching: false,
  isError: false,
  isSuccess: false,
  error: null,
  dataUpdatedAt: 0,
  refetch: () => Promise.resolve(),
  ...patch,
});

function resolveMockQuery(options: Parameters<typeof readIdentity>[0] & { enabled?: boolean }) {
  const path = String((JSON.parse(readIdentity(options)) as [string])[0]);
  if (options.enabled === false) return qRes({ isPending: true });
  if (path === "/api/v1/me/inbox-docs") {
    return mockState.listError
      ? qRes({ isError: true, error: mockState.listError })
      : qRes({ data: mockState.listData, isSuccess: true, dataUpdatedAt: 1 });
  }
  if (path === "/api/v1/me/inbox-docs/{id}") {
    if (mockState.detailPending) {
      return qRes({
        data: mockState.detailData,
        isPending: !mockState.detailData,
        isFetching: true,
        isPlaceholderData: Boolean(mockState.detailIsPlaceholderData),
      });
    }
    if (mockState.detailError) {
      return qRes({
        data: mockState.detailData,
        isError: true,
        error: mockState.detailError,
        dataUpdatedAt: mockState.detailData ? 1 : 0,
      });
    }
    return qRes({
      data: mockState.detailData,
      isSuccess: true,
      isPlaceholderData: Boolean(mockState.detailIsPlaceholderData),
      dataUpdatedAt: 1,
    });
  }
  return qRes({ isPending: true });
}

vi.mock("../../../experience/dom", () => ({ useActiveExperienceId: () => mockState.experience }));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => children,
  useNavigate: () => () => Promise.resolve(),
  useSearch: () => mockState.search,
}));
vi.mock("@tanstack/react-query", async original => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (options: Parameters<typeof readIdentity>[0] & { enabled?: boolean }) => resolveMockQuery(options),
}));

beforeAll(() => loadCatalog("ko"));

function renderPage(next: Partial<MockPayslipState>) {
  Object.assign(mockState, {
    experience: "console",
    search: {},
    listData: { items: [], next_cursor: null },
    listError: undefined,
    detailData: undefined,
    detailError: undefined,
    detailPending: false,
    detailIsPlaceholderData: false,
    ...next,
  });
  const client = new QueryClient();
  try {
    return renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <PayslipPage />
      </QueryClientProvider>,
    );
  } finally {
    client.clear();
  }
}

const sampleDoc = {
  id: "00000000-0000-4000-8950-000000002010",
  recipient_user_id: "00000000-0000-4000-8000-000000000587",
  kind: "payslip",
  title: "Statement 2026-10",
  locked: false,
  created_at: "2026-11-25T00:00:00Z",
  payslip_meta: { attribution_month: "2026-10", period_start: "2026-10-01", period_end: "2026-10-31", pay_date: "2026-11-25", gross_won: 3_567_000, net_won: 3_141_755 },
};

const sampleDetail = {
  ...sampleDoc,
  payload: {
    attribution_month: "2026-10",
    period_start: "2026-10-01",
    period_end: "2026-10-31",
    pay_date: "2026-11-25",
    work_days: 18,
    paid_holiday_days: 4,
    overtime_hours: 12,
    leave_used: 0,
    base_pay_won: 3_100_000,
    overtime_pay_won: 267_000,
    meal_allowance_won: 200_000,
    gross_won: 3_567_000,
    deductions: [{ code: "NATIONAL_PENSION", label_ko: "Pension", amount_won: 151_515 }],
    total_deductions_won: 425_245,
    net_won: 3_141_755,
  },
};

const savePdfButtonDisabled = (html: string) => {
  const buttonHtml = html.match(/<button\b[\s\S]*?<\/button>/g)?.find(tag => tag.includes(t("payslip.action.savePdf")));
  expect(buttonHtml).toBeDefined();
  return /\bdisabled\b/.test(buttonHtml!);
};

test("PayslipPage flags inconsistent earnings and blocks PDF export until the statement is corrected", () => {
  const listData = { items: [sampleDoc], next_cursor: null };
  const detailData = {
    ...sampleDetail,
    payload: {
      ...sampleDetail.payload,
      earning_items: [{ codes: ["untrusted"], bucket: "BASE", amount_won: 1 }],
    },
  };
  const warning = t("payslip.item.unreconciled");
  const html = renderPage({ listData, detailData });
  expect(html).toContain(warning);
  expect(html).toContain("3,567,000");
  expect(html).not.toContain("3,100,000");
  expect(html).not.toContain("untrusted");
  expect(savePdfButtonDisabled(html)).toBe(true);

  const denied = renderPage({ listData, detailData, detailError: new ApiError(403, "forbidden", "") });
  expect(denied).not.toContain(warning);
  expect(denied).not.toContain("3,567,000");
  expect(savePdfButtonDisabled(denied)).toBe(true);

  const legacy = renderPage({ listData, detailData: sampleDetail });
  expect(legacy).not.toContain(warning);
  expect(savePdfButtonDisabled(legacy)).toBe(false);
});

test("PayslipPage renders Console PhoneStatement with earnings, deductions, and work summary", () => {
  const consoleHtml = renderPage({ listData: { items: [sampleDoc], next_cursor: null }, detailData: sampleDetail });
  expect(consoleHtml).toContain('data-pattern="phone-statement"');
  expect(consoleHtml).toContain("3,141,755");
  expect(consoleHtml).toContain("3,567,000");
  expect(consoleHtml).toContain("425,245");
  expect(consoleHtml).toContain("3,100,000");
  expect(consoleHtml).toContain(t("payslip.action.savePdf"));
  expect(consoleHtml).toContain(t("payslip.action.past"));
  expect(consoleHtml).toContain("11-25");
});

test("PayslipPage labels a deduction computed from a provisional rate and no other", () => {
  const provisional = t("payslip.item.provisional");
  const plain = renderPage({ listData: { items: [sampleDoc], next_cursor: null }, detailData: sampleDetail });
  expect(plain).not.toContain(provisional);
  const html = renderPage({
    listData: { items: [sampleDoc], next_cursor: null },
    detailData: {
      ...sampleDetail,
      payload: {
        ...sampleDetail.payload,
        deductions: [
          { code: "NATIONAL_PENSION", amount_won: 150_000 },
          { code: "HEALTH_INSURANCE", amount_won: 107_850 },
        ],
        provisional_rate_codes: ["HEALTH_INSURANCE"],
      },
    },
  });
  expect(html.split(provisional)).toHaveLength(2);
  expect(html.indexOf(provisional)).toBeGreaterThan(html.indexOf(t("payslip.deduction.HEALTH_INSURANCE")));
});

test("PayslipPage renders empty, monthEmpty, 403 refusal, and 404 detail failure states cleanly", () => {
  const emptyHtml = renderPage({ listData: { items: [], next_cursor: null } });
  expect(emptyHtml).toContain(t("payslip.empty.title"));

  const monthEmptyHtml = renderPage({ search: { month: "2026-07" }, listData: { items: [sampleDoc], next_cursor: null } });
  expect(monthEmptyHtml).toContain(t("payslip.monthEmpty.title", { month: fmtMonth("2026-07") }));

  const deniedHtml = renderPage({ listError: new ApiError(403, "forbidden", "") });
  expect(deniedHtml).toContain(t("common.denied.title.plain"));

  const detailNotFoundHtml = renderPage({ listData: { items: [sampleDoc], next_cursor: null }, detailError: new ApiError(404, "not_found", "") });
  expect(detailNotFoundHtml).toContain(t("common.read.notFound.title"));
  expect(detailNotFoundHtml).toContain(t("payslip.action.past"));
});

test("PayslipPage rejects mismatched or placeholder detail payloads", () => {
  const septemberDoc = {
    ...sampleDoc,
    id: "00000000-0000-4000-8950-000000002009",
    title: "Statement 2026-09",
    payslip_meta: { ...sampleDoc.payslip_meta, attribution_month: "2026-09", period_start: "2026-09-01", period_end: "2026-09-30", pay_date: "2026-10-23", net_won: 2_908_474 },
  };

  const placeholderGuardHtml = renderPage({
    search: { doc: septemberDoc.id, month: "2026-09" },
    listData: { items: [sampleDoc, septemberDoc], next_cursor: null },
    detailData: sampleDetail,
    detailIsPlaceholderData: true,
  });
  expect(placeholderGuardHtml).toContain("10-23");
  expect(placeholderGuardHtml).not.toContain("3,141,755");
  expect(placeholderGuardHtml).not.toContain("11-25");

  const mismatchedIdHtml = renderPage({ search: { doc: septemberDoc.id, month: "2026-09" }, listData: { items: [sampleDoc, septemberDoc], next_cursor: null }, detailData: sampleDetail });
  expect(mismatchedIdHtml).toContain("10-23");
  expect(mismatchedIdHtml).not.toContain("3,141,755");
  expect(mismatchedIdHtml).toContain(t("payslip.detail.unavailable"));
});

test("PayslipPage Console detail loading and 503 states use compact hero layout without record ReadSkeleton", () => {
  const consoleLoadingHtml = renderPage({ listData: { items: [sampleDoc], next_cursor: null }, detailPending: true });
  expect(consoleLoadingHtml).toContain('data-bone="short"');
  expect(consoleLoadingHtml).toContain('data-bone="title"');
  expect(consoleLoadingHtml).not.toContain('data-read-layout="record"');

  const consoleFailedHtml = renderPage({ listData: { items: [sampleDoc], next_cursor: null }, detailError: new ApiError(503, "service_unavailable", "") });
  expect(consoleFailedHtml).toContain(t("common.loadFailed.title"));
  expect(consoleFailedHtml).toContain(t("common.retry"));
  expect(consoleFailedHtml).not.toContain('data-read-layout="record"');
});

test("PayslipPage preserves cached statement in stale 503 state while suppressing cached payload on 403/404", () => {
  const staleHtml = renderPage({
    listData: { items: [sampleDoc], next_cursor: null },
    detailData: sampleDetail,
    detailError: new ApiError(503, "service_unavailable", ""),
  });
  expect(staleHtml).toContain(t("common.read.stale"));
  expect(staleHtml).toContain("3,141,755");
  expect(staleHtml).toContain("3,567,000");
  expect(staleHtml).toContain("3,100,000");
  expect(staleHtml).toContain("425,245");
  expect(staleHtml).toContain("151,515");
  expect(staleHtml).not.toContain(t("payslip.detail.unavailable"));
  expect(savePdfButtonDisabled(staleHtml)).toBe(false);

  const deniedWithDataHtml = renderPage({ listData: { items: [sampleDoc], next_cursor: null }, detailData: sampleDetail, detailError: new ApiError(403, "forbidden", "") });
  expect(deniedWithDataHtml).toContain(t("common.denied.panel"));
  expect(deniedWithDataHtml).not.toContain("3,141,755");
  expect(deniedWithDataHtml).not.toContain("3,567,000");
  expect(deniedWithDataHtml).not.toContain("3,100,000");
  expect(savePdfButtonDisabled(deniedWithDataHtml)).toBe(true);

  const notFoundWithDataHtml = renderPage({ listData: { items: [sampleDoc], next_cursor: null }, detailData: sampleDetail, detailError: new ApiError(404, "not_found", "") });
  expect(notFoundWithDataHtml).toContain(t("common.read.notFound.title"));
  expect(notFoundWithDataHtml).not.toContain("3,141,755");
  expect(notFoundWithDataHtml).not.toContain("3,567,000");
  expect(notFoundWithDataHtml).not.toContain("3,100,000");
  expect(savePdfButtonDisabled(notFoundWithDataHtml)).toBe(true);
});
