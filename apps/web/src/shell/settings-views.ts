// SPDX-License-Identifier: LicenseRef-Proprietary
import type { AccessEffective } from "../reference/authz/api";
import { accessRefusal } from "../reference/authz/domain/access";
import type { MessageId } from "@console/i18n";
import { get } from "../lib/query";
import { destinationRequirement, settingsDestinations, settingsHostedDestinations, type SettingsRoute } from "./settings-destinations";
export { settingsRequirement } from "./settings-destinations";

export const SETTINGS_VIEWS = [
  { to: settingsDestinations.domain, label: "shell.settings.domain", summary: { ...get("/api/v1/tenant/company-domain/request"), format: "domain" } },
  { to: settingsDestinations.numbering, label: "identifiers.numbering.title", summary: { ...get("/api/v1/employee-number-rules"), format: "numbering" } },
  { to: settingsDestinations.titles, label: "shell.settings.titles", summary: { ...get("/api/v1/job-titles"), format: "titles" } },
  { to: settingsDestinations.rosterFields, label: "rosterFields.title", release: "hr-custom-fields", summary: { ...get("/api/v1/roster-fields"), format: "rosterFields" } },
  { to: settingsDestinations.periods, label: "periodLocks.title", summary: { ...get("/api/v1/period-locks", { params: { query: { limit: 200 } } }), format: "periods" } },
] as const satisfies readonly { to: string; label: MessageId; release?: string; summary: object }[];
export type SettingsView = (typeof SETTINGS_VIEWS)[number];

export const SETTINGS_NAV_VIEWS: readonly { to: string }[] = [
  ...SETTINGS_VIEWS,
  ...settingsHostedDestinations.map(to => ({ to })),
];

export function canOpenOvertimeSettings(routes: readonly SettingsRoute[], access: AccessEffective | undefined) {
  const need = destinationRequirement(routes, "/settings/overtime");
  return Boolean(access && need && accessRefusal(access, need) === null);
}

/** `releases`: the released names; a page behind a toggle is no row until its name is among them. */
export function settingsViews(routes: readonly SettingsRoute[], access: AccessEffective | undefined, releases: ReadonlySet<string> | undefined) {
  if (!access) return [];
  return SETTINGS_VIEWS.flatMap(view => {
    if ("release" in view && !releases?.has(view.release)) return [];
    const need = destinationRequirement(routes, view.to);
    return need && accessRefusal(access, need) === null ? [{ ...view, need }] : [];
  });
}
