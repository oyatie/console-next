// SPDX-License-Identifier: LicenseRef-Proprietary
import { useNavigate, useRouter, useSearch } from "@tanstack/react-router";
import { PayrollHomeConsole, type PayrollHomeFilters } from "./payroll-home-console";

export function PayrollHome() {
  const router = useRouter();
  const navigate = useNavigate();
  const filters = useSearch({ from: "/app/payroll" });
  const setupAccess = router.routesByPath["/payroll/setup"].options.staticData?.access;
  const createAccess = router.routesByPath["/payroll/runs/new"].options.staticData?.access;
  const onFiltersChange = (next: PayrollHomeFilters) => void navigate({ to: "/payroll", search: next, replace: true });
  return <PayrollHomeConsole setupAccess={setupAccess} createAccess={createAccess} filters={filters} onFiltersChange={onFiltersChange} />;
}
