// SPDX-License-Identifier: LicenseRef-Proprietary
const states = {
  loading: "Hold the primary read until released; supporting reads succeed.",
  empty: "Return ready balance with zero prior leave requests.",
  failed: "Return the common 503 envelope on every primary-read attempt.",
  refused: "Return the common 403 envelope on the primary read.",
  populated: "Return balance, schedule, team overlap, approval preview, and prior requests.",
} as const;

export const leaveScreen = {
  key: "leave",
  path: "/leave",
  read: "/api/v2/me/leave",
  states,
  registry: "leave--self-service-form",
  live: "e2e/mock/leave-console.spec.ts",
} as const;

export type LeaveState = keyof typeof states;
