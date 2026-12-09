// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../../lib/query";

export type RosterFieldChoice = components["schemas"]["RosterFieldChoice"];
export type EmployeeRosterFieldValue = components["schemas"]["EmployeeRosterFieldValue"];
export type EmployeeRosterFieldValuesResponse = components["schemas"]["EmployeeRosterFieldValuesResponse"];
export type PutEmployeeRosterFieldValue = components["schemas"]["PutEmployeeRosterFieldValue"];

/** Persisted per-employee custom roster field values paired with tenant definitions. */
export const employeeRosterFieldsQuery = (id: string) =>
  get("/api/v1/employees/{id}/roster-fields", { params: { path: { id } } });

/** Upserts or clears one or more custom roster field values for an employee. */
export const putEmployeeRosterFields = (id: string, values: PutEmployeeRosterFieldValue[]) =>
  unwrap(api.PUT("/api/v1/employees/{id}/roster-fields", { params: { path: { id } }, body: { values } }));
