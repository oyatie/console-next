// SPDX-License-Identifier: LicenseRef-Proprietary
import { get, read } from "../../lib/query";
import { api, ApiError, assertPasskey, unwrap, type components } from "@console/api";
import type { operations } from "@console/api/schema";
export { payGroupSchemas } from "@console/api/pay-group-schema";
export { ApiError } from "@console/api";
export type { PayGroup, PayrollRate, PayrollRates, PayrollRun } from "@console/api/pending";
export type CreatePayGroup = components["schemas"]["CreatePayGroup"];
export type CreatePayrollRun = components["schemas"]["CreatePayrollRun"];
type PayrollRunQueryParams = operations["getPayrollRun"]["parameters"]["query"];
type PayrollRunFilterParams = NonNullable<PayrollRunQueryParams> & {
  attention_only?: boolean;
};
export const createPayGroup = (body: CreatePayGroup, key: string) => unwrap(api.POST("/api/v1/payroll/pay-groups", { body, headers: { "idempotency-key": key } }));
export const createPayrollRun = (body: CreatePayrollRun, key: string) => unwrap(api.POST("/api/v1/payroll/runs", { body, headers: { "idempotency-key": key } }));
export const payGroupsQuery = get("/api/v1/payroll/pay-groups");
type PayrollRunsQueryParams = operations["listPayrollRuns"]["parameters"]["query"];
export type PayrollRunsFilterParams = NonNullable<PayrollRunsQueryParams> & {
  workplace_id?: string;
  attribution_month?: string;
  sensitive_only?: boolean;
};
const ATTRIBUTION_MONTH_RE = /^(?!0000)\d{4}-(?:0[1-9]|1[0-2])$/;
const RUN_SCOPE_LOOKUP_PAGE_SIZE = 100;
const RUN_SCOPE_LOOKUP_MAX_PAGES = 50;

function compactPayrollRunsQuery(params?: PayrollRunsFilterParams): PayrollRunsFilterParams | undefined {
  if (!params) return undefined;
  const out: PayrollRunsFilterParams = {};
  if (typeof params.limit === "number" && params.limit > 0) out.limit = params.limit;
  if (typeof params.offset === "number" && params.offset >= 0) out.offset = params.offset;
  if (params.pay_group_id) out.pay_group_id = params.pay_group_id;
  if (params.legal_entity_id) out.legal_entity_id = params.legal_entity_id;
  if (params.workplace_id) out.workplace_id = params.workplace_id;
  const attributionMonth = params.attribution_month?.trim();
  if (attributionMonth && ATTRIBUTION_MONTH_RE.test(attributionMonth)) out.attribution_month = attributionMonth;
  if (params.sensitive_only) out.sensitive_only = true;
  return Object.keys(out).length > 0 ? out : undefined;
}
export const payrollRunsQuery = (params?: PayrollRunsFilterParams) => {
  const clean = compactPayrollRunsQuery(params);
  return get("/api/v1/payroll/runs", clean ? { params: { query: clean as NonNullable<PayrollRunsQueryParams> } } : undefined);
};
export const payrollRunsPages = (
  params?: Omit<PayrollRunsFilterParams, "offset">,
  pageSize = 50,
) => ({
  ...payrollRunsQuery({ ...params, limit: params?.limit ?? pageSize }),
  queryFn: ({ pageParam, signal }: { pageParam: number; signal?: AbortSignal }) =>
    payrollRunsQuery({ ...params, limit: params?.limit ?? pageSize, offset: pageParam }).queryFn({ signal }),
  initialPageParam: 0,
  getNextPageParam: (page: components["schemas"]["PayrollRunPage"]) =>
    page.items.length > 0 && page.offset + page.items.length < page.total
      ? page.offset + page.items.length
      : undefined,
});

export function findMatchingRun<
  T extends {
    id: string;
    attribution_month: string | null;
    pay_group_id: string | null;
    legal_entity_id: string | null;
    kind?: string | null;
  },
>(items: readonly T[], target: { period: string; groupId: string; entityId: string; kind?: string | null }): T | undefined {
  return (
    items.find(
      item =>
        item.attribution_month === target.period &&
        item.pay_group_id === target.groupId &&
        item.legal_entity_id === target.entityId &&
        (!target.kind || item.kind === target.kind),
    ) ??
    items.find(
      item =>
        item.attribution_month === target.period &&
        item.pay_group_id === target.groupId &&
        item.legal_entity_id === target.entityId,
    )
  );
}

/**
 * Resolves a payroll run for an entity/pay-group/period scope using server-side `attribution_month`
 * filtering and bounded offset pagination so historical periods beyond the first page stay reachable.
 */
