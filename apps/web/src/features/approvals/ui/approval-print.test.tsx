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

const orgApprovalDoc: ApprovalDocument = {
  id: "org_change:oc-42",
  box: "pending",
  document_no: "OC-2026-11",
  title: 'Org Reorg 2026-11 <script>alert("xss")</script>',
  summary: 'Department consolidation <img src=x onerror="alert(1)">',
  source: { key: "org_change", label: "Organization change" },
  status: { key: "IN_APPROVAL", label: "In approval", tone: "info" },
  requester: { id: "u-req-1", name: "Kim Minho", role: "HR Lead" },
  requested_at: "2026-11-20T01:00:00Z",
  due_at: "2026-11-25T09:00:00Z",
  effective_date: "2026-11-25",
  facts: [{ key: "target", label: "Target", value: "Engineering Division" }],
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
  body: [{ key: "scope", label: "Scope", value: "3 teams consolidated" }],
  revision: 1,
  fingerprint: "fp-oc-42",
  consequence: "final",
  opinion_max: 500,
  my_actions: { kind: "none" },
  viewer: { kind: "org_change", id: "oc-42" },
};

test.each(["ko", "en"] as const)(
  "buildApprovalPrintHtml renders print-only stamp box, delegate annotation, and escapes hostile markup in %s",
  locale => {
    i18n.set(locale);
    const html = buildApprovalPrintHtml(orgApprovalDoc);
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
    expect(html).toContain("Engineering Division");
    expect(html).toContain("3 teams consolidated");
  },
);

test("buildApprovalPrintHtml keeps locale dates regardless of screen iso dateStyle and shows returned status", () => {
  i18n.set("ko");
  const prevStyle = i18n.dateStyle;
  i18n.dateStyle = () => "iso";
  try {
    expect(fmtDate("2026-11-20")).toBe("2026-11-20");
    const returnedDoc: ApprovalDocument = {
      ...orgApprovalDoc,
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

test("a late-evening UTC decision prints its Korean calendar day", () => {
  i18n.set("ko");
  const lateDoc: ApprovalDocument = {
    ...orgApprovalDoc,
    requested_at: "2026-11-19T23:30:00Z",
    due_at: "2026-11-24T23:30:00Z",
    effective_date: undefined,
    route: [{ id: "step-1", label: "Executive", assignee: "Lee CEO", state: "done", decision: "APPROVED", decided_at: "2026-11-21T23:30:00Z" }],
  };
  const html = buildApprovalPrintHtml(lateDoc);
  expect(html).toContain(`${t("approvals.print.drafted")} · 2026. 11. 20.`);
  expect(html).toContain(`${t("approvals.print.approved")} · 2026. 11. 22.`);
  expect(html).toContain("2026. 11. 25.");
  expect(html).not.toContain("2026. 11. 19.");
  expect(html).not.toContain("2026. 11. 21.");
  expect(html).not.toContain("2026. 11. 24.");
});

test("English stamp slots name the role, not the outcome", () => {
  i18n.set("en");
  const html = buildApprovalPrintHtml(orgApprovalDoc);
  expect(html).toContain(">Drafter<");
  expect(html).toContain("Reviewer · HR");
  expect(html).toContain("Approver · Executive");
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

  const cleanup = printApprovalDocument(orgApprovalDoc);
  expect(appended).toHaveLength(1);
  expect(fakeFrame.className).toBe("sr-only");
  expect(attrs.get("aria-hidden")).toBe("true");
  expect(fakeFrame.srcdoc).toContain(t("approvals.print.stampBox"));

  fakeFrame.onload?.();
  expect(focus).toHaveBeenCalledTimes(1);
  expect(print).toHaveBeenCalledTimes(1);

  frameListeners.get("afterprint")?.();
  expect(removed).toHaveBeenCalledTimes(1);

  cleanup();
  expect(removed).toHaveBeenCalledTimes(1);
});
