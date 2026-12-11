// SPDX-License-Identifier: LicenseRef-Proprietary
const states = {
  loading: "Hold the primary read until released; supporting reads succeed.",
  empty: "Return zero overtime attestations with recording enabled.",
  failed: "Return the common 503 envelope on every primary-read attempt.",
  refused: "Return the common 403 envelope on the primary read.",
  populated: "Return a recorded overtime rule attestation.",
} as const;

export const settingsOvertimeScreen = {
  key: "settings-overtime",
  path: "/settings/overtime",
  read: "/api/v1/settings/overtime-attestations",
  states,
  registry: "settings-overtime--attestation",
  live: "e2e/mock/overtime-work-rule.spec.ts",
} as const;

export type SettingsOvertimeState = keyof typeof states;
