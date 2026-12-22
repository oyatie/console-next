// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { get } from "../../../lib/query";

type S = components["schemas"];

export type PayrollRetroAdjustment = S["PayrollRetroAdjustment"];
type CreatePayrollRetroAdjustmentRequest = S["CreatePayrollRetroAdjustmentRequest"];
export type PayrollWageLedgerRow = S["PayrollWageLedgerRow"];
export type PayrollWageLedgerReport = S["PayrollWageLedgerReport"];
export type PayrollBankTransferItem = S["PayrollBankTransferItem"];
export type PayrollBankTransferExclusion = S["PayrollBankTransferExclusion"];
export type PayrollBankTransferBatch = S["PayrollBankTransferBatch"];
export type PayrollProvisionalSettlementReport = S["PayrollProvisionalSettlementReport"];

/** What a refused export says, for the refusals the exports name themselves. */
export const exportRefusal = (code: string) => {
  const key = `payroll.exports.error.${code}`;
  return isMessageId(key) ? t(key) : undefined;
};

function filenameFrom(headers: Headers, fallback: string): string {
  const disposition = headers.get("content-disposition") ?? "";
  const match = disposition.match(/filename="([^"]+)"/);
  return match?.[1] ?? fallback;
}

export const payrollRetroAdjustmentsQuery = (runId: string) =>
  get("/api/v1/payroll/runs/{id}/retro-adjustments", { params: { path: { id: runId } } });

export const payrollProvisionalSettlementQuery = (runId: string) =>
  get("/api/v1/payroll/runs/{id}/provisional-settlement", { params: { path: { id: runId } } });

export const createPayrollRetroAdjustment = (
  runId: string,
  body: CreatePayrollRetroAdjustmentRequest,
  key: string,
): Promise<PayrollRetroAdjustment> =>
  unwrap(
    api.POST("/api/v1/payroll/runs/{id}/retro-adjustments", {
      params: { path: { id: runId } },
      headers: { "idempotency-key": key },
      body,
    }),
  );

export const fetchPayrollWageLedger = (
  runId: string,
  exportPurpose: string,
): Promise<PayrollWageLedgerReport> =>
  unwrap(
    api.GET("/api/v1/payroll/runs/{id}/wage-ledger", {
      params: { path: { id: runId }, query: { format: "json", export_purpose: exportPurpose } },
    }),
  ) as Promise<PayrollWageLedgerReport>;

export async function downloadPayrollWageLedger(
  runId: string,
  format: "csv" | "xlsx",
  exportPurpose: string,
): Promise<{ blob: Blob; filename: string }> {
  const res = await api.GET("/api/v1/payroll/runs/{id}/wage-ledger", {
    params: { path: { id: runId }, query: { format, export_purpose: exportPurpose } },
    parseAs: "blob",
  });
  const blob = await unwrap(Promise.resolve(res as { data?: Blob; error?: unknown; response: Response }));
  return { blob, filename: filenameFrom(res.response.headers, `wage-ledger.${format}`) };
}

export const fetchPayrollBankTransfer = (
  runId: string,
  exportPurpose: string,
): Promise<PayrollBankTransferBatch> =>
  unwrap(
    api.GET("/api/v1/payroll/runs/{id}/bank-transfer-export", {
      params: { path: { id: runId }, query: { format: "json", export_purpose: exportPurpose } },
    }),
  ) as Promise<PayrollBankTransferBatch>;

/** The bank file with the real numbers: CSV for direct upload, or xlsx whose code and number cells keep every digit. */
export async function downloadPayrollBankTransfer(
  runId: string,
  format: "csv" | "xlsx",
  exportPurpose: string,
  // A copy of the file already with the bank, or a new file replacing one downloaded earlier that never reached it.
  mode?: "copy" | "replace",
): Promise<{ blob: Blob; filename: string }> {
  const marks = mode === "copy" ? { duplicate: true } : mode === "replace" ? { replace: true } : {};
  const res = await api.GET("/api/v1/payroll/runs/{id}/bank-transfer-export", {
    params: { path: { id: runId }, query: { format, export_purpose: exportPurpose, ...marks } },
    parseAs: "blob",
  });
  const blob = await unwrap(Promise.resolve(res as { data?: Blob; error?: unknown; response: Response }));
  return { blob, filename: filenameFrom(res.response.headers, `bank-transfer-batch.${format}`) };
}
