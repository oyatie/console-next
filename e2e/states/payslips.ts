// SPDX-License-Identifier: LicenseRef-Proprietary
const states = {
  loading: "Hold the primary read until released; supporting reads succeed.",
  empty: "Return zero issued payslip documents.",
  failed: "Return the common 503 envelope on every primary-read attempt.",
  refused: "Return the common 403 envelope on the primary read.",
  populated: "Return issued payslip list and full statement detail.",
} as const;

export const payslipsScreen = {
  key: "payslips",
  path: "/payslips",
  read: "/api/v1/me/inbox-docs",
  states,
  registry: "payslips--statement",
  live: "e2e/mock/payslip-console.spec.ts",
} as const;

export type PayslipsState = keyof typeof states;
