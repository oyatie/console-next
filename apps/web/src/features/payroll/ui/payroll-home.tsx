// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { ScopedRuns } from "./scoped-register";
import { useNavigate, useRouter, useSearch } from "@tanstack/react-router";
import { PayrollHomeConsole, type PayrollHomeFilters } from "./payroll-home-console";

export function PayrollHome() {
  const router = useRouter();
  const navigate = useNavigate();
  const filters = useSearch({ from: "/app/payroll" });
  const setupAccess = router.routesByPath["/payroll/setup"].options.staticData?.access;
  const createAccess = router.routesByPath["/payroll/runs/new"].options.staticData?.access;
  const onFiltersChange = (next: PayrollHomeFilters) => void navigate({ to: "/payroll", search: next, replace: true });
  const access = useQuery(myAccessQuery);
  if (!access.data) return null;
  if (accessRefusal(access.data, operationAccess["GET /api/v1/payroll/pay-groups"])) return <ScopedRuns filters={filters} />;
  return <PayrollHomeConsole setupAccess={setupAccess} createAccess={createAccess} filters={filters} onFiltersChange={onFiltersChange} />;
}
