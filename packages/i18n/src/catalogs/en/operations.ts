// SPDX-License-Identifier: LicenseRef-Proprietary
import { enCompliance } from "./compliance";
import { enSales } from "./sales";
import { enConsulting } from "./consulting";
import { enReports } from "./reports";
import { enSupportDesk } from "./support-desk";
import { enInspections } from "./inspections";

export const enOperations = {
  ...enCompliance,
  ...enSales,
  ...enConsulting,
  ...enReports,
  ...enSupportDesk,
  ...enInspections,
} as const;
