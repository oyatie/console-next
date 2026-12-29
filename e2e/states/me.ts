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
    // The desktop's main read; a phone stands on the clock records.
    read: "/api/v1/attendance/me/month",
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
] as const;

export type MeState = keyof typeof states;
