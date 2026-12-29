// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, assertBoundPasskeyHash, assertPasskey, unwrap } from "@console/api";
import { t, type MessageId } from "@console/i18n";
import { fmtDate, fmtKrw, fmtMinutes, fmtMonth, fmtNumber } from "@console/i18n/format";
import { accessStateText, accessSummary } from "../../reference/org/domain/access-moves";
import { describeOp } from "../../reference/org/present";
import { codeText } from "../../lib/code-text";
import { read } from "../../lib/query";
import { decisionReason, isOwnReason, reasonLabel, type ReasonDomain } from "../../lib/reason-codes";
import { todayKst } from "../../lib/pure/today";
import { APPROVAL_ROLE, ORG_CHANGE_STATUS, label, labeled } from "../../lib/labels";
import { leavePeriodText, leavePlaceText, leaveText, leaveUnitsText, suggestedDaysText } from "../../lib/leave-text";
import type { components } from "@console/api/schema";
import type {
  ApprovalDecision,
  ApprovalDocument as BaseApprovalDocument,
  ApprovalItem as BaseApprovalItem,
  ApprovalPage as BaseApprovalPage,
  ApprovalQuery,
  ApprovalViewer as BaseApprovalViewer,
} from "@console/api/pending";

export type { ApprovalDecision, ApprovalQuery } from "@console/api/pending";

type ApprovalDelegateRef = { id: string; name: string };

export type ApprovalViewer = BaseApprovalViewer | { kind: "payroll_run"; id: string };

export type ApprovalRouteStep = BaseApprovalItem["route"][number] & {
  step_kind?: string | null;
  decision?: string | null;
  due_at?: string | null;
  decided_at?: string | null;
  acted_as_delegate_for?: ApprovalDelegateRef | null;
};

export type ApprovalItem = Omit<BaseApprovalItem, "route" | "viewer"> & {
  revision?: number;
  step_up_required?: boolean;
  delegated_from?: ApprovalDelegateRef | null;
  route: ApprovalRouteStep[];
  viewer?: ApprovalViewer | null;
};

export type ApprovalDocument = Omit<BaseApprovalDocument, "route" | "viewer"> &
  Pick<components["schemas"]["ApprovalDocumentDetail"], "proposal" | "proposal_names"> & {
    submission?: number;
    step_up_required?: boolean;
    delegated_from?: ApprovalDelegateRef | null;
    route: ApprovalRouteStep[];
    viewer?: ApprovalViewer | null;
  };

export type ApprovalPage = Omit<BaseApprovalPage, "items" | "focused"> & {
  items: ApprovalItem[];
  focused?: ApprovalItem | null;
};

export type BulkApprovalDecisionItem = {
  id: string;
  revision: number;
  decision: Exclude<ApprovalDecision["decision"], "TIME_CHANGE">;
  reason_code?: string;
  comment?: string;
  /** What the list said a leave request costs; it is approved at no other charge. */
  charge_units?: string | null;
};

export type BulkApprovalDecisionResult = {
  id: string;
  status: "DECIDED" | "REFUSED";
  decision?: "APPROVED" | "REJECTED" | "RETURNED" | "TIME_CHANGE";
  document_status?: string;
  effective_date?: string;
  preflight?: components["schemas"]["OrgChangePreflightReport"];
  error_code?: string;
  message?: string;
};

type BulkApprovalDecisionResponse = {
  results: BulkApprovalDecisionResult[];
};

const SOURCE_LABELS: Record<string, MessageId> = {
  org_change: "approvals.source.orgChange",
  payroll: "approvals.source.payroll",
  leave: "approvals.source.leave",
  attendance: "approvals.source.attendance",
  personnel: "approvals.source.personnel",
  certificate: "approvals.source.certificate",
};

const PAYROLL_FACT_LABELS: Record<string, MessageId> = {
  pay_period: "approvals.payrollFact.pay_period",
  pay_date: "approvals.payrollFact.pay_date",
  headcount: "approvals.payrollFact.headcount",
  gross_total: "approvals.payrollFact.gross_total",
  deductions_total: "approvals.payrollFact.deductions_total",
  net_total: "approvals.payrollFact.net_total",
  payroll_status: "approvals.payrollFact.payroll_status",
  provisional_lines: "approvals.payrollFact.provisional_lines",
  overtime_without_pay: "approvals.payrollFact.overtime_without_pay",
};

