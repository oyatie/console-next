// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, assertPasskey, unwrap } from "@console/api";
import { t, type MessageId } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { describeOp } from "../../reference/org/present";
import { read } from "../../lib/query";
import { APPROVAL_ROLE, ORG_CHANGE_STATUS, label, labeled } from "../../lib/labels";
import type { components } from "@console/api/schema";
import type {
  ApprovalDecision,
  ApprovalDocument as BaseApprovalDocument,
  ApprovalItem as BaseApprovalItem,
  ApprovalPage as BaseApprovalPage,
  ApprovalQuery,
  ApprovalViewer,
} from "@console/api/pending";

export type { ApprovalDecision, ApprovalQuery, ApprovalViewer } from "@console/api/pending";

type ApprovalDelegateRef = { id: string; name: string };

export type ApprovalRouteStep = BaseApprovalItem["route"][number] & {
  step_kind?: "APPROVE" | "AGREE" | "REFERENCE" | null;
  decision?: "PENDING" | "APPROVED" | "REJECTED" | "RETURNED" | null;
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
  decision: ApprovalDecision["decision"];
  reason_code?: string;
  comment?: string;
};

export type BulkApprovalDecisionResult = {
  id: string;
  status: "DECIDED" | "REFUSED";
  decision?: "APPROVED" | "REJECTED" | "RETURNED";
  document_status?: string;
  error_code?: string;
  message?: string;
};

type BulkApprovalDecisionResponse = {
  results: BulkApprovalDecisionResult[];
};

const SOURCE_LABELS: Record<string, MessageId> = {
  org_change: "approvals.source.orgChange",
  leave: "approvals.source.leave",
  attendance: "approvals.source.attendance",
  personnel: "approvals.source.personnel",
  certificate: "approvals.source.certificate",
};

const sourceLabel = (source: { key: string; label?: string }) =>
  Object.hasOwn(SOURCE_LABELS, source.key) ? t(SOURCE_LABELS[source.key]!) : source.label ?? source.key;

type WireApprovalDocument = components["schemas"]["ApprovalDocument"] & {
  due_at?: string | null;
  revision?: number;
  step_up_required?: boolean;
  delegated_from?: ApprovalDelegateRef | null;
  route: (components["schemas"]["ApprovalDocument"]["route"][number] & {
    step_kind?: "APPROVE" | "AGREE" | "REFERENCE" | null;
    decision?: "PENDING" | "APPROVED" | "REJECTED" | "RETURNED" | null;
    due_at?: string | null;
    decided_at?: string | null;
    acted_as_delegate_for?: ApprovalDelegateRef | null;
  })[];
  viewer?: ApprovalViewer | null;
};

const presentStatus = (key: string): ApprovalItem["status"] => {
  if (key === "RETURNED") {
    return { key: "RETURNED", label: t("approvals.status.returned"), tone: "warn" };
  }
  const status = labeled(ORG_CHANGE_STATUS, key);
  return { key, label: status.label, tone: status.tone ?? "neutral" };
};

const present = (raw: WireApprovalDocument): ApprovalItem => ({
  ...raw,
  source: { ...raw.source, label: sourceLabel(raw.source) },
  facts: [
    ...raw.facts,
    ...(raw.effective_date
      ? [{ key: "effective_date", label: t("approvals.field.effectiveDate"), value: fmtDate(raw.effective_date) }]
      : []),
  ],
  status: presentStatus(raw.status.key),
  route: raw.route.map(step => ({
    ...step,
    label: label(APPROVAL_ROLE, step.role_key),
  })),
  viewer: raw.viewer ?? null,
});

const page = async (query: ApprovalQuery): Promise<ApprovalPage> => {
  const result = await unwrap(api.GET("/api/v1/approvals", { params: { query } }));
  const items = (result.items as WireApprovalDocument[]).map(present);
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
  queryFn: ({ pageParam }: { pageParam: string | undefined }) => page({ ...query, cursor: pageParam }),
  initialPageParam: undefined as string | undefined,
  getNextPageParam: (last: ApprovalPage) => last.next_cursor ?? undefined,
});

export const fetchApprovalDocument = async (id: string): Promise<ApprovalDocument> => {
  const document = await unwrap(api.GET("/api/v1/approvals/{id}", { params: { path: { id } } }));
  const name = (unitId?: string | null) => (unitId ? document.proposal_names?.[unitId] : undefined);
  const presented = present(document as unknown as WireApprovalDocument);
  return {
    ...document,
    ...presented,
    body: [
      ...document.body,
      ...(document.proposal ?? []).map((op, index) => ({
        key: `proposal-${index}`,
        label: t("approvals.field.proposal"),
        value: describeOp(op, { unit: name, region: name, branch: name }),
      })),
    ],
  };
};

export const approvalDocumentQuery = (id: string) =>
  read("/api/v1/approvals/{id}", () => fetchApprovalDocument(id), { id });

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

export const bulkDecideApprovals = (
  items: BulkApprovalDecisionItem[],
  key: string,
): Promise<BulkApprovalDecisionResponse> =>
  unwrap(
    api.POST("/api/v1/approvals/bulk-decision" as never, {
      params: { header: { "Idempotency-Key": key } },
      body: { items },
    } as never),
  ) as Promise<BulkApprovalDecisionResponse>;
