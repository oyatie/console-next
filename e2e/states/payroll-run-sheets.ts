// SPDX-License-Identifier: LicenseRef-Proprietary
import { sheetRunId } from "../mock/payroll-run-sheets";

const path = `/payroll/runs/${sheetRunId}`;
export const payrollRunSheetScreens = [
  {
    key: "payroll-run-retro", path, read: "/api/v1/payroll/runs/{id}/retro-adjustments", registry: "payroll-runs-id--retro-sheet", live: "e2e/mock/payroll-run-sheets.spec.ts",
    states: {
      empty: "A run open to adjustments with none recorded.",
      populated: "A recorded adjustment listed with its gross delta.",
      locked: "An approved run: the form gives way to the reason it is closed.",
      refused: "The adjustments read is refused; the sheet shows the shared refusal.",
      provisional: "A provisional-rate settlement with its net change and the employees it could not recompute.",
    },
  },
  {
    key: "payroll-run-exports", path, read: "/api/v1/payroll/runs/{id}/wage-ledger", registry: "payroll-runs-id--exports-sheet", live: "e2e/mock/payroll-run-sheets.spec.ts",
    states: {
      empty: "An approved run whose wage ledger preview has no rows.",
      populated: "An approved run's wage ledger preview.",
      locked: "A run not yet approved: downloads name the statuses they wait for.",
      refused: "A reader without the export grant: downloads name the grant they need.",
      provisional: "A wage ledger preview with a line calculated on a provisional rate.",
    },
  },
] as const;
export type PayrollRunSheetState = keyof (typeof payrollRunSheetScreens)[number]["states"];
