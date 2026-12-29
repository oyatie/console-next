// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import type { AllPaths } from "@console/api/pending";
import type { MessageId } from "@console/i18n";
import { modulesQuery } from "../features/onboarding/api";
import { released, useReleasedToggles } from "../lib/release-toggles";
import { myAccessQuery, type AccessEffective } from "../reference/authz/api";
import { accessRefusal, type ServedCapability } from "../reference/authz/domain/access";
import { useServedDestinations } from "../reference/authz/ui/use-documents-served";
import { moduleReady } from "../reference/onboarding/domain/modules";
import { activeSupportQuery } from "../reference/support-access/api";
import { destinationRequirement, type SettingsRoute } from "./settings-destinations";
import { settingsViews, type SettingsView } from "./settings-views";

type Modules = AllPaths["/api/v1/onboarding/modules"]["get"]["responses"][200]["content"]["application/json"];

export type SettingsHostedLink = { to: string; label: MessageId };
type SettingsHostedContext = {
  modules?: Modules | null;
  supportApproval?: boolean;
  evidenceVault?: boolean;
  findings?: boolean;
  consents?: boolean;
  served?: readonly ServedCapability[];
};

export function settingsHostedLinks(
  routes: readonly SettingsRoute[],
  access: AccessEffective | undefined,
  { modules, supportApproval = false, evidenceVault = false, findings = false, consents = false, served }: SettingsHostedContext = {},
): readonly SettingsHostedLink[] {
  if (!access) return [];
  const links: SettingsHostedLink[] = [];
  const hasRoute = (path: string) => routes.some(route => route.options.path === path);
  const accessNeed = destinationRequirement(routes, "/access");
  if (
    accessNeed &&
    (modules === undefined || (modules !== null && moduleReady(modules, "access"))) &&
    accessRefusal(access, accessNeed, served) === null
  ) {
    links.push({ to: "/access", label: "shell.link.access" });
  }
  const auditNeed = destinationRequirement(routes, "/audit");
  if (auditNeed && accessRefusal(access, auditNeed, served) === null) {
    links.push({ to: "/audit", label: "shell.link.audit" });
  } else {
    if (supportApproval && hasRoute("/audit/support-access")) links.push({ to: "/audit/support-access", label: "shellRoutes.auditSupport" });
    if (evidenceVault && hasRoute("/audit/evidence")) links.push({ to: "/audit/evidence", label: "audit.vault.title" });
    if (findings && released("integrity-findings") && hasRoute("/audit/findings")) links.push({ to: "/audit/findings", label: "audit.findings.title" });
    if (consents && hasRoute("/audit/location-consents")) links.push({ to: "/audit/location-consents", label: "audit.consents.title" });
  }
  return links;
}

/** Settings sub-routes currently reachable by the signed-in reader, matching `/settings` hub visibility. */
export function useSettingsViews(): readonly SettingsView[] {
  const access = useQuery(myAccessQuery);
  const router = useRouter();
  const releases = useReleasedToggles();
  return settingsViews(Object.values(router.routesByPath ?? {}), access.data, releases);
}

/** Hosted governance destinations (Access, Audit and served fallbacks) reachable under `/settings`. */
export function useSettingsHostedLinks(): readonly SettingsHostedLink[] {
  const access = useQuery(myAccessQuery);
  const modules = useQuery(modulesQuery);
  const support = useQuery(activeSupportQuery);
  const destinations = useServedDestinations(Boolean(access.data));
  const router = useRouter();
  return settingsHostedLinks(Object.values(router.routesByPath ?? {}), access.data, {
    modules: modules.data,
    supportApproval: Boolean(support.data?.can_approve),
    evidenceVault: destinations.evidenceVault,
    findings: destinations.findings,
    consents: destinations.consents,
    served: destinations.served,
  });
}
