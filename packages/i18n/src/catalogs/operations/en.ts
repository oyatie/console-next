// SPDX-License-Identifier: LicenseRef-Proprietary
import { enEquipment } from "../en/equipment";
import { enCompliance } from "../en/compliance";
import { enSales } from "../en/sales";
import { enConsulting } from "../en/consulting";
import { enReports } from "../en/reports";
import { enSupportDesk } from "../en/desk";
import { enInspections } from "../en/inspection";

export const enOperations = {
  ...enEquipment,
  ...enCompliance,
  ...enSales,
  ...enConsulting,
  ...enReports,
  ...enSupportDesk,
  ...enInspections,
} as const;
