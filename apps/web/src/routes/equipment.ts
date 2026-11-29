// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { equipmentAccess, equipmentImportAccess, rentalRecordAccess, rentalsAccess } from "./route-reads";

const equipment = createRoute({
  getParentRoute: () => app,
  path: "/equipment",
  staticData: { access: equipmentAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(
    screen(() => import("../features/equipment/ui/register")),
    "EquipmentRegister",
  ),
});

const record = createRoute({
  getParentRoute: () => app,
  path: "/equipment/$id",
  staticData: { access: equipmentAccess, floorplan: "P-02", pattern: "record" },
  component: lazyRouteComponent(
    screen(() => import("../features/equipment/ui/record")),
    "EquipmentRecord",
  ),
});

const upload = createRoute({
  getParentRoute: () => app,
  path: "/equipment/import",
  staticData: { access: equipmentImportAccess, floorplan: "P-04", pattern: "wizard" },
  component: lazyRouteComponent(
    screen(() => import("../features/equipment/ui/import")),
    "EquipmentImport",
  ),
});

const units = createRoute({
  getParentRoute: () => app,
  path: "/equipment-3r/units",
  staticData: { access: rentalsAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(
    screen(() => import("../features/equipment/ui/units")),
    "RentalUnits",
  ),
});

const cases = createRoute({
  getParentRoute: () => app,
  path: "/equipment-3r/rental-cases",
  staticData: { access: rentalsAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(
    screen(() => import("../features/equipment/ui/cases")),
    "RentalCases",
  ),
});

const rental = createRoute({
  getParentRoute: () => app,
  path: "/equipment-3r/rental-cases/$caseId",
  staticData: { access: rentalRecordAccess, floorplan: "P-02", pattern: "document-decision" },
  component: lazyRouteComponent(
    screen(() => import("../features/equipment/ui/rental")),
    "RentalRecord",
  ),
});
export const equipmentRoutes = [equipment, record, upload, units, cases, rental] as const;
