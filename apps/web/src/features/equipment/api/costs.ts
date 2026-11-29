// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap, type components } from "@console/api";
import { get } from "../../../lib/query";
type S = components["schemas"];
export type Config = S["FinancialConfigSnapshot"];
export const ledgerQuery = (equipmentId: string) =>
  get("/api/v1/financial/equipment/{equipmentId}/cost-ledger", { params: { path: { equipmentId } } });
export const costsQuery = (equipmentId: string) =>
  get("/api/v1/financial/equipment/{equipmentId}/lifecycle-cost", { params: { path: { equipmentId } } });
export const quoteQuery = (quoteId: string) =>
  get("/api/v1/financial/rental-quotes/{quoteId}", { params: { path: { quoteId } } });
export const appendCost = (equipmentId: string, body: S["AppendManualCostLedgerRequest"], key: string) =>
  unwrap(
    api.POST("/api/v1/financial/equipment/{equipmentId}/cost-ledger/manual", {
      params: { path: { equipmentId } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
export const computeQuote = (body: S["ComputeRentalQuoteRequest"]) =>
  unwrap(api.POST("/api/v1/financial/rental-quotes/compute", { body }));
export const saveQuote = (body: S["CreateRentalQuoteRequest"], key: string) =>
  unwrap(api.POST("/api/v1/financial/rental-quotes", { body, headers: { "Idempotency-Key": key } }));
