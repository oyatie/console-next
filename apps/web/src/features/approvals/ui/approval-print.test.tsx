// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { ApprovalDocument } from "../api";
import { buildApprovalPrintHtml, printApprovalDocument } from "./approval-print";

beforeAll(async () => {
  await loadCatalog("ko");
  await loadCatalog("en");
});

afterEach(() => {
  i18n.set("ko");
  vi.unstubAllGlobals();
});

const payrollApprovalDoc: ApprovalDocument = {
  id: "payroll_run:run-42",
  box: "pending",
  document_no: "PAY-2026-11",
  title: 'Payroll 2026-11 <script>alert("xss")</script>',
  summary: 'Monthly settlement <img src=x onerror="alert(1)">',
  source: { key: "payroll", label: "Payroll" },
  status: { key: "IN_APPROVAL", label: "In approval", tone: "info" },
  requester: { id: "u-req-1", name: "Kim Minho", role: "Payroll Lead" },
  requested_at: "2026-11-20T01:00:00Z",
  due_at: "2026-11-25T09:00:00Z",
  effective_date: "2026-11-25",
  facts: [
    { key: "pay_period", label: "Pay period", value: "2026-11-01 ~ 2026-11-30" },
    { key: "headcount", label: "Headcount", value: "128" },
    { key: "net_total", label: "Net pay", value: "412,500,000" },
  ],
  route: [
    {
      id: "step-1",
      label: "HR",
      assignee: "Park Jisoo",
      state: "done",
      decision: "APPROVED",
      decided_at: "2026-11-21T03:00:00Z",
      acted_as_delegate_for: { id: "u-boss", name: "Choi Director" },
    },
    {
      id: "step-2",
      label: "Executive",
      assignee: "Lee CEO",
      state: "current",
      decision: "PENDING",
    },
  ],
  body: [{ key: "gross_total", label: "Gross pay", value: "485,000,000" }],
  revision: 1,
  fingerprint: "fp-pay-42",
  consequence: "final",
  opinion_max: 500,
  my_actions: { kind: "none" },
  viewer: { kind: "payroll_run", id: "run-42" },
};

test.each(["ko", "en"] as const)(
  "buildApprovalPrintHtml renders print-only stamp box, delegate annotation, and escapes hostile markup in %s",
  locale => {
    i18n.set(locale);
    const html = buildApprovalPrintHtml(payrollApprovalDoc);
    expect(html).toContain("<!doctype html>");
    expect(html).toContain('href="/payslip-print.css"');
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt;");
    expect(html).toContain(t("approvals.print.stampBox"));
    expect(html).toContain(t("approvals.print.slotDrafter"));
    expect(html).toContain(t("approvals.print.slotReview"));
    expect(html).toContain(t("approvals.print.slotApprove"));
    expect(html).toContain("Park Jisoo");
    expect(html).toContain(t("approvals.delegate.for", { name: "Choi Director" }));
    expect(html).toContain("Lee CEO");
    expect(html).toContain("412,500,000");
    expect(html).toContain("485,000,000");
  },
);

test("buildApprovalPrintHtml keeps locale dates regardless of screen iso dateStyle and shows returned status", () => {
  i18n.set("ko");
  const prevStyle = i18n.dateStyle;
  i18n.dateStyle = () => "iso";
  try {
    expect(fmtDate("2026-11-20")).toBe("2026-11-20");
    const returnedDoc: ApprovalDocument = {
      ...payrollApprovalDoc,
      facts: [],
      route: [
        {
          id: "step-1",
          label: "Executive",
          assignee: "Lee CEO",
          state: "failed",
          decision: "RETURNED",
          decided_at: "2026-11-22T02:00:00Z",
        },
      ],
    };
    const html = buildApprovalPrintHtml(returnedDoc);
    expect(html).toContain("2026. 11. 20.");
    expect(html).toContain("2026. 11. 22.");
    expect(html).toContain("2026. 11. 25.");
    expect(html).toContain(t("approvals.print.returned"));
  } finally {
    i18n.dateStyle = prevStyle;
  }
});

test("printApprovalDocument mounts a hidden iframe, invokes print, and cleans up after print", () => {
  i18n.set("ko");
  const attrs = new Map<string, string>();
  const windowListeners = new Map<string, () => void>();
  const frameListeners = new Map<string, () => void>();
  const removed = vi.fn();
  const focus = vi.fn();
  const print = vi.fn();
  const appended: unknown[] = [];

  const fakeFrame = {
    className: "",
    srcdoc: "",
    onload: null as null | (() => void),
    setAttribute: (k: string, v: string) => attrs.set(k, v),
    remove: removed,
    contentWindow: {
      focus,
      print,
      addEventListener: (ev: string, fn: () => void) => frameListeners.set(ev, fn),
    },
  };

  vi.stubGlobal("window", {
    document: {
      createElement: () => fakeFrame,
      body: { append: (el: unknown) => appended.push(el) },
    },
    addEventListener: (ev: string, fn: () => void) => windowListeners.set(ev, fn),
    removeEventListener: vi.fn(),
  });

  const cleanup = printApprovalDocument(payrollApprovalDoc);
  expect(appended).toHaveLength(1);
  expect(fakeFrame.className).toBe("sr-only");
  expect(attrs.get("aria-hidden")).toBe("true");
  expect(fakeFrame.srcdoc).toContain(t("approvals.print.stampBox"));

  fakeFrame.onload?.();
  expect(focus).toHaveBeenCalledTimes(1);
  expect(print).toHaveBeenCalledTimes(1);

  frameListeners.get("afterprint")?.();
  expect(removed).toHaveBeenCalledTimes(1);

  // Calling cleanup again after afterprint is idempotent.
  cleanup();
  expect(removed).toHaveBeenCalledTimes(1);
});
