// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
type RentalDetail = components["schemas"]["Equipment3rCaseDetailView"];
export type Transition = "approval" | "dispatch" | "handover" | "inspections" | "return" | "assessment" | "completion";
const permissions = {
  approval: "equipment_3r_approve",
  dispatch: "equipment_3r_dispatch",
  handover: "equipment_3r_dispatch",
  inspections: "equipment_3r_inspect",
  return: "equipment_3r_assess",
  assessment: "equipment_3r_assess",
  completion: "equipment_3r_disposition",
} as const;
export function transitions(
  row: RentalDetail,
  openDisposition: string | null | undefined,
  user: string | undefined,
  can: (key: string, branch: string) => boolean,
) {
  const available: Transition[] = [];
  switch (row.status) {
    case "QUOTED":
      if (row.createdBy !== user) available.push("approval");
      break;
    case "APPROVED":
      available.push("dispatch");
      break;
    case "DISPATCHED":
      available.push("handover");
      break;
    case "HANDED_OVER":
      available.push("inspections", "return");
      break;
    case "RETURNED":
      available.push("assessment");
      break;
    case "CLOSED":
      if (openDisposition && row.dispositionId === openDisposition) available.push("completion");
      break;
  }
  return available.filter((action) => can(permissions[action], row.branchId));
}