const sourceLabel = (source: { key: string; label?: string }) =>
  Object.hasOwn(SOURCE_LABELS, source.key) ? t(SOURCE_LABELS[source.key]!) : source.label ?? source.key;

const presentFact = (fact: { key: string; label: string; value: string }) => {
  if (!Object.hasOwn(PAYROLL_FACT_LABELS, fact.key)) return fact;
  const localizedLabel = t(PAYROLL_FACT_LABELS[fact.key]!);
  if (fact.key === "pay_date") return { ...fact, label: localizedLabel, value: fmtDate(fact.value) };
  // "3 people, 300m", in the reader's words.
  if (fact.key === "overtime_without_pay") {
    const [people, minutes] = fact.value.match(/\d+/g) ?? [];
    return { ...fact, label: localizedLabel, value: t("payrollRun.overtime.summary", { count: Number(people), hours: fmtMinutes(Number(minutes)) }) };
  }
  // The run's own status code, named as the payroll screens name it.
  if (fact.key === "payroll_status") return { ...fact, label: localizedLabel, value: codeText(`payroll.run.${fact.value}`, fact.value) };
  // Totals are whole won as the server stored them: shown exactly, in won. Anything else is shown as sent.
  if (["gross_total", "deductions_total", "net_total"].includes(fact.key) && /^-?\d+$/.test(fact.value)) {
    return { ...fact, label: localizedLabel, value: fmtKrw(fact.value) };
  }
  if (["headcount", "provisional_lines"].includes(fact.key)) {
    const parsed = Number(fact.value);
    if (Number.isSafeInteger(parsed)) {
      return { ...fact, label: localizedLabel, value: fmtNumber(parsed) };
    }
  }
  return { ...fact, label: localizedLabel };
};

type WireApprovalDocument = components["schemas"]["ApprovalDocument"] & {
  due_at?: string | null;
  revision?: number;
  step_up_required?: boolean;
  delegated_from?: ApprovalDelegateRef | null;
  route: (components["schemas"]["ApprovalDocument"]["route"][number] & {
    step_kind?: string | null;
    decision?: string | null;
    due_at?: string | null;
    decided_at?: string | null;
    acted_as_delegate_for?: ApprovalDelegateRef | null;
  })[];
  viewer?: ApprovalViewer | null;
};

/** A pay run by its own name: one made here carries only its id as the title. */
const titleOf = ({ title, pay_run: run }: WireApprovalDocument) =>
  run ? t("payroll.runLabel", { group: run.pay_group, month: fmtMonth(run.month), kind: codeText(`payroll.create.kind.${run.kind}`, run.kind) }) : title;

type ReasonEntries = readonly components["schemas"]["ReasonCatalogEntry"][];
const rejectionDomain = (status: string): ReasonDomain => (status === "RETURNED" ? "approval_return" : "org_change_reject");
/** A pay run's rejection is stored as `CODE: note`; any other text is what a person wrote. */
const summaryOf = ({ source, status, summary }: WireApprovalDocument, entries?: ReasonEntries) => {
  const [, code, note] = (source.key === "payroll" && /^([A-Z][A-Z0-9_]*)(?:: ([^]*))?$/.exec(summary)) || [];
  const domain = rejectionDomain(status.key);
  if (!code || (!isOwnReason(code) && reasonLabel(domain, code) === code)) return summary;
  return decisionReason(domain, code, note, entries?.find(entry => entry.code === code));
};

export const presentStatus = (key: string, leave: boolean): ApprovalItem["status"] => {
  // Approved leave is approved, not an organization change scheduled for its date.
  if (key === "APPROVED" && leave) return { key, label: t("leave.status.approved"), tone: "ok" };
  if (key === "RETURNED") {
    return { key: "RETURNED", label: t("approvals.status.returned"), tone: "warn" };
  }
  if (key === "TIME_CHANGE") return { key, label: t("leave.status.consult"), tone: "warn" };
  const status = labeled(ORG_CHANGE_STATUS, key);
  return { key, label: status.label, tone: status.tone ?? "neutral" };
};

