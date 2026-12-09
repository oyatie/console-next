// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRouter } from "@tanstack/react-router";
import { PayrollHomeConsole } from "./payroll-home-console";

export function PayrollHome() {
  const router = useRouter();
  const setupAccess = router.routesByPath["/payroll/setup"].options.staticData?.access;
  const createAccess = router.routesByPath["/payroll/runs/new"].options.staticData?.access;
  return <PayrollHomeConsole setupAccess={setupAccess} createAccess={createAccess} />;
}
