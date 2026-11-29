// SPDX-License-Identifier: LicenseRef-Proprietary
import { koEquipment } from "../ko/equipment";
import { koCompliance } from "../ko/compliance";
import { koSales } from "../ko/sales";
import { koConsulting } from "../ko/consulting";
import { koReports } from "../ko/reports";
import { koSupportDesk } from "../ko/desk";
import { koInspections } from "../ko/inspection";

export const koOperations = {
  ...koEquipment,
  ...koCompliance,
  ...koSales,
  ...koConsulting,
  ...koReports,
  ...koSupportDesk,
  ...koInspections,
} as const;
