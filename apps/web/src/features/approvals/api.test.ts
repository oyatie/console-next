// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { configure } from "@console/api";
import { fmtDate, fmtKrw, fmtMinutes, fmtMonth } from "@console/i18n/format";
import { loadCatalog, t } from "@console/i18n";
import { approvalPages, approvalDocumentQuery, bulkDecideApprovals, decideApproval } from "./api";

beforeAll(() => configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } }));
afterEach(() => vi.unstubAllGlobals());

test.each(["ko", "en"] as const)("approval status and route codes use the %s catalog for items, focus and facets", async locale => {
  await loadCatalog(locale);
  const document = { id: "org_change:request", box: "pending", source: { key: "org_change", label: "조직 변경" }, facts: [], effective_date: "2099-12-01", status: { key: "IN_APPROVAL" }, route: [{ id: "step", role_key: "hr", state: "current" }] };
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ items: [document], focused: document, sources: [{ key: "org_change", label: "조직 변경", count: 1 }], counts: {}, next_cursor: null }), { headers: { "content-type": "application/json" } }));
  const result = await approvalPages({ box: "pending" }).queryFn({ pageParam: undefined });
  expect(result.items[0]?.status).toEqual({ key: "IN_APPROVAL", label: t("enum.orgChangeStatus.IN_APPROVAL"), tone: "info" });
  expect(result.items[0]?.route[0]?.label).toBe(t("enum.approvalRole.hr"));
  expect(result.focused).toEqual(result.items[0]);
  expect(result.items[0]?.facts).toEqual([{ key: "effective_date", label: t("approvals.field.effectiveDate"), value: fmtDate(document.effective_date) }]);
  expect(result.sources).toEqual([{ key: "org_change", label: t("approvals.source.orgChange"), count: 1 }]);
});

test.each(["ko", "en"] as const)("canonical document codes use the %s catalog", async locale => {
  await loadCatalog(locale);
  const document = { id: "org_change:request", box: "requested", source: { key: "org_change", label: "조직 변경" }, facts: [], status: { key: "IN_APPROVAL" }, route: [{ id: "step", role_key: "hr", state: "current" }], body: [], proposal_names: { workplace: "본점" }, revision: 1, fingerprint: "source-version", consequence: "", opinion_max: 0, my_actions: { kind: "none" } };
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify(document), { headers: { "content-type": "application/json" } }));
  const result = await approvalDocumentQuery(document.id).queryFn();
  expect(result.status).toEqual({ key: "IN_APPROVAL", label: t("enum.orgChangeStatus.IN_APPROVAL"), tone: "info" });
  expect(result.route[0]?.label).toBe(t("enum.approvalRole.hr"));
  expect(result.body).toEqual([]);
  expect(result.fingerprint).toBe("source-version");
});


test.each(["ko", "en"] as const)("source proposal and business date are presented through the %s catalog", async locale => {
  await loadCatalog(locale);
  const document = { id: "org_change:request", box: "requested", source: { key: "org_change", label: "조직 변경" }, status: { key: "IN_APPROVAL" }, route: [],
    facts: [], effective_date: "2099-12-01", body: [],
    proposal: [{ op: "CREATE_ORG_UNIT", kind: "DEPARTMENT", parentId: "workplace", name: "고객지원부" }],
    proposal_names: { workplace: "본점" }, revision: 1, fingerprint: "source-version", consequence: "", opinion_max: 0, my_actions: { kind: "none" } };
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify(document), { headers: { "content-type": "application/json" } }));
  const result = await approvalDocumentQuery(document.id).queryFn();
  expect(result.source.label).toBe(t("approvals.source.orgChange"));
  expect(result.facts).toEqual([{ key: "effective_date", label: t("approvals.field.effectiveDate"), value: fmtDate(document.effective_date) }]);
  expect(result.body).toHaveLength(1);
  expect(result.body[0]?.label).toBe(t("approvals.field.proposal"));
  expect(result.body[0]?.value).toContain("고객지원부");
  expect(result.body[0]?.value).toContain("본점");
  expect(result.body[0]?.value).not.toContain("workplac");
  expect(result.body[0]?.value).not.toContain("CREATE_ORG_UNIT");
});

