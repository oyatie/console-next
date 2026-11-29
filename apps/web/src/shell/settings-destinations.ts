// SPDX-License-Identifier: LicenseRef-Proprietary
import type { StaticDataRouteOption } from "@tanstack/react-router";
import type { AccessRequirement } from "../reference/authz/domain/access";

export const settingsDestinations = {
  domain: "/settings/company-domain",
  numbering: "/people/numbering",
  titles: "/people/job-titles",
  rosterFields: "/people/roster-fields",
  periods: "/people/period-locks",
} as const;
export type SettingsRoute = { options: { path?: string; staticData?: StaticDataRouteOption } };

export function destinationRequirement(routes: readonly SettingsRoute[], path: string) {
  const access = routes.find(route => route.options.path === path)?.options.staticData?.access;
  return access && access !== "signed-in" ? access : undefined;
}

export function settingsRequirement(routes: readonly SettingsRoute[]): AccessRequirement {
  return { destinations: [...Object.values(settingsDestinations), "/settings/overtime"].flatMap(path => destinationRequirement(routes, path) ?? []) };
}