/** What was asked of the applicant, and what came of it. */
const movedFacts = ({ other_days, moved_from, moved_to }: components["schemas"]["ApprovalLeave"]) => [
  ...(other_days ? [{ key: "leave_other_days", label: t("home.part.otherDays"), value: [other_days.asked_by, suggestedDaysText(other_days), other_days.message].filter(Boolean).join(" · ") }] : []),
  ...(moved_from ? [{ key: "leave_moved_from", label: t("approvals.leave.movedFrom"), value: t(moved_from.asked_by ? "approvals.leave.movedFromAsked" : "approvals.leave.movedFromDays", { days: leavePeriodText(moved_from), name: moved_from.asked_by ?? "" }) }] : []),
  ...(moved_to ? [{ key: "leave_moved_to", label: t("approvals.leave.movedTo"), value: leavePeriodText(moved_to) }] : []),
];

/** What the approver weighs, in the order the balance moves. */
const leaveFacts = (leave: components["schemas"]["ApprovalLeave"]) => [
  ...movedFacts(leave),
  { key: "leave_place", label: t("approvals.leave.place"), value: leavePlaceText(leave) },
  { key: "leave_remaining", label: t("leave.balance.remaining"), value: leaveUnitsText(leave.remaining_units) },
  { key: "leave_charge", label: t("approvals.leave.charge"), value: leaveUnitsText(leave.charge_units) },
  ...(leave.remaining_after_units ? [{ key: "leave_after", label: t("approvals.leave.after"), value: leaveUnitsText(leave.remaining_after_units) }] : []),
];

/** An org change approved after its date takes effect on the day of its last approval. */
const effective = ({ source, status }: WireApprovalDocument, day: string) =>
  source.key === "org_change" && status.key === "IN_APPROVAL" && day < todayKst() ? t("approvals.effective.passed", { date: fmtDate(day) }) : fmtDate(day);

const present = (raw: WireApprovalDocument, entries?: ReasonEntries): ApprovalItem => {
  const isPayroll = raw.source.key === "payroll";
  const baseFacts = isPayroll ? raw.facts.map(presentFact) : raw.facts;
  const hasPayDate = baseFacts.some(f => f.key === "pay_date");
  return {
    ...raw,
    title: raw.leave ? `${raw.title} · ${leaveText(raw.leave)}` : titleOf(raw),
    summary: summaryOf(raw, entries),
    source: { ...raw.source, label: sourceLabel(raw.source) },
    facts: [
      ...(raw.leave ? leaveFacts(raw.leave) : []),
      ...baseFacts,
      ...(raw.effective_date && !hasPayDate
        ? [{ key: "effective_date", label: t("approvals.field.effectiveDate"), value: effective(raw, raw.effective_date) }]
        : []),
    ],
    status: presentStatus(raw.status.key, raw.source.key === "leave"),
    route: raw.route.map(step => ({
      ...step,
      label: step.role_key === "leave_approve" ? t("leave.approval.branchHr") : label(APPROVAL_ROLE, step.role_key),
    })),
    // Deciding leave does not grant the personnel record, so no link leads there.
    viewer: raw.leave ? null : raw.viewer ?? null,
  };
};

const page = async (query: ApprovalQuery, signal?: AbortSignal): Promise<ApprovalPage> => {
  const result = await unwrap(api.GET("/api/v1/approvals", { params: { query }, signal }));
  const items = (result.items as WireApprovalDocument[]).map(item => present(item));
  const focused = result.focused ? present(result.focused as WireApprovalDocument) : result.focused;
  return {
    ...result,
    items,
    focused,
    sources: result.sources.map(source => ({ ...source, label: sourceLabel(source) })),
  };
};

/** Canonical approval projection; queue membership, facets and preview fields are server decisions. */
export const approvalPages = (query: Omit<ApprovalQuery, "cursor">) => ({
  ...read("/api/v1/approvals", () => page(query), { query }),
  queryFn: ({ pageParam, signal }: { pageParam: string | undefined; signal?: AbortSignal }) => page({ ...query, cursor: pageParam }, signal),
  initialPageParam: undefined as string | undefined,
  getNextPageParam: (last: ApprovalPage) => last.next_cursor ?? undefined,
});

/** What happens to the access on the departments an organization change closes: how many in one line, then each. */
const accessFacts = (rows: NonNullable<components["schemas"]["ApprovalDocumentDetail"]["access_moves"]>) => {
  const units = new Set(rows.map((r) => r.unit_name)).size;
  return rows.length
    ? [
        { key: "access", label: t("orgChangeAccess.title"), value: accessSummary(rows) },
        ...rows.map((r, index) => ({
          key: `access-${index}`,
          label: [r.account_name, r.role_name, units > 1 && r.unit_name].filter(Boolean).join(" · "),
          value: accessStateText({ state: r.state, code: r.code ?? undefined, to: r.to_name }),
        })),
      ]
    : [];
};