test("an org change still in approval after its effective date says it takes effect on the day it is approved", async () => {
  await loadCatalog("en");
  const facts = async (key: string, status: string) => {
    const document = { id: `${key}:request`, box: "pending", source: { key, label: "" }, facts: [], effective_date: "2026-12-01", status: { key: status }, route: [] };
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ items: [document], sources: [], counts: {}, next_cursor: null }), { headers: { "content-type": "application/json" } }));
    return (await approvalPages({ box: "pending" }).queryFn({ pageParam: undefined })).items[0]?.facts;
  };
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2026-12-24T03:00:00Z") });
  try {
    const date = fmtDate("2026-12-01");
    const fact = (value: string) => [{ key: "effective_date", label: t("approvals.field.effectiveDate"), value }];
    expect(await facts("org_change", "IN_APPROVAL")).toEqual(fact(t("approvals.effective.passed", { date })));
    expect(await facts("org_change", "APPLIED")).toEqual(fact(date));
    expect(await facts("policy", "IN_APPROVAL")).toEqual(fact(date));
  } finally { vi.useRealTimers(); }
});

test.each(["ko", "en"] as const)("returned status and head-resolved role keys localize in %s", async locale => {
  await loadCatalog(locale);
  const document = {
    id: "org_change:head-1",
    box: "pending",
    source: { key: "org_change", label: "Org change" },
    facts: [],
    status: { key: "RETURNED" },
    due_at: "2026-12-15T09:00:00Z",
    effective_date: "2026-12-25",
    route: [
      { id: "s1", role_key: "org_unit_head", state: "current" },
      { id: "s2", role_key: "parent_unit_head", state: "waiting" },
      { id: "s3", role_key: "workplace_head", state: "waiting" },
      { id: "s4", role_key: "named_user", state: "waiting" },
    ],
  };
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ items: [document], sources: [{ key: "org_change", label: "Org change", count: 1 }], counts: {}, next_cursor: null }), { headers: { "content-type": "application/json" } }));
  const result = await approvalPages({ box: "pending" }).queryFn({ pageParam: undefined });
  expect(result.items[0]?.status).toEqual({ key: "RETURNED", label: t("approvals.status.returned"), tone: "warn" });
  expect(result.items[0]?.route.map(s => s.label)).toEqual([
    t("enum.approvalRole.org_unit_head"),
    t("enum.approvalRole.parent_unit_head"),
    t("enum.approvalRole.workplace_head"),
    t("enum.approvalRole.named_user"),
  ]);
  expect(result.items[0]?.facts).toEqual([
    { key: "effective_date", label: t("approvals.field.effectiveDate"), value: fmtDate("2026-12-25") },
  ]);
});