export function findPayrollRunForScopeQuery(target: {
  period: string;
  groupId: string;
  entityId: string;
  kind?: string | null;
}) {
  const period = target.period.trim();
  const attributionMonth = ATTRIBUTION_MONTH_RE.test(period) ? period : undefined;
  const normalizedTarget = {
    period,
    groupId: target.groupId,
    entityId: target.entityId,
    ...(target.kind ? { kind: target.kind } : {}),
  };
  return {
    ...read("/api/v1/payroll/runs", async () => null, { lookup: "scope", ...normalizedTarget }),
    queryFn: async (ctx?: { signal?: AbortSignal }): Promise<components["schemas"]["PayrollRunSummary"] | null> => {
      let offset = 0;
      let fallback: components["schemas"]["PayrollRunSummary"] | undefined;
      for (let pageIndex = 0; pageIndex < RUN_SCOPE_LOOKUP_MAX_PAGES; pageIndex += 1) {
        if (ctx?.signal?.aborted) return null;
        const page = await payrollRunsQuery({
          legal_entity_id: target.entityId,
          pay_group_id: target.groupId,
          ...(attributionMonth ? { attribution_month: attributionMonth } : {}),
          limit: RUN_SCOPE_LOOKUP_PAGE_SIZE,
          offset,
        }).queryFn({ signal: ctx?.signal });
        const match = findMatchingRun(page.items, normalizedTarget);
        if (match) {
          if (!normalizedTarget.kind || match.kind === normalizedTarget.kind) return match;
          fallback ??= match;
        }
        if (page.items.length === 0) break;
        const nextOffset = offset + page.items.length;
        if (!(nextOffset < page.total)) break;
        offset = nextOffset;
      }
      return fallback ?? null;
    },
  };
}
export const payrollRunPreviewQuery = (input: CreatePayrollRun) => get("/api/v1/payroll/runs/preview", { params: { query: input } });
function compactPayrollRunQuery(query?: PayrollRunFilterParams): PayrollRunFilterParams | undefined {
  if (!query) return undefined;
  const out: PayrollRunFilterParams = {};
  if (typeof query.limit === "number" && query.limit > 0) out.limit = query.limit;
  if (typeof query.offset === "number" && query.offset > 0) out.offset = query.offset;
  if (query.missing_bank_only) out.missing_bank_only = true;
  if (query.attention_only) out.attention_only = true;
  if (query.legal_entity_id) out.legal_entity_id = query.legal_entity_id;
  if (query.workplace_id) out.workplace_id = query.workplace_id;
  const trimmed = query.q?.trim();
  if (trimmed) out.q = trimmed;
  return Object.keys(out).length > 0 ? out : undefined;
}
export const payrollRunQuery = (id: string, query?: PayrollRunFilterParams) => {
  const clean = compactPayrollRunQuery(query);
  return get("/api/v1/payroll/runs/{id}", {
    params: { path: { id }, ...(clean ? { query: clean as NonNullable<PayrollRunQueryParams> } : {}) },
  });
};
export const payrollRatesQuery = (id: string) => get("/api/v1/payroll/reference/rates", { params: { query: { legal_entity_id: id } } });

export type ContractWage = operations["createEmployeeContractWage"]["requestBody"]["content"]["application/json"];
export const recordContractWage = ({ employeeId, body }: { employeeId: string; body: ContractWage }, key: string) => unwrap(api.POST("/api/v1/payroll/employees/{employeeId}/contract-wages", { params: { path: { employeeId } }, body, headers: { "idempotency-key": key } }));
export const payslipDraftQuery = (employeeId: string, period: string, pay_date: string) => get("/api/v1/payroll/employees/{employeeId}/payslip-draft", { params: { path: { employeeId }, query: { period, pay_date } } });

// --- M5 Phase 5 Payroll Run Lifecycle (12 endpoints) ---
export type PayrollPreflight = components["schemas"]["PayrollClosePreflight"];
export type PayrollException = components["schemas"]["PayrollException"];
type _PayrollPayslipDeliverySummary = components["schemas"]["PayrollPayslipDeliverySummary"];

export const payrollClosePreflightQuery = (id: string) =>
  ({ ...get("/api/v1/payroll/runs/{id}/close-preflight", { params: { path: { id } } }), retry: false });

export const closePayrollAttendance = (id: string) =>
  unwrap(api.POST("/api/v1/payroll/runs/{id}/close-attendance", { params: { path: { id } }, body: { attest: true } }));

export const calculatePayrollRun = (id: string, rows: components["schemas"]["PayrollWageSourceInput"][] | undefined, key: string) =>
  rows
    ? unwrap(api.POST("/api/v1/payroll/runs/{id}/wage-sources", { params: { path: { id } }, headers: { "idempotency-key": key }, body: { wage_sources: rows } }))
    : unwrap(api.POST("/api/v1/payroll/runs/{id}/calculate", { params: { path: { id } }, headers: { "idempotency-key": key } }));

