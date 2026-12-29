// SPDX-License-Identifier: LicenseRef-Proprietary

import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { i18n, loadCatalog, t, type MessageId } from "@console/i18n";
import { inboxFilter } from "../domain/inbox-filter";
import { GroupedQueue } from "./grouped-queue";

beforeAll(() => loadCatalog("ko"));
type Item = components["schemas"]["ActionInboxItem"] & { age_days?: number | null };
const item = (id: string, extra: Partial<Item> & { fold_key?: string } = {}): Item => ({ id, kind: "register_review", lane: "turn", title: id, ref: "", urg: "wait", dueTone: "neutral", done: false, days_remaining: null, links: [{ kind: "employee", id }], ...extra });
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const html = (items: Item[]) => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><RouterContextProvider router={router}><GroupedQueue items={items} /></RouterContextProvider></QueryClientProvider>);

test("privacy intake uses the rights catalog and the server deadline", () => {
  const markup = html([item("privacy_request:request", { kind: "privacy_request", title: "RR-001", ref: "RR-001", who: "김요구", context: { privacy_kinds: ["ACCESS", "DELETION"] }, due: "2026-11-22T00:00:00+09:00", days_remaining: 17, links: [{ kind: "privacy_request", id: "request" }] })]);
  expect(markup).toContain("권리 요구");
  expect(markup).toContain("D-17");
  expect(markup).not.toContain("home.inbox.reason.privacy_request");
  expect(markup).toContain("김요구");
  expect(markup).toContain("열람 · 삭제");
  expect(markup).toContain('href="/account/privacy/intake/request"');
  expect(t("account.privacy.status.RECEIVED")).toBe("접수됨");
});

test.each([
  ["approval.delegation.max_days", "/settings?key=approval.delegation.max_days"],
  ["attendance.late.grace_minutes/site", "/settings?key=attendance.late.grace_minutes&amp;entity=site"],
])("a planned loosening is named by its setting and opens it where it was planned: %s", (id, href) => {
  const markup = html([item("planned", { kind: "setting_planned", title: "Colleague", links: [{ kind: "setting", id }] })]);
  expect(markup).toContain(t(`settingsHub.key.${id.split("/")[0]}` as MessageId));
  expect(markup).toContain("Colleague");
  expect(markup).toContain(t("home.inbox.reason.setting_planned"));
  expect(markup, "the source").toContain(`title="${t("shell.link.settings")}"`);
  expect(markup).toContain(`href="${href}"`);
});

test("deadline groups put the D-day exit before undated reviews in the server item set", () => {
  const items = [
    item("undated review", { links: [] }),
    item("later", { due: "2026-11-01T00:00:00Z", days_remaining: 9 }),
    item("D-day exit", { kind: "hr_exit_confirm", due: "2026-10-23T00:00:00Z", days_remaining: 0, dueTone: "danger", who: "김담당", links: [{ kind: "exit_case", id: "exit" }] }),
    item("overdue", { due: "2026-10-22T00:00:00Z", days_remaining: -1 }),
  ];
  const markup = html(items);
  for (const [before, after] of [["overdue", "D-day exit"], ["D-day exit", "later"], ["later", "undated review"]])
    expect(markup.indexOf(before!)).toBeLessThan(markup.indexOf(after!));
  for (const heading of ["기한 지남", "기한 임박", "그 뒤", "기한 없음"])
    expect(markup).toContain(`>${heading}</h3>`);
  expect(markup.match(/<table\b/g)).toHaveLength(4);
  const table = (group: string) => {
    const start = markup.indexOf(`>${group}</h3>`);
    return markup.slice(start, markup.indexOf("</table>", start));
  };
  const groups = ["기한 지남", "기한 임박", "그 뒤", "기한 없음"];
  for (const group of groups)
    for (const heading of ["할 일", "대상", "출처"])
      expect(table(group)).toContain(`>${heading}</th>`);
  for (const group of groups.slice(0, 3)) {
    expect(table(group)).toContain(">기한</th>");
    expect(table(group)).toContain(">업무 처리</span>");
  }
  expect(table("기한 없음")).not.toContain(">기한</th>");
  expect(table("기한 없음")).not.toContain(">업무 처리</span>");
  expect(table("기한 임박")).toContain(">담당</th>");
  for (const group of ["기한 지남", "그 뒤", "기한 없음"])
    expect(table(group)).not.toContain(">담당</th>");
});

