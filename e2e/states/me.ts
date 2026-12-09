// SPDX-License-Identifier: LicenseRef-Proprietary
const states = {
  loading: "Hold the primary read until released; supporting reads succeed.",
  empty: "Return zero items for the self-service screen.",
  failed: "Return the common 503 envelope on every primary-read attempt.",
  refused: "Return the common 403 envelope on the primary read.",
  populated: "Return representative typed records for the self-service screen.",
} as const;

export const meScreens = [
  {
    key: "me-attendance",
    path: "/me/attendance",
    read: "/api/v1/hr/attendance-records/me",
    states,
    registry: "me-attendance--record",
    live: "e2e/mock/me-console.spec.ts",
  },
  {
    key: "me-desk",
    path: "/me/desk",
    read: "/api/v1/users/me",
    states,
    registry: "me-desk--hub",
    live: "e2e/mock/me-console.spec.ts",
  },
  {
    key: "me-dispatch-offers",
    path: "/me/dispatch-offers",
    read: "/api/v1/me/dispatch-offers",
    states,
    registry: "me-dispatch-offers--worklist",
    live: "e2e/mock/wave6-console.spec.ts",
  },
  {
    key: "me-evaluations",
    path: "/me/evaluations",
    read: "/api/v1/evaluation/my-tasks",
    states,
    registry: "me-evaluations--list-record",
    live: "e2e/mock/evaluation-tasks.spec.ts",
  },
  {
    key: "me-inspections",
    path: "/me/inspections",
    read: "/api/v1/inspections/my-schedules",
    states,
    registry: "me-inspections--worklist",
    live: "e2e/mock/inspection-boards.spec.ts",
  },
] as const;

export type MeState = keyof typeof states;
