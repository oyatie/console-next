// SPDX-License-Identifier: LicenseRef-Proprietary
import { enEquipment } from "./equipment";
import { enCompliance } from "./compliance";
import { enSales } from "./sales";
import { enConsulting } from "./consulting";
import { enReports } from "./reports";
import { enSupportDesk } from "./support-desk";
import { enInspections } from "./inspections";

export const enOperations = {
  ...enEquipment,
  ...enCompliance,
  ...enSales,
  ...enConsulting,
  ...enReports,
  ...enSupportDesk,
  ...enInspections,
} as const;