const fetchApprovalDocument = async (id: string, signal?: AbortSignal): Promise<ApprovalDocument> => {
  const document = await unwrap(api.GET("/api/v1/approvals/{id}", { params: { path: { id } }, signal }));
  const name = (unitId?: string | null) => (unitId ? document.proposal_names?.[unitId] : undefined);
  const isPayroll = document.source.key === "payroll";
  // The document reads without the company's own wording rather than not at all.
  const entries = isPayroll && isOwnReason(document.summary?.split(":")[0])
    ? await unwrap(api.GET("/api/v1/reason-codes", { params: { query: { domain: rejectionDomain(document.status.key) } }, signal })).then(list => list.items, () => undefined)
    : undefined;
  const presented = present(document as unknown as WireApprovalDocument, entries);
  return {
    ...document,
    ...presented,
    viewer: presented.viewer,
    body: [
      ...(isPayroll ? document.body.map(presentFact) : document.body),
      ...accessFacts(document.access_moves ?? []),
      ...(document.proposal ?? []).map((op, index) => ({
        key: `proposal-${index}`,
        label: t("approvals.field.proposal"),
        value: describeOp(op, { unit: name, region: name, branch: name }),
      })),
    ],
  };
};

export const approvalDocumentQuery = (id: string) =>
  read("/api/v1/approvals/{id}", ({ signal } = {}) => fetchApprovalDocument(id, signal), { id });

/** What the server offers the only holder of a decision: approval on a recorded exception. */
export type SoleHolderOffer = NonNullable<ApprovalDocument["my_actions"]["sole_holder"]>;

/**
 * Approves as the only holder: a passkey bound to the offer (on the source record), the acknowledgement, and the
 * fingerprint of the document read. The server recomputes the offer in its write and refuses one that moved.
 */
export const decideAsSoleHolder = async (d: ApprovalDocument, offer: SoleHolderOffer, key: string) => {
  const source = d.id.slice(d.id.indexOf(":") + 1);
  const step_up = await assertBoundPasskeyHash("EXCEPTION_DECIDE", source, offer.payload_hash);
  return unwrap(api.POST("/api/v1/approvals/{id}/decision", {
    params: { path: { id: d.id }, header: { "Idempotency-Key": key } },
    body: { decision: "APPROVE", seen_fingerprint: d.fingerprint, sole_holder_acknowledged: true, sole_holder_step_up: step_up },
  }));
};

export const decideApproval = async (
  id: string,
  body: ApprovalDecision,
  key: string,
  options?: { stepUpRequired?: boolean },
) => {
  const send = (intentKey: string, payload: ApprovalDecision) =>
    unwrap(
      api.POST("/api/v1/approvals/{id}/decision", {
        params: { path: { id }, header: { "Idempotency-Key": intentKey } },
        body: payload as components["schemas"]["ApprovalDecisionRequest"],
      }),
    );
  const initialPayload =
    body.decision === "APPROVE" && options?.stepUpRequired && !body.step_up
      ? { ...body, step_up: (await assertPasskey()) as ApprovalDecision["step_up"] }
      : body;
  try {
    return await send(key, initialPayload);
  } catch (error) {
    if (
      body.decision === "APPROVE" &&
      !initialPayload.step_up &&
      error instanceof ApiError &&
      error.status === 428 &&
      error.code === "passkey_step_up_required"
    ) {
      const step_up = (await assertPasskey()) as ApprovalDecision["step_up"];
      return send(crypto.randomUUID(), { ...body, step_up });
    }
    throw error;
  }
};

/** Asks the applicant of a waiting leave request, once, whether another day would do; it decides nothing. */
export const askOtherDays = (d: ApprovalDocument, body: Omit<components["schemas"]["LeaveAskOtherDaysRequest"], "expected_version">) =>
  unwrap(api.POST("/api/v2/leave/requests/{id}/other-days", {
    params: { path: { id: d.id.slice(d.id.indexOf(":") + 1) } },
    body: { ...body, expected_version: d.revision },
  }));

export const bulkDecideApprovals = (
  items: BulkApprovalDecisionItem[],
  key: string,
): Promise<BulkApprovalDecisionResponse> =>
  unwrap(
    api.POST("/api/v1/approvals/bulk-decision", {
      params: { header: { "Idempotency-Key": key } },
      body: { items },
    }),
  ) as Promise<BulkApprovalDecisionResponse>;
