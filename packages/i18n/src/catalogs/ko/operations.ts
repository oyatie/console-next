// SPDX-License-Identifier: LicenseRef-Proprietary
import { koCompliance } from "./compliance";
import { koSales } from "./sales";
import { koConsulting } from "./consulting";
import { koReports } from "./reports";
import { koSupportDesk } from "./support-desk";
import { koInspections } from "./inspections";

export const koOperations = {
  ...koCompliance,
  ...koSales,
  ...koConsulting,
  ...koReports,
  ...koSupportDesk,
  ...koInspections,
} as const;
