// SPDX-License-Identifier: LicenseRef-Proprietary
import { type Page } from "@playwright/test";
import type { components } from "@console/api";
import { screens } from "../states/registry";
import { AT, authz, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
export type S = components["schemas"];
export const branch = id(880),
  assetId = id(881),
  caseId = id(882),
  unitId = id(883);
export const asset: S["EquipmentListItem"] = {
  equipment_id: assetId,
  branch_id: branch,
  equipment_no: "CFO25-0290",
  management_no: "0290",
  status: "spare",
  specification: "Forklift",
  ton_text: "2.5T",
  customer_name: "Depot",
  site_name: "West",
  model: "F25",
  updated_at: AT,
};
export const rental: S["Equipment3rCaseDetailView"] = {
  id: caseId,
  unitId,
  branchId: branch,
  createdBy: id(884),
  createdAt: AT,
  updatedAt: AT,
  customerName: "West Crane",
  siteReference: "Port 4",
  status: "QUOTED",
  monthlyRateMinor: 1500000,
  durationMonths: 12,
  currencyCode: "KRW",
  inspections: [],
};
export const unit: S["Equipment3rUnitView"] = {
  id: unitId,
  branchId: branch,
  serialNo: "3R-1001",
  modelName: "F25",
  capacityClass: "2.5t",
  availability: "AVAILABLE",
  acquisitionCostMinor: 23000000,
};
export async function setup(page: Page, features: string[], visibleBranch?: string) {
  const screen = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "get", "/api/v1/me/authz", {
    status: 200,
    json: {
      ...authz,
      capabilities: features.map((feature) => ({
        feature,
        permission: "allow" as const,
        scoped: false,
        org_wide: !visibleBranch,
        branch_scope: visibleBranch ? { kind: "branches" as const, branches: [visibleBranch] } : { kind: "all" as const },
      })),
    },
  });
  return screen;
}
export const submit = (page: Page) => page.getByRole("dialog").locator("button[type=submit]");
