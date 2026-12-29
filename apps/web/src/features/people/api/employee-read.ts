// SPDX-License-Identifier: LicenseRef-Proprietary
import { get } from "../../../lib/query";

export const employeeQuery = (id: string) => get("/api/v1/employees/{id}", { params: { path: { id } } });
export const eventsQuery = (id: string) => get("/api/v1/employees/{id}/lifecycle-events", { params: { path: { id } } });
/** Field-level correction ledger for one employee, newest first (audited read). */
export const employeeCorrectionsQuery = (id: string, limit = 100) =>
  get("/api/v1/employees/{id}/corrections", { params: { path: { id }, query: { limit } } });