test("one subject node per item, and only registered records get an action", () => {
  const markup = html([
    item("한 번만 표시"), item("링크 없음", { links: [] }),
    item("미지원 링크", { links: [{ kind: "approval_run", id: "unregistered" }] }),
    item("잘못된 등록 링크", { links: [{ kind: "registration_check", id: "missing-registration-id" }] }),
  ]);
  expect(markup.match(/>한 번만 표시</g)).toHaveLength(1);
  for (const title of ["링크 없음", "미지원 링크", "잘못된 등록 링크"])
    expect(markup).not.toContain(`aria-label="${title} 작업"`);
});

test("dispatch and work-order notices omit links for unmounted routes", () => {
  const markup = html([item("dispatch:wrong", { kind: "dispatch", links: [
    { kind: "work_order", id: "work-order" }, { kind: "dispatch_offer", id: "offer-id" },
  ] })]);
  expect(markup).not.toContain('href="/me/dispatch-offers');
  expect(markup).not.toContain('href="/work-orders');
});

test("each deadline group ranks source dates before server insertion order", () => {
  const markup = html([
    item("undated first"),
    item("due in three days", { due: "2026-10-29T00:00:00Z", days_remaining: 3, dueTone: "warn" }),
    item("later overdue", { due: "2026-10-25T00:00:00Z", days_remaining: -1, dueTone: "danger" }),
    item("D-day exit", { kind: "hr_exit_confirm", due: "2026-10-26T00:00:00Z", days_remaining: 0, dueTone: "danger" }),
    item("earlier overdue", { due: "2026-10-24T00:00:00Z", days_remaining: -2, dueTone: "danger" }),
    item("earlier today", { due: "2026-10-25T23:00:00Z", days_remaining: 0, dueTone: "danger" }),
  ]);
  const ordered = ["earlier overdue", "later overdue", "earlier today", "D-day exit", "due in three days", "undated first"];
  const positions = ordered.map(id => markup.indexOf(`data-id="${id}"`));
  expect(positions.every(position => position >= 0)).toBe(true);
  expect(positions).toEqual([...positions].sort((a, b) => a - b));
});

test("every record action is quiet rather than a primary row action", () => {
  const items = [
    item("register"),
    item("exit", { kind: "hr_exit_confirm", links: [{ kind: "exit_case", id: "exit" }] }),
    item("draft", { kind: "org_change_draft", links: [{ kind: "org_change", id: "draft" }] }),
    item("grant", { kind: "grant_notice", links: [{ kind: "access", id: "grant" }] }),
  ];
  expect(html(items)).not.toContain("btn--primary");
  expect(html(items)).not.toContain("담당 정보 없음");
});

test("a row states why it needs attention, its age, and a resolving action", () => {
  const markup = html([item("김계약", {
    kind: "contract_renewal", age_days: 12,
  })]);
  expect(markup).not.toContain("계약 만료가 다가옵니다");
  expect(markup).toContain("12일째 대기");
  expect(markup).toContain(">계약 조건 확인</a>");
  expect(markup).not.toContain(">계약 갱신</a>");
});

test("the full inbox defaults to all while my turn remains addressable, and register gaps separate their chips", () => {
  expect(inboxFilter(undefined)).toBe("all");
  expect(inboxFilter("turn")).toBe("turn");
  const markup = html([item("register", { context: { register: { missing_fields: ["birth", "hire", "contractEnd"] } } })]);
  const visible = markup.match(/<tbody>.*?<\/tbody>/s)![0].split(/<[^>]*>/).join("");
  expect(visible).toContain(`${t("empCard.reg.item.birth")} ${t("empCard.reg.item.contract")}`);
  expect(markup.match(new RegExp(`>${t("empCard.reg.item.contract")}<`, "g"))).toHaveLength(1);
});

test.each([
  ["identifier_correction_waiting", "PENDING", "정정 요청 · 사후 검토 확인", "waiting"],
  ["identifier_correction_decide", "PENDING", "정정 요청 검토", "turn"],
  ["identifier_correction_apply", "APPROVED", "승인된 정정 적용", "turn"],
  ["identifier_correction_review", "RECORDED", "사후 검토 기록", "turn"],
] as const)("queue renders labelled correction context and its record verb for %s", (kind, status, verb, lane) => {
  const markup = html([item("correction", { kind, lane, title: "번호검토주식회사", who: "김요청", links: [{ kind: "identifier_correction", id: "case" }], context: { correction: { status } } })]);
  for (const part of ["번호검토주식회사", "요청자: 김요청", "처리 상태: " + t(`entityRecord.corrections.status.${status}`), verb, 'href="/org/entities?correction=case#identifier-corrections"']) expect(markup).toContain(part);
  expect(markup).not.toContain(`<strong>${t("home.inbox.unknown")}</strong>`);
});

