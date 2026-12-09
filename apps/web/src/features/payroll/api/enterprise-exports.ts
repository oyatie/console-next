// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../../lib/query";

type S = components["schemas"];

export type PayrollRetroAdjustment = S["PayrollRetroAdjustment"];
export type PayrollRetroAdjustmentList = S["PayrollRetroAdjustmentList"];
export type CreatePayrollRetroAdjustmentRequest = S["CreatePayrollRetroAdjustmentRequest"];
export type PayrollWageLedgerRow = S["PayrollWageLedgerRow"];
export type PayrollWageLedgerReport = S["PayrollWageLedgerReport"];
export type PayrollBankTransferItem = S["PayrollBankTransferItem"];
export type PayrollBankTransferExclusion = S["PayrollBankTransferExclusion"];
export type PayrollBankTransferBatch = S["PayrollBankTransferBatch"];
export type PayrollGlJournalEntry = S["PayrollGlJournalEntry"];
export type PayrollGlJournalReport = S["PayrollGlJournalReport"];

function filenameFrom(headers: Headers, fallback: string): string {
  const disposition = headers.get("content-disposition") ?? "";
  const match = disposition.match(/filename="([^"]+)"/);
  return match?.[1] ?? fallback;
}

export const payrollRetroAdjustmentsQuery = (runId: string) =>
  get("/api/v1/payroll/runs/{id}/retro-adjustments", { params: { path: { id: runId } } });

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

export async function downloadPayrollBankTransferCsv(
  runId: string,
  exportPurpose: string,
): Promise<{ blob: Blob; filename: string }> {
  const res = await api.GET("/api/v1/payroll/runs/{id}/bank-transfer-export", {
    params: { path: { id: runId }, query: { format: "csv", export_purpose: exportPurpose } },
    parseAs: "blob",
  });
  const blob = await unwrap(Promise.resolve(res as { data?: Blob; error?: unknown; response: Response }));
  return { blob, filename: filenameFrom(res.response.headers, "bank-transfer-batch.csv") };
}

export const fetchPayrollGlJournal = (
  runId: string,
  exportPurpose: string,
): Promise<PayrollGlJournalReport> =>
  unwrap(
    api.GET("/api/v1/payroll/runs/{id}/gl-journal-export", {
      params: { path: { id: runId }, query: { format: "json", export_purpose: exportPurpose } },
    }),
  ) as Promise<PayrollGlJournalReport>;

export async function downloadPayrollGlJournalCsv(
  runId: string,
  exportPurpose: string,
): Promise<{ blob: Blob; filename: string }> {
  const res = await api.GET("/api/v1/payroll/runs/{id}/gl-journal-export", {
    params: { path: { id: runId }, query: { format: "csv", export_purpose: exportPurpose } },
    parseAs: "blob",
  });
  const blob = await unwrap(Promise.resolve(res as { data?: Blob; error?: unknown; response: Response }));
  return { blob, filename: filenameFrom(res.response.headers, "gl-journal.csv") };
}