/** Notes whether somebody pays the pension of the month they start in, and calculates the run with it. */
export const recordFirstMonthPension = (id: string, body: { employee_id: string; wished: boolean }, key: string) =>
  unwrap(api.POST("/api/v1/payroll/runs/{id}/first-month-pension", { params: { path: { id } }, headers: { "idempotency-key": key }, body }));

export const payrollOvertimeReceiptsQuery = (id: string, employee_id: string) =>
  get("/api/v1/payroll/runs/{id}/wage-sources", { params: { path: { id }, query: { employee_id } } });

export const payrollExceptionsQuery = (id: string, query?: { limit?: number; offset?: number }) =>
  ({ ...get("/api/v1/payroll/runs/{id}/exceptions", { params: { path: { id }, query } }), retry: false });

export const resolvePayrollException = (id: string, exceptionId: string, body: components["schemas"]["ResolvePayrollExceptionRequest"]) =>
  unwrap(api.POST("/api/v1/payroll/runs/{id}/exceptions/{exceptionId}/resolve", { params: { path: { id, exceptionId } }, body }));

export const resolvePayrollExceptions = (id: string, body: components["schemas"]["ResolvePayrollExceptionsRequest"]) =>
  unwrap(api.POST("/api/v1/payroll/runs/{id}/exceptions/resolve", { params: { path: { id } }, body }));

export const submitPayrollRun = (id: string) =>
  unwrap(api.POST("/api/v1/payroll/runs/{id}/submit", { params: { path: { id } } }));

type PayrollStepUp = components["schemas"]["PasskeyStepUpAssertion"];

/** High-impact payroll lifecycle commands ask for a fresh passkey step-up (`428 passkey_step_up_required`) after authorization. */
async function withPayrollStepUp<T>(send: (step_up?: PayrollStepUp) => Promise<T>): Promise<T> {
  try {
    return await send();
  } catch (e) {
    if (!(e instanceof ApiError && e.status === 428 && e.code === "passkey_step_up_required")) throw e;
    const step_up = (await assertPasskey()) as unknown as PayrollStepUp;
    return send(step_up);
  }
}

/** `expected_version`: the version of the run on screen; the server refuses a decision on any other. */
export const decidePayrollRun = (id: string, body: components["schemas"]["DecidePayrollRunRequest"] & { expected_version: string | undefined }) =>
  withPayrollStepUp(step_up =>
    unwrap(api.POST("/api/v1/payroll/runs/{id}/decision", { params: { path: { id } }, body: step_up ? { ...body, step_up } : body })),
  );

export const withdrawPayrollRun = (id: string) =>
  unwrap(api.POST("/api/v1/payroll/runs/{id}/withdraw", { params: { path: { id } } }));

export const schedulePayrollDisbursement = (id: string, scheduled_at: string) =>
  withPayrollStepUp(step_up =>
    unwrap(api.POST("/api/v1/payroll/runs/{id}/schedule-disbursement", { params: { path: { id } }, body: step_up ? { scheduled_at, step_up } : { scheduled_at } })),
  );

export const attestPayrollDisbursement = (id: string, body: components["schemas"]["AttestPayrollDisbursementRequest"]) =>
  withPayrollStepUp(step_up =>
    unwrap(api.POST("/api/v1/payroll/runs/{id}/disbursement/attest", { params: { path: { id } }, body: step_up ? { ...body, step_up } : body })),
  );

export const issuePayrollPayslips = (id: string) =>
  withPayrollStepUp(step_up =>
    unwrap(api.POST("/api/v1/payroll/runs/{id}/issue-payslips", { params: { path: { id } }, ...(step_up ? { body: { step_up } } : {}) })),
  );

export const payrollPayslipDeliveryQuery = (id: string, query?: { limit?: number; offset?: number }) =>
  ({ ...get("/api/v1/payroll/runs/{id}/payslip-delivery", { params: { path: { id }, query } }), retry: false });

type Membership = operations["assignPayGroupMember"]["requestBody"]["content"]["application/json"];
export const payGroupCandidates = (query: operations["searchPayGroupMembers"]["parameters"]["query"]) =>
  get("/api/v1/payroll/pay-group-memberships", { params: { query } });
export const assignMembership = (body: Membership, key: string) =>
  unwrap(api.POST("/api/v1/payroll/pay-group-memberships", { body, headers: { "idempotency-key": key } }));

export {
  createPayrollRetroAdjustment,
  downloadPayrollBankTransfer,
  downloadPayrollWageLedger,
  exportRefusal,
  fetchPayrollBankTransfer,
  fetchPayrollWageLedger,
  payrollProvisionalSettlementQuery,
  payrollRetroAdjustmentsQuery,
  type PayrollBankTransferBatch,
  type PayrollBankTransferExclusion,
  type PayrollBankTransferItem,
  type PayrollProvisionalSettlementReport,
  type PayrollRetroAdjustment,
  type PayrollWageLedgerReport,
  type PayrollWageLedgerRow,
} from "./api/enterprise-exports";