test("the queue omits columns with no painted facts or actions", () => {
  const sparse = html([item("sparse", { links: [] })]);
  for (const heading of ["기한", "담당", "업무 처리"])
    expect(sparse).not.toContain(`>${heading}<`);
  for (const heading of ["할 일", "대상", "출처"])
    expect(sparse).toContain(`>${heading}<`);

  const complete = html([item("complete", { due: "2026-10-26T00:00:00Z", days_remaining: 3, who: "김담당" })]);
  for (const heading of ["기한", "담당", "업무 처리"])
    expect(complete).toContain(`>${heading}<`);
});

test("only server fold identities combine rows, keeping deadline and kind boundaries", () => {
  const items = [
    item("first filing", { kind: "insurance_filing", fold_key: "insurance:person:case" }),
    item("second filing", { kind: "insurance_filing", fold_key: "insurance:person:case" }),
    item("person-a", { title: "같은 이름", fold_key: "person:a" }), item("person-b", { title: "같은 이름", fold_key: "person:b" }),
    item("another deadline", { kind: "insurance_filing", fold_key: "insurance:person:case", due: "2026-10-26T00:00:00Z", days_remaining: 0 }),
  ];
  const markup = html(items);
  expect(markup.match(/<tr data-id=/g)).toHaveLength(4);
  expect(markup).toContain('aria-expanded="false"');
  expect(markup).toContain("4대보험 신고 · 2건");
  expect(markup).not.toContain("second filing");
});

for (const locale of ["ko", "en"] as const) test(`row reasons add state without repeating the ${locale} task title`, async () => {
  await loadCatalog(locale);
  i18n.set(locale);
  try {
    for (const kind of ["identifier_correction_waiting", "identifier_correction_decide", "identifier_correction_apply", "identifier_correction_review", "approval", "org_change_waiting", "org_change_scheduled", "org_change_approve", "org_change_apply", "org_change_draft", "org_change_rejected", "org_change_settle", "hr_exit_confirm", "hr_exit_confirm_hq", "hr_exit_settle", "hr_request", "period_unlock"])
      expect(html([item(kind, { kind, links: [], context: kind === "period_unlock" ? { unlock: { domain: "payroll", periodStart: "2026-09-01", periodEnd: "2026-09-30", requester: null, reason_code: "RETRO_CORRECTION" } } : undefined })])).toContain(t(`home.inbox.reason.${kind}` as Parameters<typeof t>[0]));
    for (const kind of ["registration_check", "support_access", "org_change", "hr_exit", "hr_lifecycle", "lifecycle_apply_failed", "register_review", "identity_review", "unplaced", "insurance_filing", "grant_notice", "dispatch", "support", "work", "payroll", "governance", "unknown"])
      expect(html([item(kind, { kind, links: [] })]).split("</td>")[0]).not.toContain('class="muted"');
    expect(html([item("future", { kind: "future_kind" })]).split("</td>")[0]).not.toContain('class="muted"');
    expect(html([item("undated", { kind: "contract_renewal" })])).not.toContain(t("home.inbox.reason.contract_renewal"));
    const markup = html([item("contract", { kind: "contract_renewal", due: "2026-11-01T00:00:00Z", context: { reason: "<추가 사유>" } })]);
    expect(markup).toContain(t("home.inbox.reason.contract_renewal"));
    expect(markup).toContain("&lt;추가 사유&gt;");
    expect(markup).not.toContain("<추가 사유>");
  } finally { i18n.set("ko"); }
});

// After 인사 확인 the HQ confirmation is the reader's own next step, never a wait on someone else.
for (const locale of ["ko", "en"] as const) test(`an HR-confirmed exit's ${locale} reason names the HQ confirmation step it opens`, async () => {
  await loadCatalog(locale);
  i18n.set(locale);
  try {
    const reason = t("home.inbox.reason.hr_exit_confirm_hq").toLowerCase();
    expect(reason).toContain(t("exit.action.confirm_exit_hq").toLowerCase());
  } finally { i18n.set("ko"); }
});

const taskCell = (markup: string) => markup.match(/<td\b[^>]*>(.*?)<\/td>/s)![1]!;

test.each(["대상 제목", "명부 항목 빠짐"])("context reason omits a repeated row title: %s", reason => {
  const markup = html([item("대상 제목", { context: { reason } })]);
  expect(taskCell(markup).split(reason)).toHaveLength(reason === "대상 제목" ? 1 : 2);
});

test("identical state and context reasons appear once, and never repeat the subject", () => {
  const reason = t("home.inbox.reason.approval");
  expect(html([item("approval", { kind: "approval", context: { reason } })]).split("</td>")[0]!.match(new RegExp(reason, "g"))).toHaveLength(1);
  expect(taskCell(html([item(reason, { kind: "approval", context: { reason } })]))).not.toContain(reason);
});

