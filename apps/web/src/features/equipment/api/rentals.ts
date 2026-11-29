// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap, type components } from "@console/api";
import type { paths } from "@console/api/schema";
import { get } from "../../../lib/query";
type S = components["schemas"];
export type Unit = S["Equipment3rUnitView"];
export type Rental = S["Equipment3rCaseView"];
export type RentalDetail = S["Equipment3rCaseDetailView"];
export const unitPath = "/api/v1/equipment-3r/units";
export const casesPath = "/api/v1/equipment-3r/rental-cases";
export const pageSize = 25;
export const unitsQuery = (offset: number, q = "") =>
  get(unitPath, { params: { query: { offset, limit: pageSize + 1, visible_only: true, q: q || undefined } } });
export const casesQuery = (offset: number, q = "") =>
  get(casesPath, { params: { query: { offset, limit: pageSize + 1, visible_only: true, q: q || undefined } } });
export const unitQuery = (unit_id: string) =>
  get("/api/v1/equipment-3r/units/{unit_id}", { params: { path: { unit_id } } });
export const historyQuery = (unit_id: string, offset: number) =>
  get("/api/v1/equipment-3r/units/{unit_id}/history", {
    params: { path: { unit_id }, query: { offset, limit: pageSize + 1 } },
  });
export const rentalQuery = (case_id: string) =>
  get("/api/v1/equipment-3r/rental-cases/{case_id}", { params: { path: { case_id } } });
type Body<P extends keyof paths> = paths[P]["post"] extends {
  requestBody: { content: { "application/json": infer T } };
}
  ? T
  : never;
export const registerUnit = (body: Body<typeof unitPath>, key: string) =>
  unwrap(api.POST(unitPath, { body, headers: { "Idempotency-Key": key } }));
export const quoteRental = (body: Body<typeof casesPath>, key: string) =>
  unwrap(api.POST(casesPath, { body, params: { header: { "Idempotency-Key": key } } }));
export const approvalRental = (
  case_id: string,
  body: Body<"/api/v1/equipment-3r/rental-cases/{case_id}/approval">,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/equipment-3r/rental-cases/{case_id}/approval", {
      params: { path: { case_id } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
export const dispatchRental = (
  case_id: string,
  body: Body<"/api/v1/equipment-3r/rental-cases/{case_id}/dispatch">,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/equipment-3r/rental-cases/{case_id}/dispatch", {
      params: { path: { case_id } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
export const handoverRental = (
  case_id: string,
  body: Body<"/api/v1/equipment-3r/rental-cases/{case_id}/handover">,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/equipment-3r/rental-cases/{case_id}/handover", {
      params: { path: { case_id } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
export const inspectionsRental = (
  case_id: string,
  body: Body<"/api/v1/equipment-3r/rental-cases/{case_id}/inspections">,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/equipment-3r/rental-cases/{case_id}/inspections", {
      params: { path: { case_id } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
export const returnRental = (
  case_id: string,
  body: Body<"/api/v1/equipment-3r/rental-cases/{case_id}/return">,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/equipment-3r/rental-cases/{case_id}/return", {
      params: { path: { case_id } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
export const assessmentRental = (
  case_id: string,
  body: Body<"/api/v1/equipment-3r/rental-cases/{case_id}/assessment">,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/equipment-3r/rental-cases/{case_id}/assessment", {
      params: { path: { case_id } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
export const completionRental = (
  disposition_id: string,
  body: Body<"/api/v1/equipment-3r/dispositions/{disposition_id}/completion">,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/equipment-3r/dispositions/{disposition_id}/completion", {
      params: { path: { disposition_id } },
      body,
      headers: { "Idempotency-Key": key },
    }),
  );
