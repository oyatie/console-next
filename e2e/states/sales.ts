// SPDX-License-Identifier: LicenseRef-Proprietary
const states = {
  loading: "Hold the primary read until released; supporting reads succeed.",
  empty: "Return zero sales rows with total 0.",
  failed: "Return the common 503 envelope on every primary-read attempt.",
  refused: "Return the common 403 envelope on the primary read.",
  populated: "Return representative sales records.",
} as const;

export const salesScreens = [
  {
    key: "sales-inquiries",
    path: "/sales/inquiries",
    read: "/api/v1/sales/inquiries",
    states,
    registry: "sales-inquiries--worklist",
    live: "e2e/states/sales.spec.ts",
  },
  {
    key: "sales-listings",
    path: "/sales/listings",
    read: "/api/v1/sales/listings",
    states,
    registry: "sales-listings--list-record",
    live: "e2e/states/sales.spec.ts",
  },
] as const;

export type SalesState = keyof typeof states;