for (const locale of ["ko", "en"] as const) test.each([
  "org_change_draft", "org_change_rejected", "org_change_settle", "org_change_apply",
  "org_change_scheduled", "org_change_waiting", "org_change_approve",
] as const)(`${locale} org-change %s explains attention through its inbox kind`, async kind => {
  await loadCatalog(locale);
  i18n.set(locale);
  try {
    for (const reason of ["NEW", "REORG", "A written change note"]) {
      const markup = html([item("department", { kind, context: { reason }, links: [{ kind: "org_change", id: "change" }] })]);
      expect(markup).toContain(t(`home.inbox.reason.${kind}`));
      expect(markup).not.toContain(reason);
    }
  } finally { i18n.set("ko"); }
});

test("a full list of reported phones says that there may be more", () => {
  const more = item("lost_phone:more", { kind: "lost_phone", links: [], context: { review_count: 20 } });
  expect(html([more])).toContain(t("home.inbox.atLeast", { count: 20 }));
});

test("folded org-change rows use the same inbox reason path", () => {
  const markup = html(["NEW", "REORG"].map((reason, index) => item(`draft-${index}`, {
    kind: "org_change_draft", fold_key: "org-change-drafts", context: { reason },
  })));
  expect(markup).toContain('aria-expanded="false"');
  expect(markup).toContain(t("home.inbox.reason.org_change_draft"));
  for (const raw of ["NEW", "REORG"]) expect(markup).not.toContain(raw);
});

test("every registered operational source kind has Korean and English task and verb copy", async () => {
  const { readFileSync } = await import("node:fs");
  const { KIND_TEXT } = await import("./grouped-queue");
  const rowSource = readFileSync(new URL("./grouped-queue.tsx", import.meta.url), "utf8");
  const verbs = rowSource.split("const VERB_TEXT:")[1]!.split("};")[0]!;
  const VERB_TEXT = Object.fromEntries([...verbs.matchAll(/(\w+): "([^"]+)"/g)].map(match => [match[1], match[2] as MessageId]));
  const bySource: Record<string, string[]> = {
    Workflow: ["approval"], Dispatch: ["dispatch"], Support: ["support"], WorkOrder: ["work"], Payroll: ["payroll"], Governance: ["governance"],
    EntityCorrections: ["identifier_correction_waiting", "identifier_correction_decide", "identifier_correction_apply", "identifier_correction_review"],
    RegistrationChecks: ["registration_check"], OrgChange: ["org_change_draft", "org_change_rejected", "org_change_settle", "org_change_scheduled", "org_change_apply", "org_change_waiting", "org_change_approve"],
    HrExit: ["hr_exit_confirm", "hr_exit_confirm_hq", "hr_exit_settle"], HrLifecycle: ["lifecycle_apply_failed"], HrRequests: ["hr_request"], HrRegister: ["register_review"], HrInsurance: ["insurance_filing"],
    HrIdentity: ["identity_review"], HrUnplaced: ["unplaced"], HrContract: ["contract_renewal"], HrContractPay: ["contract_pay"], HrResidence: ["residence_ending"], PeriodUnlock: ["period_unlock"],
    Setup: [], // Setup work is rendered by the checklist, never as selectable queue rows.
    GrantNotice: ["grant_notice", "account_security", "ops_handover", "former_job_roles"], SupportAccess: ["support_access"], PrivacyRequests: ["privacy_request"],
    AccountBindingReview: ["account_binding_review"], Leave: ["leave_request", "leave_other_days", "leave_waiting", "leave_answer_waiting"], SoleHolderReview: ["payroll_sole_holder_review", "bank_account_sole_holder_review", "leave_sole_holder_review"], AccessMoves: ["access_move"], LoginCodeFailed: ["login_code_failed"], LostPhone: ["lost_phone"], PlannedSettings: ["setting_planned"],
    // To-do requests are served only in the full build; their kinds gain labels with the ask sheet.
    TodoAssigned: [], TodoRequested: [],
  };
  const registry = readFileSync("backend/crates/action-inbox/application/src/source.rs", "utf8").split("pub const ALL")[1]!;
  const sources = [...registry.matchAll(/Self::(\w+)/g)].map(match => match[1]!);
  expect(Object.keys(bySource).sort()).toEqual(sources.sort());
  for (const locale of ["ko", "en"] as const) {
    await loadCatalog(locale);
    i18n.set(locale);
    try {
      for (const kind of Object.values(bySource).flat()) for (const labels of [KIND_TEXT, VERB_TEXT]) {
        expect(labels[kind], `${locale} ${kind}`).toBeDefined();
        expect(t(labels[kind]!, { domain: "Payroll", period: "2026-11" })).not.toBe(labels[kind]);
      }
    } finally { i18n.set("ko"); }
  }
});