test.each(["ko", "en"] as const)("payroll source and payroll facts localize in %s", async locale => {
  await loadCatalog(locale);
  const document = {
    id: "payroll_run:run-7",
    box: "pending",
    source: { key: "payroll", label: "Payroll" },
    status: { key: "SUBMITTED" },
    due_at: "2026-12-15T09:00:00Z",
    facts: [
      { key: "pay_period", label: "pay_period", value: "2026-12-01 ~ 2026-12-31" },
      { key: "pay_date", label: "pay_date", value: "2026-12-25" },
      { key: "gross_total", label: "gross_total", value: "9007199254740993" },
      { key: "net_total", label: "net_total", value: "1234567" },
      { key: "provisional_lines", label: "Provisional lines", value: "1200" },
      { key: "overtime_without_pay", label: "Overtime with no extra pay", value: "2 people, 540m" },
      { key: "payroll_status", label: "Payroll status", value: "SUBMITTED" },
    ],
    effective_date: "2026-12-25",
    route: [{ id: "step-1", role_key: "payroll_run_manage", state: "current" }],
  };
  vi.stubGlobal(
    "fetch",
    async () =>
      new Response(
        JSON.stringify({
          items: [document],
          sources: [{ key: "payroll", label: "Payroll", count: 1 }],
          counts: {},
          next_cursor: null,
        }),
        { headers: { "content-type": "application/json" } },
      ),
  );
  const result = await approvalPages({ box: "pending" }).queryFn({ pageParam: undefined });
  expect(result.items[0]?.source.label).toBe(t("approvals.source.payroll"));
  expect(result.items[0]?.facts).toEqual([
    { key: "pay_period", label: t("approvals.payrollFact.pay_period"), value: "2026-12-01 ~ 2026-12-31" },
    { key: "pay_date", label: t("approvals.payrollFact.pay_date"), value: fmtDate("2026-12-25") },
    // Money is the stored whole-won string, shown exactly (past 2^53 too) and in won; counts stay bare numbers.
    { key: "gross_total", label: t("approvals.payrollFact.gross_total"), value: fmtKrw("9007199254740993") },
    { key: "net_total", label: t("approvals.payrollFact.net_total"), value: fmtKrw("1234567") },
    { key: "provisional_lines", label: t("approvals.payrollFact.provisional_lines"), value: "1,200" },
    { key: "overtime_without_pay", label: t("approvals.payrollFact.overtime_without_pay"),
      value: t("payrollRun.overtime.summary", { count: 2, hours: fmtMinutes(540) }) },
    { key: "payroll_status", label: t("approvals.payrollFact.payroll_status"), value: t("payroll.run.SUBMITTED") },
  ]);
  expect(result.sources).toEqual([{ key: "payroll", label: t("approvals.source.payroll"), count: 1 }]);
});

test("bulkDecideApprovals sends idempotency key and returns per-item results", async () => {
  let capturedUrl = "";
  let capturedKey = "";
  vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    capturedUrl = input instanceof Request ? input.url : String(input);
    const headers = input instanceof Request ? input.headers : new Headers(init?.headers);
    capturedKey = headers.get("Idempotency-Key") ?? "";
    return new Response(
      JSON.stringify({
        results: [
          { id: "org_change:1", status: "DECIDED", decision: "APPROVED" },
          { id: "org_change:2", status: "REFUSED", error_code: "step_up_required" },
        ],
      }),
      { headers: { "content-type": "application/json" } },
    );
  });

  const response = await bulkDecideApprovals(
    [
      { id: "org_change:1", revision: 1, decision: "APPROVE" },
      { id: "org_change:2", revision: 1, decision: "APPROVE" },
    ],
    "idem-bulk-1",
  );
  expect(capturedUrl).toContain("/api/v1/approvals/bulk-decision");
  expect(capturedKey).toBe("idem-bulk-1");
  expect(response.results).toHaveLength(2);
  expect(response.results[1]?.error_code).toBe("step_up_required");
});

test("decideApproval proactively asserts passkey when stepUpRequired is true on APPROVE", async () => {
  configure({
    baseUrl: "https://console.example",
    refresh: { kind: "cookie" },
    passkeys: { get: async () => ({ id: "cred-1", rawId: "cred-1", type: "public-key", response: {} }), create: async () => null },
  });
  const requests: { url: string; key: string | null; body: Record<string, unknown> }[] = [];
  vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    const req = input instanceof Request ? input : null;
    const url = req ? req.url : String(input);
    const headers = req ? req.headers : new Headers(init?.headers);
    const rawBody = req ? await req.clone().text() : typeof init?.body === "string" ? init.body : "";
    const parsed = rawBody ? (JSON.parse(rawBody) as Record<string, unknown>) : {};
    requests.push({ url, key: headers.get("Idempotency-Key"), body: parsed });
    if (url.includes("/passkey/login/start")) {
      return new Response(JSON.stringify({ ceremony_id: "00000000-0000-4000-8000-000000000001", challenge: { publicKey: {} } }), { headers: { "content-type": "application/json" } });
    }
    return new Response(JSON.stringify({ decision: "APPROVED", status: "APPROVED" }), { headers: { "content-type": "application/json" } });
  });

  const receipt = await decideApproval("org_change:r-1", { decision: "APPROVE", seen_fingerprint: "fp-1", opinion: "" }, "idem-proactive-1", { stepUpRequired: true });
  expect(receipt).toEqual({ decision: "APPROVED", status: "APPROVED" });
  const decisionCall = requests.find(r => r.url.includes("/api/v1/approvals/org_change"));
  expect(decisionCall?.key).toBe("idem-proactive-1");
  expect(decisionCall?.body.step_up).toMatchObject({ ceremony_id: "00000000-0000-4000-8000-000000000001" });
});

test("decideApproval retries 428 passkey_step_up_required with a fresh Idempotency-Key", async () => {
  configure({
    baseUrl: "https://console.example",
    refresh: { kind: "cookie" },
    passkeys: { get: async () => ({ id: "cred-2", rawId: "cred-2", type: "public-key", response: {} }), create: async () => null },
  });
  const decisionKeys: string[] = [];
  let attempt = 0;
  vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    const req = input instanceof Request ? input : null;
    const url = req ? req.url : String(input);
    const headers = req ? req.headers : new Headers(init?.headers);
    if (url.includes("/passkey/login/start")) {
      return new Response(JSON.stringify({ ceremony_id: "00000000-0000-4000-8000-000000000002", challenge: { publicKey: {} } }), { headers: { "content-type": "application/json" } });
    }
    attempt += 1;
    decisionKeys.push(headers.get("Idempotency-Key") ?? "");
    if (attempt === 1) {
      return new Response(JSON.stringify({ error: { code: "passkey_step_up_required", message: "step-up required" } }), { status: 428, headers: { "content-type": "application/json" } });
    }
    return new Response(JSON.stringify({ decision: "APPROVED", status: "APPROVED" }), { headers: { "content-type": "application/json" } });
  });

  const receipt = await decideApproval("org_change:oc-1", { decision: "APPROVE", seen_fingerprint: "fp-2", opinion: "" }, "idem-first-1");
  expect(receipt).toEqual({ decision: "APPROVED", status: "APPROVED" });
  expect(decisionKeys).toHaveLength(2);
  expect(decisionKeys[0]).toBe("idem-first-1");
  expect(decisionKeys[1]).not.toBe("idem-first-1");
  expect(decisionKeys[1]?.length).toBeGreaterThanOrEqual(16);
});

test.each(["ko", "en"] as const)("approved leave reads approved, and its step names the leave approver in %s", async locale => {
  await loadCatalog(locale);
  const document = (source: string) => ({ id: `${source}:request`, box: "completed", title: "Kim", source: { key: source }, facts: [], status: { key: "APPROVED" },
    route: [{ id: "step", role_key: source === "leave" ? "leave_approve" : "hr", state: "done" }] });
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ items: [document("leave"), document("org_change")], focused: null, sources: [], counts: {}, next_cursor: null }), { headers: { "content-type": "application/json" } }));
  const [leave, change] = (await approvalPages({ box: "completed" }).queryFn({ pageParam: undefined })).items;
  expect(leave!.status).toEqual({ key: "APPROVED", label: t("leave.status.approved"), tone: "ok" });
  expect(leave!.route[0]!.label).toBe(t("leave.approval.branchHr"));
  // An organization change waits for its date once approved, which leave never does.
  expect(change!.status.label).toBe(t("enum.orgChangeStatus.APPROVED"));
  expect(change!.status.label).not.toBe(leave!.status.label);
});

const payRun = (over: Record<string, unknown>) => ({
  id: "payroll_run:7ff9cf8f-c6a6-4417-880c-6d45e1d5ee9b", box: "completed", title: "7ff9cf8f-c6a6-4417-880c-6d45e1d5ee9b",
  pay_run: { pay_group: "Monthly staff", month: "2026-12", kind: "REGULAR" }, summary: "", source: { key: "payroll", label: "Payroll" },
  status: { key: "REJECTED" }, facts: [], body: [], route: [{ id: "step", role_key: "payroll_run_manage", state: "failed" }], my_actions: { kind: "none" }, ...over,
});
const answers = (json: Record<string, unknown>) => vi.stubGlobal("fetch", async (input: Request) => {
  const path = new URL(input.url).pathname;
  return json[path] ? new Response(JSON.stringify(json[path]), { headers: { "content-type": "application/json" } }) : new Response("{}", { status: 404 });
});
const readDocument = (document: ReturnType<typeof payRun>, reasons?: unknown) => {
  answers({ [`/api/v1/approvals/${encodeURIComponent(document.id)}`]: document, "/api/v1/reason-codes": reasons });
  return approvalDocumentQuery(document.id).queryFn();
};

test.each(["ko", "en"] as const)("a pay run goes by its group, month and kind, and its step and reason read as words in %s", async locale => {
  await loadCatalog(locale);
  const name = t("payroll.runLabel", { group: "Monthly staff", month: fmtMonth("2026-12"), kind: t("payroll.create.kind.REGULAR") });
  const rejected = payRun({ summary: "INSUFFICIENT_BASIS: Settle the overtime first" });
  answers({ "/api/v1/approvals": { items: [rejected], focused: rejected, sources: [], counts: {}, next_cursor: null } });
  const listed = await approvalPages({ box: "completed" }).queryFn({ pageParam: undefined });
  const words = { title: name, summary: `${t("reason.org_change_reject.INSUFFICIENT_BASIS")} · Settle the overtime first`, route: [{ label: t("enum.approvalRole.grant_holder") }] };
  for (const shown of [listed.items[0], listed.focused, await readDocument(rejected)]) expect(shown).toMatchObject(words);
  expect((await readDocument(payRun({ status: { key: "RETURNED" }, summary: "ADD_EVIDENCE" }))).summary).toBe(t("reason.approval_return.ADD_EVIDENCE"));
});

test("a run without a pay group keeps its own title, and what a person wrote reads as written", async () => {
  await loadCatalog("en");
  expect((await readDocument(payRun({ pay_run: null, title: "2024-03 register" }))).title).toBe("2024-03 register");
  for (const typed of ["Fix: the three days", "OK", "TBD: ask the site", ""]) expect((await readDocument(payRun({ summary: typed }))).summary).toBe(typed);
});

test("a company's own reason reads by the label it was given, and its code is never shown", async () => {
  await loadCatalog("en");
  const code = "T_0123456789ABCDEF0123456789ABCDEF";
  const entry = { code, system: false, active: true, label_ko: "Site not closed", requires_note: false };
  const document = payRun({ summary: `${code}: North site` });
  expect((await readDocument(document, { domain: "org_change_reject", items: [entry] })).summary).toBe("Site not closed · North site");
  expect((await readDocument(document)).summary).toBe("North site");
});

test("a step decided by the holders of a grant is named as such, and a step a company named keeps its name", async () => {
  await loadCatalog("en");
  const document = { ...payRun({ pay_run: null }), id: "org_change:request", source: { key: "org_change", label: "" }, route: ["org_change_decide", "org::approve", "Quality lead", "hr"].map(role_key => ({ id: role_key, role_key, state: "waiting" })) };
  expect((await readDocument(document)).route.map(step => step.label)).toEqual([t("enum.approvalRole.grant_holder"), t("enum.approvalRole.grant_holder"), "Quality lead", t("enum.approvalRole.hr")]);
});
